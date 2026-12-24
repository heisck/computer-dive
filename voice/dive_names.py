"""Puts names right that were heard as other words: "wiki PDA" is Wikipedia, "T three code" is T3 Code.

A recogniser writes a coined name it doesn't know as words it does. Biasing it doesn't help where it never got as far as the name.
Only two things are changed, for a wrong name is worse than an odd spelling: words that make up a name letter by letter, and words that
sound nearly like a coined one (with a capital or a number inside, or in `KNOWN`), which can't be meant as something else.
"""
from __future__ import annotations

import os
import re
from functools import lru_cache
from pathlib import Path

from dive_text import Word

#: coined names of what people open most, and often misheard
KNOWN = ("Wikipedia", "YouTube", "WhatsApp", "GitHub", "Spotify", "Firefox", "LibreOffice", "ChatGPT", "TikTok")
NUMBERS = {"zero": "0", "one": "1", "two": "2", "three": "3", "four": "4", "five": "5", "six": "6", "seven": "7", "eight": "8", "nine": "9"}
#: said as such
NOT = {"what's up", "whats up"}
VOWELS = set("aeiouy")
NEAR = {frozenset(p) for p in ("dt", "bp", "gk", "sz", "fv", "ck", "cs", "mn", "kq", "gj")}


def letters(text: str) -> str:
    words = re.findall(r"[a-z]+|\d", text.lower().replace("’", "").replace("'", ""))
    return "".join(NUMBERS.get(w, w) for w in words)


@lru_cache(4096)
def apart(a: str, b: str) -> float:
    """How different two strings of letters sound: a vowel counts half, and so does one consonant for its neighbour."""
    a, b = (re.sub(r"(.)\1", r"\1", x.replace("ph", "f")) for x in (a, b))
    drop = lambda c: 0.5 if c in VOWELS else 1.0
    row = [0.0]
    for c in b:
        row.append(row[-1] + drop(c))
    for x in a:
        last, row = row, [row[0] + drop(x)]
        for j, y in enumerate(b):
            swap = 0.0 if x == y else 0.5 if {x, y} <= VOWELS or frozenset((x, y)) in NEAR else 1.0
            row.append(min(last[j] + swap, last[j + 1] + drop(x), row[j] + drop(y)))
    return row[-1]


def coined(name: str) -> bool:
    return name in KNOWN or bool(re.search(r"[a-z][A-Z]|[A-Za-z]\d", name))


def installed() -> list[str]:
    """The names of the programs on this computer, as its menu shows them."""
    data = [os.environ.get("XDG_DATA_HOME") or str(Path.home() / ".local/share"), *(os.environ.get("XDG_DATA_DIRS") or "/usr/local/share:/usr/share").split(":"),
            "/var/lib/flatpak/exports/share", str(Path.home() / ".local/share/flatpak/exports/share")]
    names = {}
    for folder in dict.fromkeys(data):
        for f in sorted(Path(folder, "applications").glob("*.desktop")):
            try:
                entry = f.read_text(errors="ignore").split("\n[")[0]
            except OSError:
                continue
            name = re.search(r"^Name=(.{2,32})$", entry, re.M)
            if name and not re.search(r"^NoDisplay=true", entry, re.M):
                names[name[1].strip()] = None
    return list(names)


class Names:
    def __init__(self, own=()):
        self._own = list(own)
        self.set([])

    def set(self, words) -> None:
        """What is on the screen now, beside what is always known. Safe from any thread."""
        table = []
        for name in dict.fromkeys([*self._own, *KNOWN, *words]):
            key, parts = letters(name), len(re.findall(r"[A-Z]?[a-z']+|[A-Z]+(?![a-z])|\d", name))
            if len(key) >= 5:
                table.append((name, key, max(2, parts), coined(name) and len(key) >= 6))
        self._most = max(t[2] for t in table)
        by: dict[str, list] = {}
        for t in sorted(table, key=lambda t: -len(t[1])):
            by.setdefault(t[1][0], []).append(t)
        self._table = by

    def fix(self, words: list[Word]) -> list[Word]:
        out, i = [], 0
        while i < len(words):
            name, n = self._at(words, i)
            if n:
                run, parts = words[i:i + n], name.split()
                step = (run[-1].end - run[0].start) / len(parts)
                out += [Word(p, run[-1].punct if k == len(parts) - 1 else "", run[0].start + k * step, run[0].start + (k + 1) * step) for k, p in enumerate(parts)]
            else:
                out.append(words[i])
            i += n or 1
        return out

    def _at(self, words: list[Word], i: int) -> tuple[str, int]:
        runs = []                                        # (as said, its letters) for one word from here, two, three ...
        for n in range(1, min(self._most, len(words) - i) + 1):
            if n > 1 and words[i + n - 2].punct[:1] in tuple(".?!;"):
                break
            said = " ".join(w.text for w in words[i:i + n])
            runs.append((said, letters(said)))
        first = runs[0][1][:1]
        for name, key, most, loose in self._table.get(first, ()):
            for n, (said, have) in enumerate(runs[:most], 1):
                if have == key:
                    # The same words are left as they were written.
                    return (name, n) if n != len(name.split()) else ("", 0)
                if loose and abs(len(have) - len(key)) <= 3 and said.lower().replace("’", "'") not in NOT \
                        and not have.startswith(key) and not key.startswith(have) and apart(have, key) <= 0.2 * len(key):
                    return name, n
        return "", 0
