"""When a sudden sound is judged, and what is passed on. The models themselves are measured by `sounds/train.py`."""
import numpy as np
import pytest
from dive_sounds import BEFORE, MODEL, NAMES, RULE, SR, WINDOWS, Sounds


def _quiet(seconds):
    return np.random.default_rng(1).standard_normal(int(seconds * SR)).astype(np.float32) * 1e-3


def _with_hits(seconds, *at):
    a = _quiet(seconds)
    for t in at:
        i = int(t * SR)
        a[i:i + 400] += np.random.default_rng(2).standard_normal(400) * np.exp(-np.arange(400) / 80) * 0.5
    return a


def _run(sounds, a):
    return [(s, round(i / SR, 2)) for i in range(0, len(a), 320) for s in sounds.feed(a[i:i + 320])]


def _fake(kind):
    """Stands in for the models: every sudden sound is `kind`, for certain."""
    seen = []
    p = np.zeros(len(NAMES) + 1)
    p[kind] = 1
    return seen, lambda x: seen.append(len(x)) or p


def test_each_hit_is_heard_once_and_soon():
    s = Sounds()
    seen, s.judge = _fake(0)
    s.listen(["finger snap"])
    heard = _run(s, _with_hits(4, 1, 2, 2.6))
    assert [h[0] for h in heard] == ["finger snap"] * 3
    w = WINDOWS[RULE["finger snap"][0]]
    assert all(0 < h[1] - t <= (w - BEFORE) / SR + 0.03 for h, t in zip(heard, (1, 2, 2.6)))
    assert set(seen) == {w}


def test_quiet_and_other_sounds_and_unasked_ones_give_nothing():
    s = Sounds()
    seen, s.judge = _fake(0)
    s.listen(["finger snap"])
    assert _run(s, _quiet(3)) == [] and seen == []
    s.listen(["knock"])
    assert _run(s, _with_hits(3, 1)) == []
    _, s.judge = _fake(len(NAMES))
    assert _run(s, _with_hits(3, 1)) == []


def test_nothing_is_worked_out_until_asked():
    s = Sounds()
    seen, s.judge = _fake(0)
    assert _run(s, _with_hits(3, 1)) == [] and seen == []
    s.listen(["finger snap"])
    s.listen([])
    assert _run(s, _with_hits(3, 1)) == [] and seen == []


@pytest.mark.skipif(not MODEL.exists(), reason="no sound model")
def test_a_snap_and_a_clap_and_speech():
    import wave
    from pathlib import Path
    s = Sounds()
    s.listen(NAMES)
    s.loading.join()
    for f in sorted(Path(__file__).parent.glob("clips/*.wav")):
        ours = {"snap": ["finger snap"], "clap": ["clap"]}.get(f.stem, [])
        with wave.open(str(f)) as w:
            a = np.frombuffer(w.readframes(w.getnframes()), "<i2").astype(np.float32) / 32768
        for around in (_quiet(1), np.zeros(SR, np.float32)):
            s.reset()
            assert [x[0] for x in _run(s, np.concatenate([around, a, around]))] == ours, f.name
