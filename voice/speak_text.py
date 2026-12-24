"""What of an answer is said aloud, and in which pieces. Pure Python, no model."""
from __future__ import annotations

import re

FENCE = re.compile(r"```.*?(?:```|\Z)", re.S)
LINKED = re.compile(r"!?\[([^\]]*)\]\([^)\s]*\)")
URL = re.compile(r"(?:https?://|www\.)[^\s<>\"')\]]*[^\s<>\"')\].,;:!?]", re.I)
CODE = re.compile(r"`([^`\n]*)`")
PLAIN = re.compile(r"[\w' -]+(?:\.\w{1,5})?")                  # words, or a file's name: read out as they are
PICTURES = re.compile("[\U0001F000-\U0001FAFF\u2190-\u21ff\u2300-\u27bf\u2900-\u297f\u2b00-\u2bff\ufe0f\u200d\U000E0000-\U000E007F]+")
PATH = re.compile(r"(?<![\w/\\.])(?:~|[A-Za-z]:|\.{1,2})?(?:[/\\][\w.@+~-]+){2,}[/\\]?")   # a file, called by its last name
MARKS = re.compile(r"\*{2,3}|__|~~|(?<!\w)[*_](?=\w)|(?<=[\w.!?,])[*_](?!\w)|</?[a-z][^<>]*>|(?<!\S)[:;]-?[()DP](?!\S)|[`\u200b-\u200f\ufeff]")
LEAD = re.compile(r"^\s*(?:[-*+•]\s+|#{1,6}\s+|>\s+|\d{1,2}[.)]\s+)")
END = re.compile(r"[.!?…]+[\"'”’)\]]*(?=\s)|\n")
SOFT = re.compile(r"[,;:](?=\s)|(?<!\d)\s[–—-](?=\s)")
SHORT = re.compile(r"(?:\b(?:Mr|Mrs|Ms|Dr|St|vs|etc|No|approx|[eE]\.g|[iI]\.e)|\b[A-Z])\.$")
FIRST = 5                                                       # words before a comma that are worth starting on
MOST = 260                                                      # letters in one piece, if it has a comma to part at
EVER = 360                                                      # and if not: the voice stops at 30 seconds


def clean(text: str) -> str:
    """The words of it. Code, addresses and pictures are for the eyes."""
    text = FENCE.sub(" ", text)
    text = LINKED.sub(r"\1", text)
    text = URL.sub("the link", text)
    text = PATH.sub(lambda m: re.split(r"[/\\]", m[0].rstrip("/\\"))[-1], text)
    text = CODE.sub(lambda m: m[1] if PLAIN.fullmatch(m[1]) else "the code on the screen", text)
    text = PICTURES.sub(" ", LEAD.sub("", text))
    text = re.sub(r"\s*\|\s*", ", ", text.strip(" |")) if "|" in text else text
    text = re.sub(r"(?<=\d)\s?–\s?(?=[$€£¥]?\d)", " to ", text)            # 9–17
    text = re.sub(r"\s+(?:[–—]+|-{1,2})(?:\s+|$)", ", ", text)             # a dash before a number is read as a minus
    text = re.sub(r"\s+", " ", MARKS.sub("", text)).strip()
    text = re.sub(r"\s+([.,;:!?])", r"\1", text)
    return text if re.search(r"\w", text) else ""


class Pieces:
    """Takes an answer as it is being written and gives what can be said already."""

    def __init__(self):
        self.rest = ""
        self.begun = False

    def feed(self, text: str, end: bool = False) -> list[str]:
        self.rest += text
        out = []
        while (cut := self._cut(end)) is not None:
            piece, self.rest = clean(self.rest[:cut]), self.rest[cut:]
            if piece:
                self.begun = True
                out.append(piece if piece.rstrip("\"'”’)]")[-1:] in tuple(".!?…,;:。！？") else piece + ".")
        return out

    def _cut(self, end: bool) -> int | None:
        rest = self.rest
        if not rest.strip():
            return None
        # What is still open may turn out to be code or an address.
        whole = rest if end else rest[:self._open(rest)]
        for m in END.finditer(whole):
            if m[0] != "\n" and SHORT.search(rest[:m.end()]):
                continue
            if m[0] != "\n" and re.fullmatch(r"\s*\d{1,2}\.", rest[:m.end()]):
                continue                                        # "1." at the start of a line numbers it
            if "```" in rest[:m.end()] and rest[:m.end()].count("```") % 2:
                continue
            return m.end()
        if not self.begun or len(whole) > MOST:
            soft = [m.end() for m in SOFT.finditer(whole) if len(whole[:m.end()].split()) >= FIRST and whole[:m.end()].count("`") % 2 == 0]
            if soft and len(whole) > soft[0] + 1:
                return max((s for s in soft if s <= MOST), default=soft[0]) if self.begun else soft[0]
        if len(whole) > EVER and "```" not in whole:
            return whole.rfind(" ", 0, EVER) + 1 or EVER
        return len(rest) if end else None

    @staticmethod
    def _open(rest: str) -> int:
        """Up to where nothing is left open."""
        if rest.count("```") % 2:
            return rest.rfind("```")
        if CODE.sub("", FENCE.sub("", rest)).count("`") % 2:
            return rest.rfind("`")
        return len(rest)
