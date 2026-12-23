"""Phonon-2.5 English (fermion) and Silero VAD."""
from __future__ import annotations

import os
import urllib.request
from pathlib import Path

import numpy as np

from dive_text import Word, make_word

SR = 16000
VAD_URL = "https://github.com/snakers4/silero-vad/raw/v6.3/src/silero_vad/data/silero_vad.onnx"
VAD_PATH = Path(os.environ.get("DIVE_VAD_MODEL", Path.home() / ".cache/computer-dive/vad/silero_vad-v6.3.onnx"))
MODEL = os.environ.get("DIVE_STT_MODEL", "phonon-2.5-en")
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


class Phonon:
    def __init__(self, threads: int = DEFAULT_THREADS):
        os.environ.setdefault("FERMION_CPU_THREADS", str(threads))
        import fermion
        self.speech = fermion.load_speech(MODEL, quiet=True)
        self._applied: list[str] = []
        self.set_hotwords([])
        self.transcribe(np.random.default_rng(0).standard_normal(SR).astype(np.float32) * 0.02)  # warm up

    def set_hotwords(self, words) -> None:
        """Safe from any thread; applied before the next decode."""
        words = [w for w in (" ".join(str(w).split()) for w in words) if 0 < len(w) <= 32]
        have = {w.lower() for w in words}
        self._hotwords = (words[:25 - len(BASE_HOTWORDS)] + [w for w in BASE_HOTWORDS if w.lower() not in have])[:25]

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
