"""The streaming state machine: audio blocks and decode results in, protocol messages out.

No threads and no model here. The caller provides `vad(frame) -> probability` and `submit(job)`; decode results come
back through `on_result()`. Stream time is seconds since the first sample fed; `now()` is the same clock in real time.
"""
from __future__ import annotations

import sys
from collections import deque
from dataclasses import dataclass

import numpy as np

from dive_text import FILLER, HANGING, Committer, Word, clause_text, endpoint_silence, find_boundary, follows, is_hanging, strip_lead

SR = 16000
FRAME = 512                      # 32 ms, what Silero expects at 16 kHz
EDGE_S = 0.4                     # at the front of a trimmed window, words are not taken over what was heard before
#: quiet put in front of a trimmed window: without it the model now and then returns nothing for a window that starts
#: mid-sentence
CUT_PAD = np.zeros(int(0.3 * SR), np.float32)


@dataclass
class Job:
    utt: int
    audio: np.ndarray
    start: int                   # absolute sample index of audio[0]
    end: int


@dataclass
class Config:
    left_context_s: float = 8.0  # committed audio kept in front of the unconfirmed words, where decoding is quick enough
    least_context_s: float = 1.0 # and where it is not
    budget_s: float = 0.45       # a decode that takes longer than this gets less context the next time
    whole_s: float = 20.0        # in a pause all of the utterance is read once more, up to this length and...
    whole_budget_s: float = 0.9  # ...if that will take no longer than this
    min_window_s: float = 1.0    # trim only when the window is longer than the context + this
    preroll_s: float = 0.35
    first_decode_s: float = 0.18 # voiced audio before the first decode
    quiet_s: float = 0.03        # so long without voice, one frame, may be the end: it is read at once
    min_new_s: float = 0.10      # new audio needed for another decode
    hold_s: float = 0.3          # newest words stay unconfirmed
    agree_span_s: float = 0.35   # the two agreeing decodes are at least this far apart in audio
    speech_on: float = 0.5
    speech_off: float = 0.35
    speech_on_ducked: float = 0.85
    start_frames: int = 2
    max_utt_s: float = 120.0
    late_s: float = 0.5          # a pause noticed only afterwards ends the utterance from this length on
    wordless_s: float = 1.2      # so long without a word also does, though something still sounds like a voice
    behind_db: float = 10.0      # a voice this much quieter than who spoke until now, for so long, is of someone behind: a television, another room
    behind_s: float = 1.3        # one's own voice falls that far for less, but for 2 of 84 clips
    behind_all_db: float = 8.0   # and a whole utterance this much quieter than the one before or after is of someone behind
    beside_s: float = 2.0        # if it follows this closely: after a silence a quiet voice is the same person, now quieter
    recent_s: float = 30.0       # so long after somebody spoke they are who the quieter voices that follow are compared with
    max_window_s: float = 12.0   # steady noise or music commits nothing; decode cost must still stay bounded


def cleared(audio: np.ndarray) -> np.ndarray:
    """A lone short word without what is far below it for longer than a moment: while the computer plays something, that is what is
    left of it, and beside a "stop" the model makes words of that instead. Whole sentences are read as they are."""
    step = SR // 100
    power = np.square(audio[:len(audio) // step * step]).reshape(-1, step).mean(1)
    near = np.convolve(power > 10 ** -2.5 * power.max(initial=0), np.ones(21))[10:-10] > 0.5
    if near.sum() * step < 1.5 * SR:
        audio[:len(near) * step] *= np.repeat(near, step)
    return audio


class Session:
    def __init__(self, emit, vad, submit, now, config: Config | None = None, gate=None, keep=None):
        self.emit, self.vad, self.submit, self.now = emit, vad, submit, now
        self.gate = gate                                 # dive_gate.Gate, or None: messages go out without it
        self.keep = keep                                 # called with the audio and the words of each utterance, or None
        self.doing = ""                                  # what the core says it is doing
        self.cfg = config or Config()
        self.pos = 0                                     # samples fed
        self.ducked = False                              # something is playing aloud
        self.settled = False                             # and it is being taken out of the audio
        self.near: bool | None = True                    # the audio holds more than leftovers of it; None: too early to tell
        self.over: float | None = None                   # by how much more, in dB; None: nothing is playing, or too early to tell
        self.utt = 0
        self._rest = np.zeros(0, np.float32)
        self._preroll: deque = deque(maxlen=int(self.cfg.preroll_s * SR / FRAME) + 1)
        self._level_acc: list = []
        self._level_due = 0
        self._level_sent: float | None = None
        self._busy = False
        self._context = self.cfg.left_context_s          # what of it fits into the time budget now
        self._took = 0.0                                 # the last decode, in seconds
        self._pace = 0.0                                 # seconds a second of audio takes to decode, lately
        self._was_behind = False                         # known of the utterance that is being ended
        self._spoke = -200.0                             # when anybody was last heard, before this utterance
        self._front = (-200.0, 0.0)                      # how loud the last one who was not behind anybody spoke, and until when
        self._reset()

    def _reset(self):
        self.active = False
        self._speaking = False
        self._onset = 0
        self._chunks: list = []
        self._audio = np.zeros(0, np.float32)
        self._base = 0                                   # absolute index of _audio[0]
        self._first = 0                                  # where the utterance's audio begins
        self._win = 0                                    # absolute index where the next decode starts
        self._utt_start = 0
        self._asked = 0.0
        self._last_voiced = 0
        self._loud: list[tuple[int, float]] = []         # (where, dB) of each voiced frame
        self._over: list[tuple[float, float]] = []       # (when, dB) of each frame that sounds like a voice while something plays
        self._nearer: float | None = None                # where somebody much louder began to speak, not yet acted on
        self._further: float | None = None               # where only somebody much quieter went on
        self._pauses: list[tuple[float, float]] = []     # (from, to) in stream seconds, speech on both sides
        self._req_end = 0                                # end of the newest submitted window
        self._covered = 0                                # end of the newest decoded window
        self._commit = Committer(self.cfg.hold_s, self.cfg.agree_span_s)
        self._sent = 0                                   # words already sent as clauses
        self._seq = 0
        self._mid = False                                # the last one was cut: the next goes on mid-sentence

    def abort(self):
        """Mic off: forget the utterance without sending anything for it."""
        if self.active and self._speaking:
            self.emit({"t": "vad", "speaking": False})
        self._reset()
        self._preroll.clear()
        self._rest = np.zeros(0, np.float32)

    # ------------------------------------------------------------ audio in
    def feed(self, block: np.ndarray) -> None:
        data = np.concatenate([self._rest, block]) if self._rest.size else block
        n = len(data) // FRAME
        for i in range(n):
            self._frame(data[i * FRAME:(i + 1) * FRAME])
        self._rest = data[n * FRAME:].copy()
        self._maybe_decode()
        self._maybe_finish()

    def pending(self) -> bool:
        return self.active or self._busy

    def _frame(self, frame: np.ndarray) -> None:
        self.pos += FRAME
        self._level_acc.append(float(np.mean(frame * frame)))
        self._level_due += FRAME
        if self._level_due >= SR // 20:                         # 20 per second on average
            self._level_due -= SR // 20
            rms = float(np.sqrt(np.mean(self._level_acc)))
            self._level_acc.clear()
            db = 20 * np.log10(rms + 1e-6)
            v = round(float(np.clip((db + 55) / 45, 0, 1)), 3)
            v = v if v >= 0.02 else 0.0                         # the bead draws anything less as silence
            if v or self._level_sent != 0.0:                    # once is enough: each one wakes the core and the bead
                self.emit({"t": "level", "v": v})
                self._level_sent = v

        p = self.vad(frame)                              # always: it follows the sound over time
        if p >= self.cfg.speech_off and self.over is not None:
            self._over.append((self.pos / SR, self.over))
            del self._over[:-4000]                       # a film without a word of theirs
        # Nobody answers to the first half second of a sound, and by then it is known; who was speaking already goes on.
        if not self.near and (self.near is False or not self.active):
            p = 0.0
        wary = self.ducked and not self.settled
        on = self.cfg.speech_on_ducked if wary else self.cfg.speech_on
        if not self.active:
            self._preroll.append(frame.copy())
            self._onset = self._onset + 1 if p >= on else 0
            if self._onset >= self.cfg.start_frames + (2 if wary else 0):
                self._start()
            return
        self._chunks.append(frame.copy())
        voiced = p >= (on if not self._speaking else min(on, self.cfg.speech_off))
        if voiced:
            self._loud.append((self.pos, 10 * np.log10(float(np.mean(frame * frame)) + 1e-9)))
            self._compare()
            if self.pos - FRAME - self._last_voiced >= self.cfg.late_s * SR:
                self._pauses.append((self._last_voiced / SR, (self.pos - FRAME) / SR))
            self._last_voiced = self.pos
            if not self._speaking:
                self._speaking = True
                self.emit({"t": "vad", "speaking": True})
        elif self._speaking and self.pos - self._last_voiced >= 0.25 * SR:
            self._speaking = False
            self.emit({"t": "vad", "speaking": False})

    def _start(self):
        self.utt += 1
        pre = list(self._preroll)
        self._preroll.clear()
        onset = self._onset
        self._reset()
        self.active = self._speaking = True
        self._chunks = pre
        self._base = self._win = self._first = self.pos - len(pre) * FRAME
        self._utt_start = self.pos - onset * FRAME
        self._last_voiced = self.pos
        self._req_end = self._covered = self._base
        self.emit({"t": "vad", "speaking": True})

    def _window(self, start: int) -> np.ndarray:
        if self._chunks:
            self._audio = np.concatenate([self._audio, *self._chunks])
            self._chunks = []
        keep = min(self._win, max(self._first, self.pos - int(self.cfg.whole_s * SR)))
        if keep > self._base:
            self._audio = self._audio[keep - self._base:]
            self._base = keep
        audio = self._audio[start - self._base:].copy()
        return audio if self.over is None else cleared(audio)

    # ------------------------------------------------------------ decoding
    def _silent_for(self) -> float:
        return (self.pos - self._last_voiced) / SR

    def _maybe_decode(self) -> None:
        if not self.active or self._busy:
            return
        if self.pos - self._utt_start < self.cfg.first_decode_s * SR:
            return
        if self._silent_for() >= self.cfg.quiet_s:
            # in a pause only one decode matters: the first one that has all the speech plus a little quiet. A short "stop"
            # may take the model more quiet than that; until it has found a word it is asked again
            if self._covered >= self._last_voiced + self.cfg.quiet_s * SR \
                    and (self._commit.all() or self._sent or self.pos - self._req_end < self.cfg.min_new_s * SR):
                return
        elif self.pos - self._req_end < self.cfg.min_new_s * SR:
            return
        if self.pos - self._win > self.cfg.max_window_s * SR:
            self._win = self.pos - int(0.8 * self.cfg.max_window_s * SR)
        start = self._win
        whole = (self.pos - self._first) / SR
        if self._silent_for() >= self.cfg.quiet_s and whole <= self.cfg.whole_s and whole * self._pace <= self.cfg.whole_budget_s:
            start = self._first
        audio = self._window(start)
        if start > self._first:
            audio, start = np.concatenate([CUT_PAD, audio]), start - len(CUT_PAD)
        self._busy = True
        self._req_end = self.pos
        self._asked = self.now()
        self.submit(Job(self.utt, audio, start, self.pos))

    def on_result(self, job: Job, words: list[Word]) -> None:
        """`words` have times relative to the job's audio."""
        self._busy = False
        self._timed(self.now() - self._asked, (job.end - job.start) / SR)
        if not self.active or job.utt != self.utt:
            self._maybe_decode()
            return
        off = job.start / SR
        for w in words:
            w.start += off
            w.end += off
        self._covered = job.end
        quiet = job.end - self._last_voiced >= 0.25 * SR
        # Only what lies clear of a cut can be trusted: the first word of a trimmed window is often half a word.
        since = off if job.start <= self._first else off + len(CUT_PAD) / SR + EDGE_S
        self._commit.update(words, job.end / SR, quiet_tail=quiet, sent=self._sent, since=since)
        if self._nearer is not None and self._nearer < job.end / SR:
            at, self._nearer = self._nearer, None
            self._part(sum(w.start < at for w in self._commit.all()), at, behind=True)
        if self._further is not None and self._further < job.end / SR:
            at, self._further = self._further, None
            self._part(sum(w.start < at for w in self._commit.all()), at)
        self._turns(job.end / SR)
        self._publish(job.end)
        self._split()
        self._trim(job.end)
        self._maybe_finish()
        self._maybe_decode()

    def _timed(self, took: float, seconds: float) -> None:
        """Fits the context to what this machine can do now: a late clause does as much harm as a wrong one."""
        self._took = took
        if took <= 0:
            return
        pace = took / max(seconds, 1.0)
        self._pace = pace if not self._pace else 0.5 * self._pace + 0.5 * pace
        fits = self._context * min(1.5, self.cfg.budget_s / took)
        self._context = min(self.cfg.left_context_s, max(self.cfg.least_context_s, fits))

    def _publish(self, end: int) -> None:
        allw = self._commit.all()
        if not strip_lead(allw):
            return
        text = " ".join(w.text for w in allw if w.text)
        stable = " ".join(w.text for w in self._commit.words if w.text)
        msg = {"t": "partial", "utt": self.utt, "text": text, "stable": stable,
               "audio_ms": int((end - self._utt_start) / SR * 1000)}
        self.emit(self._judged(msg, allw[self._sent:] or allw, allw[:self._sent] if allw[self._sent:] else []))

    def _level(self, but: int = 0) -> float:
        """How loud this utterance is spoken, its newest frames left out if wanted."""
        return float(np.percentile([db for _, db in self._loud[:len(self._loud) - but]], 90)) if self._loud else 0.0

    def _compare(self) -> None:
        """Notices where somebody else begins to speak, by how loud they are."""
        level, lately = self._level(), int(self.cfg.behind_s * SR / FRAME)
        if len(self._loud) >= 26 and sorted(db for _, db in self._loud[-5:])[2] >= self._level(but=6) + self.cfg.behind_all_db:
            # three of the last five frames: whoever spoke until now was behind the one who begins here
            self._nearer = max(self._first / SR, self._loud[-5][0] / SR - 0.15)
            self._loud, self._further = self._loud[-5:], None
        elif self._further is None and len(self._loud) >= lately + 20 \
                and np.percentile([db for _, db in self._loud[-lately:]], 90) < level - self.cfg.behind_db:
            self._further = self._loud[-lately][0] / SR

    def _behind(self) -> bool:
        """The whole utterance is much quieter than what was said a moment ago: it is probably not the same person."""
        db, until = self._front
        return self._was_behind or self._level() < db - self.cfg.behind_all_db \
            and self._utt_start / SR - self._spoke < self.cfg.beside_s and self.pos / SR - until < self.cfg.recent_s

    def _heard(self) -> None:
        if self._loud and not self._behind():
            self._front = self._level(), self.pos / SR
        self._spoke = self._last_voiced / SR

    def _beyond(self, start: float, end: float) -> float | None:
        """How far what sounds like a voice rises, for a quarter of a second, above what is left of what the computer plays.
        If it hardly does, it was that."""
        over = [db for at, db in self._over if start <= at <= end]
        n = min(len(over), 8)
        return round(max(sum(over[i:i + n]) / n for i in range(len(over) - n + 1)), 1) if n >= 3 else None

    def _judged(self, msg: dict, words: list[Word], earlier: list[Word]) -> dict:
        """`msg` with the gate's opinion of `words`, the part of the utterance not yet sent."""
        if self._behind():
            msg["behind"] = True
        over = self._beyond(earlier[-1].end if earlier else self._first / SR, words[-1].end + 0.4) if words else None
        if over is not None:
            msg["over"] = over
        verdict = self._judge(words, earlier, sure=True)
        if verdict:
            msg["gate"] = verdict
        return msg

    def _judge(self, words: list[Word], earlier: list[Word], sure: bool = False) -> dict | None:
        if not self.gate or not words:
            return None
        try:
            said = " ".join(w.text for w in words), self.doing, " ".join(w.text for w in earlier)
            verdict = self.gate.judge(*said)
            return {**verdict, "sure": self.gate.sure(*said)} if sure else verdict
        except Exception as exc:                         # noqa: BLE001  (speech goes on; the core asks its listener)
            print(f"dive-gate: off, judging failed: {type(exc).__name__}: {exc}", file=sys.stderr, flush=True)
            self.gate = None
            return None

    def _clause(self, words: list[Word], final: bool, end_at: float | None = None, cut: bool = False, whole: str = "") -> None:
        """`whole`: all of the utterance, when what went out before was misheard."""
        text = clause_text(words, goes_on=self._mid)
        if not text or all(w.norm in FILLER for w in words):
            if final and self._seq:
                # The core has the first part already and is waiting for the end.
                self.emit({"t": "clause", "utt": self.utt, "seq": self._seq, "text": "", "final": True, **({"whole": whole} if whole else {})})
            return
        end = words[-1].end if end_at is None else end_at
        msg = {"t": "clause", "utt": self.utt, "seq": self._seq, "text": text, "final": final,
               "end_ms": int(max(0.0, end - self._utt_start / SR) * 1000)}
        if cut:
            msg["cut"] = True
        if not self._mid and follows(words):
            msg["then"] = True
        if whole:
            msg["whole"] = whole
        began, msg["decode_ms"] = self.now(), int(self._took * 1000)
        if final:
            msg["quiet_ms"] = int(self._silent_for() * 1000)
        msg = self._judged(msg, words, self._commit.all()[:self._sent])
        msg["gate_ms"] = int((self.now() - began) * 1000)
        msg["lag_ms"] = int(max(0.0, self.now() - end) * 1000)      # after judging: that time is part of the lag
        self.emit(msg)
        self._seq += 1
        self._mid = cut

    def cut(self, utt: int, sure: bool = False) -> None:
        """The core wants to begin on what is certain of this utterance, wherever that ends. At least the newest word stays
        back, and so does one that says nothing without the next; two words are too thin to begin on, unless it is `sure` that they are
        a command: then a sound such as "um" stands behind them."""
        words = self._commit.all()
        n = min(len(self._commit.words), len(words) - 1)
        while n > self._sent and words[n - 1].norm in HANGING | FILLER:
            n -= 1
        if sure and any(w.norm not in FILLER for w in words[n:]):
            return                      # a word of the command itself isn't certain yet: without it, it would be another
        if self.active and utt == self.utt and n - self._sent > (1 if sure else 2) and not is_hanging(words[self._sent:n]):
            self._clause(words[self._sent:n], False, cut=not sure)
            self._sent = n

    def _split(self) -> None:
        while True:
            allw = self._commit.all()
            cut = find_boundary(allw, self._sent, len(self._commit.words))
            if cut is None:
                return
            self._clause(allw[self._sent:cut], False)
            self._sent = cut

    def _turns(self, end: float) -> None:
        """Ends the utterance at a pause that was already over when its words came in: decodes are late on a busy machine, and people
        talking in turn would otherwise become one endless sentence."""
        while cut := self._turn(end):
            self._part(*cut)

    def _part(self, n: int, at: float, behind: bool = False) -> None:
        """Ends the utterance with its first `n` words, at `at`; what follows is the next one."""
        since, heard = self._commit.newest
        words = self._commit.take(n, at)
        rest, self._commit = self._commit, Committer(self.cfg.hold_s, self.cfg.agree_span_s)
        self._commit.words, self._commit.newest = words, (since, [w for w in heard if w.start < at])
        self._was_behind = behind
        if words:
            self._split()
            self._last(None)
            self._kept(int(at * SR))
        self._was_behind = False
        self._commit = rest
        if not behind:
            self._heard()
        self._spoke = at
        self._loud = [x for x in self._loud if x[0] >= at * SR]
        self.utt += 1
        # A cut or a clause may have taken words from past the pause already: those are not to be sent again.
        self._sent, self._seq = max(0, self._sent - n), 0
        self._mid = self._mid and self._sent > 0
        self._pauses = [p for p in self._pauses if p[0] >= at]
        self._win = self._first = max(self._win, int(at * SR))
        self._utt_start = self._win

    def _turn(self, end: float) -> tuple[int, float] | None:
        """(how many words come before the first pause that ends the utterance, a moment in that pause)"""
        words = self._commit.all()
        gaps = [(a.end, b.start) for a, b in zip(words, words[1:]) if b.start - a.end >= self.cfg.wordless_s]
        if words:
            gaps.append((words[-1].end, end))
        gaps = [(a, b, self.cfg.wordless_s) for a, b in gaps] + [(a, b, self.cfg.late_s) for a, b in self._pauses if b <= end]
        for a, b, least in sorted(gaps):
            at = a + min(0.2, (b - a) / 2)
            n = sum(w.start < at for w in words)
            if n and b - a >= least and b - a >= self._need(words[self._sent:n] or words[:n], words[:self._sent] if self._sent < n else []):
                return n, at
        return None

    def _trim(self, end: int) -> None:
        """Move the decode window forward past committed words, keeping some context in front."""
        cfg = self.cfg
        done, context = self._commit.words, min(self._context, cfg.left_context_s)
        if not done or end - self._win <= (context + cfg.min_window_s) * SR:
            return
        nxt = self._commit.tail[0].start if self._commit.tail else done[-1].end
        target = nxt - context
        cut = None
        for i in range(len(done) - 1, -1, -1):
            if done[i].start <= target:
                cut = done[i].start - 0.08
                break
        if context <= 0:
            cut = min(nxt, done[-1].end + 0.08)
        if cut is not None:
            self._win = max(self._win, int(cut * SR))

    # ------------------------------------------------------------ end of utterance
    def _need(self, pending: list[Word], earlier: list[Word]) -> float:
        """How long a pause after `pending` ends the utterance."""
        verdict = self._judge(pending, earlier)
        return endpoint_silence(pending, self.gate.sure_whole(verdict["whole"]) if verdict else None)

    def _maybe_finish(self) -> None:
        if not self.active:
            return
        quiet = self._silent_for()
        pending = self._commit.all()[self._sent:]
        have_all = self._covered >= self._last_voiced + self.cfg.quiet_s * SR
        need = self._need(pending, self._commit.all()[:self._sent]) if quiet >= self.cfg.quiet_s and have_all else endpoint_silence(pending)
        if not self._commit.all() and self._sent == 0:
            need = 0.6
        # on a busy machine a decode can take seconds: ending before it arrives would lose the last words
        if (quiet >= need and have_all) or quiet >= 8.0 \
                or (self.pos - self._utt_start) / SR >= self.cfg.max_utt_s:
            self.finish()

    def _last(self, voice_end: float | None) -> None:
        """The clause that ends the utterance, with all of it when the newest decode heard what was sent before differently."""
        rest = self._commit.all()[self._sent:]
        whole = ""
        if self._sent:
            again = self._commit.reread()
            said = [w.norm for w in self._commit.words[:self._sent] + rest if w.norm not in FILLER]
            if [w.norm for w in again if w.norm not in FILLER] != said:
                whole = clause_text(again)
        end = None
        if rest and voice_end is not None:
            # the model's word ends run early; in front of silence the VAD knows better
            end = max(rest[-1].end, voice_end) if voice_end - rest[-1].end < 0.6 else rest[-1].end
        self._clause(rest, True, end, whole=whole)

    def _kept(self, end: int) -> None:
        words = [w for w in self._commit.reread() if w.text]
        if self.keep and words:
            start = max(self._first, self.pos - int(self.cfg.whole_s * SR))
            self.keep(self._window(max(start, self._base))[:max(0, end - max(start, self._base))], " ".join(w.text + w.punct for w in words))

    def finish(self) -> None:
        if not self.active:
            return
        self._commit.flush()
        self._publish(self.pos)
        self._split()
        self._last(self._last_voiced / SR)
        self._kept(self.pos)
        if self._speaking:
            self.emit({"t": "vad", "speaking": False})
        self._heard()
        self._reset()
