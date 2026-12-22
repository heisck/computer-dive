"""How well `model.onnx` does on recordings it never learned from, through the same code the microphone uses.

  stt/.venv/bin/python voice/sounds/evaluate.py CLIPS [LONG.wav…]
CLIPS: FSD50K `eval` clips named `<label>-<id>.wav`. A clip counts as heard, or as a false alarm, if any moment of it does.
LONG: talking, typing, music, anything without our sounds; prints how many false alarms there are in it.
"""
import collections
import io
import sys
import time
from multiprocessing import Pool
from pathlib import Path

import numpy as np
import soundfile

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import dive_sounds  # noqa: E402
from dive_sounds import BEFORE, NAMES, RULE, SR, WINDOWS, Judge, Onsets  # noqa: E402

LABEL = {"Finger_snapping": 0, "Clapping": 1, "Knock": 2, "Doorbell": 3}
judge = None


def load(path):
    from math import gcd

    from scipy.signal import resample_poly
    a, rate = soundfile.read(io.BytesIO(Path(path).read_bytes()), dtype="float32", always_2d=True)
    a = a.mean(1)
    return (resample_poly(a, SR // gcd(SR, rate), rate // gcd(SR, rate)) if rate != SR else a).astype(np.float32)


def sudden(a):
    """(second, what each window makes of it) for every sudden sound."""
    global judge
    judge = judge or Judge(dive_sounds.MODEL)
    return [(at / SR, [judge(a[at - BEFORE:at - BEFORE + w]) for w in WINDOWS]) for at in Onsets().feed(a) if at >= BEFORE and at - BEFORE + WINDOWS[-1] <= len(a)]


def clip(path):
    try:
        a = load(path)[:SR * 8]
    except soundfile.LibsndfileError:
        return None
    a = np.concatenate([np.zeros(SR // 2), a / (np.abs(a).max() + 1e-6) * 0.25, np.zeros(SR)])
    a += np.random.default_rng(len(a)).standard_normal(len(a)) * 1e-3
    return LABEL.get(path.name.rsplit("-", 1)[0], 4), path.name, sudden(a.astype(np.float32)[:SR * 10])


def main():
    if len(sys.argv) > 1 and Path(sys.argv[1]).is_dir():
        with Pool(4) as pool:
            got = [g for g in pool.imap(clip, sorted(Path(sys.argv[1]).glob("*.wav")), 8) if g]
        for k, name in enumerate(NAMES):
            for w in range(len(WINDOWS)):
                line = []
                for at in (.5, .6, .7, .75, .8, .9, .95):
                    heard = [(kind, f) for kind, f, all_ in got if any(p[w].argmax() == k and p[w][k] >= at for _, p in all_)]
                    own, wrong = sum(kind == k for kind, _ in heard), [f.rsplit("-", 1)[0] for kind, f in heard if kind != k]
                    line.append(f"{at}{'*' if RULE[name] == (w, at) else ''} {own}/{sum(g[0] == k for g in got)} false {len(wrong)}/{sum(g[0] != k for g in got)}")
                    if RULE[name] == (w, at):
                        worst = collections.Counter(wrong).most_common(5)
                print(f"{name} {WINDOWS[w] / SR:.2f} s: " + " | ".join(line))
            print("   false alarms at *:", worst)
    for f in sys.argv[1:]:
        if Path(f).is_file():
            a = load(f)
            t = time.perf_counter()
            all_ = sudden(a)
            took = time.perf_counter() - t
            out = [(round(s, 1), n, round(float(p[RULE[n][0]][k]), 2)) for s, p in all_ for k, n in enumerate(NAMES) if p[RULE[n][0]].argmax() == k and p[RULE[n][0]][k] >= RULE[n][1]]
            print(f"{Path(f).name}: {len(a) / SR / 60:.1f} min, {len(all_)} sudden sounds, {took / max(1, len(all_)) / 2 * 1000:.1f} ms to judge one, {len(out)} false:", out[:60])


if __name__ == "__main__":
    main()
