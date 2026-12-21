"""Times Phonon-2.5 English on short and long clips, whole and in growing prefixes (how an incremental recogniser would call it)."""
import sys, time, os
import numpy as np, soundfile as sf
threads = int(os.environ.get("THREADS", "4"))
os.environ.setdefault("FERMION_CPU_THREADS", str(threads))
import fermion

def load16k(path):
    a, sr = sf.read(path, dtype="float32")
    if a.ndim > 1: a = a.mean(axis=1)
    if sr != 16000:
        n = int(len(a) * 16000 / sr); a = np.interp(np.linspace(0, len(a) - 1, n), np.arange(len(a)), a).astype(np.float32)
    return a

t = time.perf_counter(); speech = fermion.load_speech(sys.argv[1] if len(sys.argv) > 1 else "phonon-2.5-en", quiet=True); print(f"load {time.perf_counter()-t:.2f}s threads={threads}")
for name in ("short", "long"):
    a = load16k(f"clips/{name}.wav")
    for i in range(3):
        t = time.perf_counter(); text, *_ = speech.transcribe_array(a); dt = (time.perf_counter() - t) * 1000
        print(f"{name} {len(a)/16000:.1f}s audio -> {dt:.0f} ms: {text!r}" if i == 2 else f"  warmup {dt:.0f} ms")
a = load16k("clips/long.wav")
for sec in (1.0, 2.0, 3.0, 4.0, 5.0):
    seg = a[: int(sec * 16000)]
    t = time.perf_counter(); text, *_ = speech.transcribe_array(seg); dt = (time.perf_counter() - t) * 1000
    print(f"prefix {sec:.0f}s -> {dt:.0f} ms: {text!r}")
