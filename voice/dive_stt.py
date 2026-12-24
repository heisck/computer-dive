"""Speech to text and Silero VAD.

Parakeet runs on the graphics chip, through transcribe.cpp and Vulkan. A computer without one gets Phonon-2.5 (fermion), the
faster of the two on a processor."""
from __future__ import annotations

import hashlib
import importlib.util
import os
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path

import numpy as np

from dive_text import Word, make_word

SR = 16000
VAD_URL = "https://github.com/snakers4/silero-vad/raw/v6.3/src/silero_vad/data/silero_vad.onnx"
VAD_PATH = Path(os.environ.get("DIVE_VAD_MODEL", Path.home() / ".cache/computer-dive/vad/silero_vad-v6.3.onnx"))
#: the folder and the file are the publisher's (NVIDIA Open Model License); 731 MB
PARAKEET = "parakeet-unified-en-0.6b"
PARAKEET_URL = f"https://huggingface.co/handy-computer/{PARAKEET}-gguf/resolve/main/{PARAKEET}-Q8_0.gguf"
PARAKEET_SHA = "4b50b6dd862bf6e346929aaf4f5eaacec003bfa3f56462d6c874b41ef2f38795"
PARAKEET_PATH = Path.home() / f".cache/computer-dive/stt/{PARAKEET}-Q8_0.gguf"
PHONON = "phonon-2.5-en"
#: a .gguf file or the name of a Phonon model, to choose by hand
MODEL = os.environ.get("DIVE_STT_MODEL", "")
#: 6 of the i5-1335U's 12 threads: as fast as 4 or faster in the timings here (clearly faster when the machine is busy).
#: 8 is faster again under load but takes more CPU from the rest of the agent. DIVE_STT_THREADS overrides.
DEFAULT_THREADS = min(6, max(2, (os.cpu_count() or 4) // 2))
#: always biased towards, after the core's on-screen names; the control words matter most ("wait" was heard as "wake")
BASE_HOTWORDS = ("Stop", "Wait", "YouTube", "Gmail")


class SileroVad:
    def __init__(self, path: Path = VAD_PATH):
        import onnxruntime as ort
        if not path.exists():
            path.parent.mkdir(parents=True, exist_ok=True)
            tmp = path.with_suffix(".tmp")
            urllib.request.urlretrieve(VAD_URL, tmp)
            os.replace(tmp, path)
        opts = ort.SessionOptions()
        opts.intra_op_num_threads = opts.inter_op_num_threads = 1
        self.session = ort.InferenceSession(str(path), sess_options=opts, providers=["CPUExecutionProvider"])
        self.reset()

    def reset(self):
        self._state = np.zeros((2, 1, 128), np.float32)
        self._context = np.zeros(64, np.float32)

    def __call__(self, frame: np.ndarray) -> float:
        x = np.concatenate([self._context, frame]).astype(np.float32)[None]
        self._context = x[0, -64:]
        out, self._state = self.session.run(None, {"input": x, "state": self._state, "sr": np.array(SR, np.int64)})
        return float(out[0, 0])


def fetch(url: str, path: Path, sha: str) -> Path:
    """The file, downloaded once; a download that broke off goes on where it stopped."""
    if path.exists():
        return path
    path.parent.mkdir(parents=True, exist_ok=True)
    part = path.with_suffix(".part")
    have = part.stat().st_size if part.exists() else 0
    ask = urllib.request.Request(url, headers={"Range": f"bytes={have}-"} if have else {})
    try:
        with urllib.request.urlopen(ask, timeout=30) as src, part.open("ab" if src.status == 206 else "wb") as dst:
            while block := src.read(1 << 20):
                dst.write(block)
                if sys.stdout.isatty():
                    print(f"\r{path.name}: {dst.tell() // 1_000_000} MB", end="", flush=True)
    except urllib.error.HTTPError as exc:
        if exc.code != 416:                       # 416: all of it was there already
            raise
    with part.open("rb") as f:
        if hashlib.file_digest(f, "sha256").hexdigest() != sha:
            part.unlink()
            raise OSError(f"{path.name}: the download is damaged; try again")
    os.replace(part, path)
    return path


def hotwords(words) -> list[str]:
    words = [w for w in (" ".join(str(w).split()) for w in words) if 0 < len(w) <= 32]
    have = {w.lower() for w in words}
    return (words[:25 - len(BASE_HOTWORDS)] + [w for w in BASE_HOTWORDS if w.lower() not in have])[:25]


def graphics() -> bool:
    """Is there a graphics chip that transcribe.cpp can use?"""
    try:
        import transcribe_cpp as tc
        return any(d.device_type in ("gpu", "igpu") for d in tc.backends())
    except Exception:                             # noqa: BLE001  (not installed, or its library doesn't load here)
        return False


def phonon() -> bool:
    return importlib.util.find_spec("fermion") is not None


def load(threads: int = DEFAULT_THREADS):
    """The recogniser this computer runs best, warm."""
    if MODEL.endswith(".gguf"):
        return Parakeet(Path(MODEL), threads)
    if not MODEL and (graphics() or not phonon()):
        stt = Parakeet(fetch(PARAKEET_URL, PARAKEET_PATH, PARAKEET_SHA), threads)
        if stt.quick or not phonon():
            return stt
    return Phonon(threads)


class Parakeet:
    def __init__(self, path: Path, threads: int = DEFAULT_THREADS):
        import transcribe_cpp as tc
        tc.set_log_callback(lambda *_: None)
        self._path, self._threads = path, threads
        self._open()
        self.name = f"{path.stem} on {self.model.backend}"
        self.set_hotwords([])
        for s in (0.5, 1, 2, 4, 8):               # the first run of each length sets up the chip for it; a lone word is short
            self._time(s)
        #: an old graphics chip may be slower than the processor; the best of a few, for other programs may be busy too
        self.quick = min(self._time(4) for _ in range(3)) < 1.2

    def _open(self) -> None:
        import transcribe_cpp as tc
        self.model = tc.Model(self._path)
        self._takes_names = self.model.supports("vocabulary")
        on_chip = "cpu" not in self.model.backend.lower()
        self.session = self.model.session(n_threads=min(2, self._threads) if on_chip else self._threads)

    def _time(self, seconds: float) -> float:
        t = time.perf_counter()
        self.transcribe(np.random.default_rng(0).standard_normal(int(SR * seconds)).astype(np.float32) * 0.02)
        return time.perf_counter() - t

    def set_hotwords(self, words) -> None:
        """Safe from any thread; applied before the next decode."""
        self._hotwords = hotwords(words)

    def transcribe(self, audio: np.ndarray) -> list[Word]:
        how = {"timestamps": "word", "language": "en", **({"vocabulary": self._hotwords} if self._takes_names else {})}
        try:
            result = self.session.run(audio, **how)
        except Exception:                         # noqa: BLE001  (the chip was reset, as after sleep: once more from the start)
            self._open()
            result = self.session.run(audio, **how)
        words = [make_word(w.text.strip(), w.t0_ms / 1000, w.t1_ms / 1000) for w in result.words]
        return [w for w in words if w.norm]


class Phonon:
    def __init__(self, threads: int = DEFAULT_THREADS):
        os.environ.setdefault("FERMION_CPU_THREADS", str(threads))
        import fermion
        self.name = MODEL or PHONON
        self.speech = fermion.load_speech(self.name, quiet=True)
        self._applied: list[str] = []
        self.set_hotwords([])
        self.transcribe(np.random.default_rng(0).standard_normal(SR).astype(np.float32) * 0.02)  # warm up

    def set_hotwords(self, words) -> None:
        """Safe from any thread; applied before the next decode."""
        self._hotwords = hotwords(words)

    def transcribe(self, audio: np.ndarray) -> list[Word]:
        if self._hotwords != self._applied:
            self._applied = self._hotwords
            self.speech.set_hotwords(self._applied)
        try:
            result = self.speech.transcribe_array_detailed(audio)
        except Exception:
            if not self._applied:
                raise
            self.speech.set_hotwords([])          # a name the automaton cannot take; hear without bias instead
            result = self.speech.transcribe_array_detailed(audio)
        words = [make_word(w["text"], w["start"], w["end"]) for w in (result.words or [])]
        if not words and result.text.strip():   # no timings from this kernel build: spread the words evenly
            raw = result.text.split()
            step = len(audio) / SR / len(raw)
            words = [make_word(r, i * step, (i + 1) * step) for i, r in enumerate(raw)]
        return [w for w in words if w.norm]


if __name__ == "__main__":
    # For install.sh: gets what is needed and tries it. 3 = this computer wants Phonon, which isn't here yet.
    SileroVad()
    if not MODEL and not graphics() and not phonon():
        sys.exit(3)
    best = load()
    print(f"\r{best.name}")
    sys.exit(0 if isinstance(best, Phonon) or best.quick else 3)
