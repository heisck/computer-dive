"""Finger snaps, claps, knocks and doorbells, told apart from everything else a microphone hears.

Where a sound begins suddenly, a third or half of a second of it goes to a small model (`sounds/model.onnx`, made by
`sounds/train.py`) that says which of ours it was, if any. Nothing is loaded or worked out until a sound is asked for.
"""
from __future__ import annotations

import threading
from pathlib import Path

import numpy as np

SR = 16000
MODEL = Path(__file__).parent / "sounds" / "model.onnx"
NAMES = ("finger snap", "clap", "knock", "doorbell")
STEP = 160
#: how much is heard before deciding: 0.05 s before the sound begins, and the rest after it
BEFORE = 800
WINDOWS = (5120, 7680)
#: which window each sound is judged on, and how sure the model must be. A snap is over sooner.
RULE = {"finger snap": (0, 0.7), "clap": (1, 0.75), "knock": (1, 0.9), "doorbell": (1, 0.7)}


class Judge:
    """How likely each of NAMES, or something else (the last), is what a piece of sound begins with."""

    def __init__(self, path: Path = MODEL):
        import onnxruntime as ort
        opts = ort.SessionOptions()
        opts.intra_op_num_threads = opts.inter_op_num_threads = 1
        #: a microphone that cleans up noise gives true silence, which the model never heard in training
        self.hiss = np.random.default_rng(0).standard_normal(WINDOWS[-1]).astype(np.float32) * 3e-4
        self.session = ort.InferenceSession(str(path), sess_options=opts, providers=["CPUExecutionProvider"])

    def __call__(self, x: np.ndarray) -> np.ndarray:
        return self.session.run(None, {"waveform": (x + self.hiss[:len(x)])[None].astype(np.float32)})[0][0]


class Onsets:
    """Where a sound jumps well above what was there before."""

    def __init__(self):
        self.pos = 0
        self.bg: float | None = None
        self.last = -SR
        self.rest = np.zeros(0, np.float32)

    def feed(self, block: np.ndarray) -> list[int]:
        a = np.concatenate([self.rest, block])
        n = len(a) // STEP
        self.rest = a[n * STEP:]
        found = []
        for e in (a[:n * STEP].reshape(n, STEP) ** 2).mean(1) + 1e-9:
            if self.bg is None:
                self.bg = e
            if e > self.bg * 12 and e > 4e-6 and self.pos - self.last > SR // 4:
                found.append(self.pos)
                self.last = self.pos
            k = 0.05 if e < self.bg * 4 else 0.02
            self.bg += (e - self.bg) * k
            self.pos += STEP
        return found


class Sounds:
    """Feed it the microphone; it gives back the wanted sounds as they happen."""

    def __init__(self, failed=lambda exc: None):
        self.want: tuple[str, ...] = ()
        self.judge = None
        self.loading: threading.Thread | None = None
        self.failed = failed

    def listen(self, want) -> None:
        self.want = tuple(s for s in NAMES if s in want)
        self.reset()
        if self.want and self.judge is None and not (self.loading and self.loading.is_alive()):
            self.loading = threading.Thread(target=self._load, daemon=True)     # speech goes on meanwhile
            self.loading.start()

    def _load(self) -> None:
        try:
            self.judge = Judge()
        except Exception as exc:                        # noqa: BLE001  (speech must go on whatever it is)
            self.failed(exc)

    def reset(self) -> None:
        self.onsets = Onsets()
        self.heard = np.zeros(0, np.float32)
        self.start = 0                              # stream sample of heard[0]
        self.due: list[tuple[int, int]] = []        # (onset, window) not yet judged

    def feed(self, block: np.ndarray) -> list[str]:
        if not self.want or self.judge is None:
            return []
        self.heard = np.concatenate([self.heard, block.astype(np.float32)])
        for at in self.onsets.feed(block):
            self.due += [(at, w) for w in sorted({RULE[s][0] for s in self.want})]
        end = self.start + len(self.heard)
        out = []
        for at, w in list(self.due):
            a = at - BEFORE
            if a + WINDOWS[w] > end:
                continue
            self.due.remove((at, w))
            if a < self.start:
                continue
            p = self.judge(self.heard[a - self.start:a - self.start + WINDOWS[w]])
            best = int(p.argmax())
            if best < len(NAMES) and (s := NAMES[best]) in self.want and RULE[s][0] == w and p[best] >= RULE[s][1]:
                out.append(s)
        keep = SR
        if len(self.heard) > 2 * keep:
            self.start += len(self.heard) - keep
            self.heard = self.heard[-keep:]
        return out
