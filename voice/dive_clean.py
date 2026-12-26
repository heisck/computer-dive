"""Takes the room out of a recording before a voice is learnt from it: what is behind the speaker would be in the copy too.
Only for that; what is heard while Dive is used is left as it is.

The model is DPDFNet-2 for 48 kHz (Ceva, Apache 2.0, 10 MB), fetched with the speaking model. It goes through a recording 10 ms at a
time, so that is done while the user is still reading and only the last bit is left when they stop.
"""
from __future__ import annotations

import threading
from functools import cached_property
from pathlib import Path

import numpy as np

SR = 48000                                             # what the model was made for, and so what is recorded for it
# What stays beside what was taken out. Less than this is noise about as loud as the voice (5 dB under it gives 3), and what is
# left of them then no longer sounds like them.
NOISY_DB = 2.0


def resample(x: np.ndarray, a: int, b: int) -> np.ndarray:
    """Through the spectrum, which is exact for a piece that is there whole."""
    if a == b:
        return x
    padded = np.concatenate([x, np.zeros(a // 10)])    # or its end would come round to its start
    n = int(round(len(padded) * b / a))
    have = np.fft.rfft(padded)
    want = np.zeros(n // 2 + 1, complex)
    want[:min(len(have), len(want))] = have[:len(want)]
    return (np.fft.irfft(want, n) * (n / len(padded)))[:int(round(len(x) * b / a))].astype(np.float32)


class Cleaner:
    def __init__(self, model: Path):
        self.model = model

    @cached_property
    def net(self):
        import onnxruntime as ort
        how = ort.SessionOptions()
        how.intra_op_num_threads, how.log_severity_level = 1, 3     # the steps are too small to be worth sharing out
        how.add_session_config_entry("session.set_denormal_as_zero", "1")     # else what dies away in silence costs twice as much
        return ort.InferenceSession(str(self.model), how, providers=["CPUExecutionProvider"])

    def __call__(self, x: np.ndarray, rate: int) -> np.ndarray:
        """A whole recording, at once."""
        z = resample(Run(self).end(resample(x, rate, SR)), SR, rate)
        return np.pad(z, (0, max(0, len(x) - len(z))))[:len(x)]


class Run:
    """One recording at SR, cleaned as far as it is there."""

    def __init__(self, cleaner: Cleaner):
        self.cleaner = cleaner
        self._lock = threading.Lock()
        self._fed = 0                                  # samples of the recording taken in
        self._left = np.zeros(0, np.float32)           # and what of them is not a whole step yet
        self._parts: list[np.ndarray] = []
        self._done = False

    def _begin(self):
        net = self.cleaner.net
        meta = net.get_modelmeta().custom_metadata_map
        self._n = (net.get_inputs()[0].shape[-2] - 1) * 2
        self._window = np.sin(0.5 * np.pi * np.sin(np.pi * (np.arange(self._n) + 0.5) / self._n) ** 2)
        self._state = np.zeros(int(meta["state_size"]), np.float32)
        at = 0
        for name in ("erb_norm", "spec_norm"):
            start = [float(v) for v in meta[f"{name}_init"].split(",")]
            self._state[at:at + len(start)] = start
            at += int(meta[f"{name}_state_size"])

    def _steps(self, more: np.ndarray):
        net, n, window = self.cleaner.net, self._n, self._window
        spec, state = (i.name for i in net.get_inputs())
        sound = np.concatenate([self._left, more])
        at = 0
        while at + n <= len(sound):
            f = np.fft.rfft(sound[at:at + n] * window)
            e, self._state = net.run(None, {spec: np.stack([f.real, f.imag], -1).astype(np.float32)[None, None], state: self._state})
            self._parts.append(np.fft.irfft(e[0, 0, :, 0] + 1j * e[0, 0, :, 1], n) * window)
            at += n // 2
        self._left = sound[at:]

    def feed(self, x: np.ndarray):
        """`x` is the recording from its start, as far as it goes; what is new of it is worked on."""
        with self._lock:
            self._feed(x)

    def _feed(self, x: np.ndarray):
        if self._done:
            return
        if not self._fed:
            self._begin()
            if len(x) < self._n:
                return
            more = np.concatenate([x[self._n // 2:0:-1], x])          # mirrored in front, as for any spectrum
        else:
            more = x[self._fed:]
        self._fed = len(x)
        self._steps(more)

    def end(self, x: np.ndarray) -> np.ndarray:
        """The whole of it, cleaned and as long as it was."""
        with self._lock:
            self._feed(x)
            if not self._fed:
                return x                               # not even one step of sound
            n, hop, window = self._n, self._n // 2, self._window
            self._steps(np.zeros(3 * n + hop, np.float32))
            self._done = True
        out = np.zeros(hop * (len(self._parts) - 1) + n)
        weight = np.zeros_like(out)
        for i, part in enumerate(self._parts):
            out[i * hop:i * hop + n] += part
            weight[i * hop:i * hop + n] += window * window
        out /= np.maximum(weight, 1e-9)
        return out[hop + 2 * n:][:len(x)].astype(np.float32)      # what comes out is two windows late


def removed_db(raw: np.ndarray, clean: np.ndarray) -> float:
    """What stayed beside what was taken out."""
    return float(10 * np.log10((np.sum(clean * clean) + 1e-12) / (np.sum((raw - clean) ** 2) + 1e-12)))
