"""The voice itself: NeuTTS Mini 1 by Neuphonic, on the processor and without a network. Another model needs only what NeuTTS has here.

Its files are fetched once (`dive_speak.py --fetch`) and lie in stt/speak, which a new version of Computer Dive leaves in place.
The licence (NeuTTS Open License 1.1, kept beside them) allows passing them on, but no commercial use from a million dollars of
yearly revenue on.
"""
from __future__ import annotations

import hashlib
import http.client
import json
import os
import sys
import urllib.error
import urllib.parse
import urllib.request
import warnings
from pathlib import Path
from typing import Iterator

import numpy as np

import dive_clean

ROOT = Path(__file__).resolve().parent.parent
FILES = {                                              # name: (bytes, sha256)
    "neutts-backbone-q8_0.gguf": (54083840, "03385d49ed39ff33cb560cb996b4d687c2bd504d9f9cc4bc1e829ee6deb7c119"),
    "neutts-decoder-q8_0.gguf": (24452704, "3d08dd4dc9ba827b15aa14dc6e3f84bf5fee78d72f4e70ceb204090025bdc72d"),
    "neutts-voice-encoder-q8_0.gguf": (49207712, "716fae94ff76eabd4dca162e6b07f37f4c8b020478bf67ee84dc0b7f9a7a4f08"),
    "LICENSE": (None, None),
    "THIRD_PARTY_NOTICES.md": (None, None),
    "dpdfnet2_48khz_hr.onnx": (10493337, "7f0575a5cec0ba4ffd8f8bd657e06d007e4ccdd955d76faab922b9d3291dc14b"),
}
CLEANER = "dpdfnet2_48khz_hr.onnx"                     # what takes the noise out of a recording (dive_clean.py); speaking works without it
ELSEWHERE = {CLEANER: f"https://huggingface.co/Ceva-IP/DPDFNet/resolve/dd6818d00f50c836fed43a6243ebe49116de5964/onnx/{CLEANER}"}
# Unchanged copies of Neuphonic's files, whose own page (neuphonic/neutts-mini-1) asks for an account.
FROM = "https://huggingface.co/heisck/computer-dive-voice/resolve/c266a4b3d7f7b0632a2710dbe20338729a27cc32/"


def folder() -> Path:
    return Path(os.environ.get("DIVE_SPEAK_MODEL") or ROOT / "stt/speak")


def _sum(at: Path) -> str:
    with open(at, "rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def fetch(to: Path | None = None, base: str | None = None) -> None:
    """Gets what isn't there yet. A broken-off download goes on where it was."""
    to, base = to or folder(), base or os.environ.get("DIVE_SPEAK_FROM")
    to.mkdir(parents=True, exist_ok=True)
    for name in FILES:
        try:
            _fetch(name, to, base)
        except SystemExit as exc:
            if name != CLEANER:
                raise
            print(f"{exc}\nWithout it speaking works all the same, only a recorded voice keeps its noise.", file=sys.stderr)


def _fetch(name: str, to: Path, base: str | None) -> None:
    size, digest = FILES[name]
    at, part = to / name, to / f"{name}.part"
    if at.exists():
        return
    have = part.stat().st_size if part.exists() else 0
    if size is None or have >= size:               # nothing to go on from
        part.unlink(missing_ok=True)
        have = 0
    url = base + name if base else ELSEWHERE.get(name, FROM + name)
    ask = urllib.request.Request(url, headers={"Range": f"bytes={have}-"} if have else {})
    try:
        with urllib.request.urlopen(ask, timeout=30) as r, open(part, "ab" if r.status == 206 else "wb") as f:
            while block := r.read(1 << 18):
                f.write(block)
    except urllib.error.HTTPError as exc:
        sys.exit(f"{name}: {urllib.parse.urlsplit(url).hostname} answered {exc.code} {exc.reason}")
    except (OSError, http.client.HTTPException) as exc:
        sys.exit(f"The connection broke at {name} ({exc}). Run this again, it goes on from there.")
    if digest and _sum(part) != digest:
        part.unlink()
        sys.exit(f"{name} came damaged; run this again")
    part.replace(at)


class NeuTTS:
    about = "NeuTTS Mini 1"
    FIRST = "amelia"
    OTHER = "The transcript doesn't"                   # how its warnings about other words than those written begin

    def __init__(self):
        os.environ["NEUTTS_TELEMETRY"] = "0"           # it counts its use and reports that unless told not to
        os.environ["DO_NOT_TRACK"] = "1"
        os.environ["HF_HUB_OFFLINE"] = "1"
        at = folder()
        if lacking := [n for n, (size, _) in FILES.items() if size and n != CLEANER and not (at / n).exists()]:
            raise FileNotFoundError(f"the voice isn't installed ({lacking[0]} isn't in {at}); voice/dive_speak.py --fetch gets it")
        from neutts import NeuTTSMini
        self._tts = NeuTTSMini(str(at), n_threads=int(os.environ.get("DIVE_SPEAK_THREADS", "2")), seed=7, neural_engine="off", watermark=False, telemetry=False)
        self.rate = self._tts.sample_rate
        self._own: list[str] = []
        self._language = {n: v["language"] for n, v in json.loads(
            (Path(sys.modules["neutts"].__file__).parent / "voices/voices.json").read_text(encoding="utf-8")).items()}

    def voices(self) -> list[str]:
        # Japanese would need its dictionary, another 107 MB.
        return self._own + [n for n in sorted(self._language, key=lambda n: self._language[n] != "en") if self._language[n] != "ja"]

    def stream(self, text: str, voice: str) -> Iterator[tuple[np.ndarray, list[tuple[str, float]]]]:
        """The sound as it is made, with the words it became certain of: as they are said ("three"), and when, in seconds from the start."""
        voice = voice if voice in self.voices() else self.FIRST
        for audio, words in self._tts.infer_stream_with_words(text, speaker=voice, language=self._language.get(voice, "en")):
            yield audio, [(w.text, w.start) for w in words]

    def know(self, name: str, folder: Path, text: str) -> str:
        """Learns a voice from NAME.wav, or from what it made of it before. Gives what could be better about the recording."""
        made = folder / f"{name}.mtv"
        with warnings.catch_warnings(record=True) as said:
            warnings.simplefilter("always")
            if made.exists():
                try:
                    self._tts.add_voice(name, str(made), text)
                except Exception:                      # noqa: BLE001  (made by another version)
                    made.unlink()
            if not made.exists():
                self._tts.add_voice(name, str(folder / f"{name}.wav"), text, save_as=str(made))
        why = [str(w.message) for w in said]
        if name not in self._own:
            self._own.append(name)
        if any(w.startswith(self.OTHER) for w in why):
            self.unknow(name)
            made.unlink(missing_ok=True)
            raise ValueError("Other words were heard than those above. Read them once more.")
        return why[0] if why else ""

    def unknow(self, name: str) -> None:
        if name in self._own:
            self._tts.remove_voice(name)
            self._own.remove(name)


def cleaner():
    """What takes the noise out of a recording, if it is there."""
    at = folder() / CLEANER
    return dive_clean.Cleaner(at) if at.exists() else None


def load():
    return NeuTTS()
