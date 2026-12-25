"""Takes the room out of a recording before a voice is learnt from it: what is behind the speaker would be in the copy too.
Only for that; what is heard while Dive is used is left as it is.

The model is DPDFNet-2 for 48 kHz (Ceva, Apache 2.0, 10 MB), fetched with the speaking model.
"""
from __future__ import annotations

from pathlib import Path

import numpy as np

SR = 48000                                             # what the model was made for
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


def denoise(x: np.ndarray, rate: int, model: Path) -> np.ndarray:
    import onnxruntime as ort
    how = ort.SessionOptions()
    how.intra_op_num_threads, how.log_severity_level = 1, 3
    net = ort.InferenceSession(str(model), how, providers=["CPUExecutionProvider"])
    meta = net.get_modelmeta().custom_metadata_map
    n = (net.get_inputs()[0].shape[-2] - 1) * 2
    hop = n // 2
    window = np.sin(0.5 * np.pi * np.sin(np.pi * (np.arange(n) + 0.5) / n) ** 2)
    y = resample(x, rate, SR)
    padded = np.pad(np.pad(y, (0, 3 * n)), n // 2, mode="reflect")
    state = np.zeros(int(meta["state_size"]), np.float32)
    at = 0
    for name in ("erb_norm", "spec_norm"):
        start = [float(v) for v in meta[f"{name}_init"].split(",")]
        state[at:at + len(start)] = start
        at += int(meta[f"{name}_state_size"])
    spec, state_in = (i.name for i in net.get_inputs())
    out = np.zeros(len(padded) + n)
    weight = np.zeros_like(out)
    for i in range(0, len(padded) - n + 1, hop):
        f = np.fft.rfft(padded[i:i + n] * window)
        e, state = net.run(None, {spec: np.stack([f.real, f.imag], -1).astype(np.float32)[None, None], state_in: state})
        out[i:i + n] += np.fft.irfft(e[0, 0, :, 0] + 1j * e[0, 0, :, 1], n) * window
        weight[i:i + n] += window * window
    out /= np.maximum(weight, 1e-9)
    z = out[n // 2 + 2 * n:][:len(y)]                  # what comes out is two windows late
    z = resample(z.astype(np.float32), SR, rate)
    return np.pad(z, (0, max(0, len(x) - len(z))))[:len(x)]


def removed_db(raw: np.ndarray, clean: np.ndarray) -> float:
    """What stayed beside what was taken out."""
    return float(10 * np.log10((np.sum(clean * clean) + 1e-12) / (np.sum((raw - clean) ** 2) + 1e-12)))
