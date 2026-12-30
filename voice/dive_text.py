"""Words, the commit rule, clause splitting and end-of-utterance rules. Pure Python: no model, no audio.

Commit rule (local agreement): a word becomes `stable` once two decodes in a row give it at the same place. Until it has been
sent, a later decode that heard more of the sentence may still read it differently; what was sent is put right at the end of
the utterance. Punctuation is kept beside the word as a hint for splitting, never inside `stable`.
"""
from __future__ import annotations

import re
from dataclasses import dataclass

_PUNCT = ".,!?;:…"


@dataclass
class Word:
    text: str          # surface without trailing punctuation
    punct: str         # trailing punctuation the model gave it
    start: float       # seconds on the stream clock
    end: float

    @property
    def norm(self) -> str:
        return re.sub(r"[^a-z0-9']", "", self.text.lower().replace("’", "'"))


def make_word(raw: str, start: float, end: float) -> Word:
    raw = raw.strip()
    core = raw.rstrip(_PUNCT)
    return Word(core.lstrip("\"'“"), raw[len(core):], start, end)


def words_from_text(text: str, start: float = 0.0, step: float = 0.3) -> list[Word]:
    """Evenly spaced words for tests and typed input."""
    out, t = [], start
    for raw in text.split():
        out.append(make_word(raw, t, t + step * 0.8))
        t += step
    return out


# ------------------------------------------------------------------ commit
class Committer:
    """Holds the committed words of one utterance and the last unconfirmed tail.

    A word is committed when the newest decode and one made at least `span_s` of audio earlier agree on it, another
    word follows it (or there is quiet after it), and it ended `hold_s` before the end of the decoded audio.
    """

    def __init__(self, hold_s: float = 0.3, span_s: float = 0.35):
        self.hold_s, self.span_s = hold_s, span_s
        self.words: list[Word] = []     # committed; those already sent never change
        self.tail: list[Word] = []      # latest unconfirmed words
        self.newest: tuple[float, list[Word]] = (0.0, [])  # (where its audio began, the newest hypothesis)
        self._past: list[tuple[float, list[Word]]] = []   # (audio_end, hypothesis)

    def all(self) -> list[Word]:
        return self.words + self.tail

    @staticmethod
    def _after(hyp: list[Word], words: list[Word], *, newest: bool = False) -> list[Word]:
        """The part of a hypothesis that comes after `words` (it may start before or after them)."""
        if not words:
            return hyp
        last = words[-1]
        for k in range(min(3, len(words)), 0, -1):
            want = [w.norm for w in words[-k:]]
            found = [j for j in range(k, len(hyp) + 1)
                     if [w.norm for w in hyp[j - k:j]] == want and abs(hyp[j - 1].start - last.start) < 0.5]
            if found:
                best = min(found, key=lambda j: abs(hyp[j - 1].start - last.start))
                if newest:
                    for mine, new in zip(words[-k:], hyp[best - k:best]):
                        # punctuation is only judged once the following audio is known: take the newest reading,
                        # except at the very end of a decode, where the model always adds a full stop.
                        if new is not hyp[-1]:
                            mine.punct = new.punct
                return hyp[best:]
        # the last committed word was re-read differently: go by time (one decoder frame is 0.08 s)
        return [w for w in hyp if w.start > last.start + 0.04]

    def update(self, hyp: list[Word], audio_end: float, *, quiet_tail: bool = False, sent: int = 0, since: float = 0.0) -> None:
        """`since`: where the decoded audio began, less a margin in which words are cut off; the first `sent` words are out already."""
        if not hyp and self.tail:
            return                      # the model sometimes returns nothing: that does not unsay what it heard
        if self.words:
            hyp = [w for w in hyp if w.start >= since]
        self.newest = (since, hyp)
        fixed = max(sent, sum(w.start < since for w in self.words))
        if fixed < len(self.words):
            # The rest was read with less to go by than this decode had.
            again, last = self._after(hyp, self.words[:fixed]), self.words[-1].start
            n = sum(w.start <= last + 0.04 for w in again)
            if n:
                self.words[fixed:] = again[:n]
        tail = self._after(hyp, self.words, newest=True)
        older = [h for t, h in self._past if t <= audio_end - self.span_s]
        prev = self._after(older[-1], self.words) if older else []
        if quiet_tail and not older:
            prev = self.tail
        n = 0
        for old, new in zip(prev, tail):
            held = new.end > audio_end - self.hold_s or n + 1 >= len(tail)
            if old.norm != new.norm or (held and not quiet_tail):
                break
            n += 1
        self.words += tail[:n]
        self.tail = tail[n:]
        # The newest one stays however old it is: on a busy machine decodes are seconds apart, and nothing would ever be confirmed.
        self._past = [(t, h) for t, h in self._past[:-1] if t > audio_end - 1.5] + self._past[-1:] + [(audio_end, hyp)]

    def take(self, n: int, at: float) -> list[Word]:
        """Removes and returns the first `n` words, which end before `at`; what follows is a new utterance."""
        out, done = self.all()[:n], len(self.words)
        rest = self.all()[n:]
        self.words, self.tail = rest[:max(0, done - n)], rest[max(0, done - n):]
        self._past = [(t, [w for w in h if w.start >= at]) for t, h in self._past]
        self.newest = (max(at, self.newest[0]), [w for w in self.newest[1] if w.start >= at])
        return out

    def flush(self) -> None:
        """End of utterance: everything heard is final."""
        self.words += self.tail
        self.tail = []

    def reread(self) -> list[Word]:
        """The whole utterance with everything as the newest decode has it, the words already sent included."""
        since, hyp = self.newest
        before = [w for w in self.words if w.start < since]
        return before + self._after(hyp, before) if hyp else self.words


# ------------------------------------------------------------------ clause rules
VERBS = frozenset("""
open go play click close search type write turn pause stop scroll take find reply send create move rename delete
copy paste draw show select press set add remove download upload save switch minimize minimise maximize maximise
mute unmute increase decrease make put check uncheck enable disable read tell call message email start launch run
visit navigate zoom refresh reload highlight circle underline enter log sign like subscribe skip rewind undo redo
print share ask look lock shut restart drag resume cancel wait continue hide expand collapse unsubscribe
follow unfollow book order buy compose attach forward archive mark pin unpin join leave answer hang record
""".split())

#: a clause ending in one of these is not finished
HANGING = frozenset("""
the a an to of and or then for with my your his her their our into from at by about called named as is are be
some any and also but if when where which who that's its it's in
""".split())
#: whole clauses that still need their object
NEEDS_OBJECT = frozenset({"open", "go", "go to", "search", "search for", "write", "type", "find", "click", "find the",
                          "show me", "create", "delete", "rename", "move", "select", "press", "draw"})
#: after these, "and <verb>" may still be part of what to write or look for
DICTATION = frozenset({"write", "type", "say", "search", "google", "message", "email", "tell", "enter"})
CONTROL = frozenset({"stop", "wait", "pause", "cancel"})
CORRECTION = frozenset({"no", "wait", "stop", "actually", "cancel"})
FILLER = frozenset({"um", "uh", "umm", "uhm", "hmm", "mm", "mhm", "erm", "ah", "er", "huh"})
_LEAD = frozenset({"and", "then", "than", "so", "also", "next"}) | FILLER


def strip_lead(words: list[Word]) -> list[Word]:
    """Drop leading connectives and fillers ("and then", "after that", "um")."""
    i = 0
    while i < len(words):
        if words[i].norm in _LEAD:
            i += 1
        elif words[i].norm == "after" and i + 1 < len(words) and words[i + 1].norm == "that":
            i += 2
        else:
            break
    return words[i:]


def follows(words: list[Word]) -> bool:
    """Whether they begin with "then", "and also" or the like: something to do after what came before, which stays as it is."""
    lead = [w.norm for w in words[:len(words) - len(strip_lead(words))] if w.norm not in FILLER]
    return any(w in {"then", "than", "also", "next", "after"} for w in lead)


def clause_text(words: list[Word], goes_on: bool = False) -> str:
    """`goes_on`: they continue a sentence that was cut anywhere, so an "and" or "next" in front is part of what they say."""
    words = [w for w in (words if goes_on else strip_lead(words)) if w.norm not in FILLER]
    while words and words[-1].norm in {"and", "then"}:
        words = words[:-1]
    return " ".join(w.text for w in words if w.text)


def is_hanging(words: list[Word]) -> bool:
    words = strip_lead(words)
    if not words:
        return True
    norms = [w.norm for w in words]
    if norms[-1] == "in" and len(norms) > 1 and norms[-2] in {"log", "sign", "zoom", "check", "fill"}:
        return False
    return norms[-1] in HANGING or " ".join(norms) in NEEDS_OBJECT


def is_control(words: list[Word]) -> bool:
    words = strip_lead(words)
    return 0 < len(words) <= 2 and all(w.norm in CONTROL or w.norm in {"it", "that", "please"} for w in words) \
        and words[0].norm in CONTROL


def _connective(words: list[Word], i: int) -> tuple[int, bool]:
    """(index after the connective chain starting at i, whether it is a strong one)."""
    k, strong = i, False
    while k < len(words):
        n = words[k].norm
        if n == "and" or (n in {"also", "next"} and k > i):
            k += 1
        elif n == "then" or (n == "than" and k + 1 < len(words) and words[k + 1].norm in VERBS):
            k, strong = k + 1, True
        elif n == "after" and k + 1 < len(words) and words[k + 1].norm == "that":
            k, strong = k + 2, True
        else:
            break
    return k, strong


def find_boundary(words: list[Word], begin: int, committed: int) -> int | None:
    """First index i > begin where a new clause starts, so words[begin:i] is complete and fully committed."""
    for i in range(begin + 1, min(committed, len(words) - 1) + 1):
        left = strip_lead(words[begin:i])
        if not left:
            continue
        prev, w = words[i - 1], words[i].norm
        complete = not is_hanging(left)
        nxt = words[i + 1].norm if i + 1 < len(words) else None
        # a correction interrupts whatever came before, finished or not
        if w in CORRECTION and prev.norm not in CORRECTION and (prev.punct or words[i].start - prev.end >= 0.25):
            return i
        # "stop, ..." / "wait go back"
        if len(left) == 1 and left[0].norm in CONTROL and (prev.punct or w in VERBS):
            return i
        k, strong = _connective(words, i)
        if k > i:
            if not complete or k >= len(words):
                continue
            if len(left) < 2 and left[0].norm not in {"play", "pause", "stop", "refresh", "undo", "redo"}:
                continue   # "copy and paste", "drag and drop"
            verb = words[k].norm in VERBS
            after_that = any(x.norm == "after" for x in words[i:k])
            if not (verb or after_that or (strong and prev.punct)):
                continue   # "salt and pepper", "cats and dogs"
            if left[0].norm in DICTATION and not strong and not prev.punct and k + 1 >= len(words):
                continue   # "write hello and wave": wait to see whether the verb takes an object
            return i
        if prev.punct and prev.punct[0] in ".?!;":
            if complete and not (len(left) == 1 and left[0].norm in {"no", "actually", "okay", "ok", "yes"}):
                return i
        elif prev.punct.startswith(",") and w in VERBS and complete and len(left) >= 2 \
                and left[0].norm not in {"no", "if", "when", "once"}:
            return i
        if words[i].start - prev.end >= 0.6 and w in VERBS and nxt is not None and complete:
            return i
    return None


#: silence that ends an utterance after a complete clause the model closed with . ? ! / did not close
SENTENCE_SILENCE_S = 0.2
PLAIN_SILENCE_S = 0.45
#: when the gate is sure that more is coming: the model closes nearly every decode with a full stop, so only the gate
#: can tell "I want you to open." from a sentence. It only ever lengthens the wait: ending sooner on "sure it is
#: complete" closed the utterance at 6 of 29 pauses of 0.3 s instead of 3 (bench.py --pause).
UNFINISHED_SILENCE_S = 0.9


def endpoint_silence(words: list[Word], whole: bool | None = None) -> float:
    """Seconds of silence that end the utterance, given the words not yet sent and what the gate is sure of."""
    if not words:
        return 0.5
    left = strip_lead(words)
    if is_control(left):
        return 0.15
    if is_hanging(left):
        return 1.5
    if whole is False:
        return UNFINISHED_SILENCE_S
    if words[-1].punct[:1] in (".", "?", "!"):
        return SENTENCE_SILENCE_S
    return PLAIN_SILENCE_S
