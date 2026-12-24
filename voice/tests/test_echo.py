"""The echo filter must take a video out and leave the user's voice whole."""
import numpy as np
from echo import SR, Echo


def _voice(seconds, seed):
    rng = np.random.default_rng(seed)
    n = int(seconds * SR)
    noise = np.convolve(rng.normal(size=n), np.ones(6) / 6, "same")
    beat = np.interp(np.arange(n) / SR, np.arange(0, seconds + .2, .2), rng.uniform(0, 1, len(np.arange(0, seconds + .2, .2))))
    return noise * beat * 0.2


def _room(x):
    h = np.random.default_rng(5).normal(size=800) * np.exp(-np.arange(800) / 200) * 0.1
    h[0] = 0.8
    return np.concatenate([np.zeros(560), np.convolve(x, h)])[:len(x)]


def _run(e, mic, played):
    out, near = [], []
    for i in range(0, len(mic) - 319, 320):
        out.append(e.clean(mic[i:i + 320], played[i:i + 320]))
        near.append(e.near)
    return np.concatenate(out), np.array(near)


def _db(x):
    return 10 * np.log10(np.mean(x ** 2) + 1e-12)


def test_video_goes_and_voice_stays():
    video, user = _voice(10, 1), _voice(10, 2) * 0.5
    user[:6 * SR] = 0
    echo = _room(video)
    out, near = _run(Echo(), echo + user, video)
    alone, both = slice(4 * SR, 6 * SR), slice(int(6.5 * SR), 10 * SR)
    assert _db(echo[alone]) - _db(out[alone]) > 15
    assert np.corrcoef(out[both], user[both])[0, 1] > 0.95
    assert near[4 * 50:6 * 50].mean() < 0.1 and near[int(6.5 * 50):].mean() > 0.95


def test_learns_quickly_and_starts_over_when_the_recording_does():
    video = _voice(6, 3)
    e = Echo()
    assert not e.settled
    _run(e, _room(video), video)
    assert e.settled
    e.restart()
    assert not e.settled
    shifted = np.roll(_room(video), 320)
    out, _ = _run(e, shifted, video)
    assert e.settled and _db(shifted[3 * SR:]) - _db(out[3 * SR:]) > 15


def test_the_first_second_of_a_video_is_not_made_louder():
    video = _voice(1, 6)
    e, echo = Echo(), _room(video)
    e.restart()                                  # as the voice process does when the recording of the speakers begins
    out, _ = _run(e, echo, video)
    assert _db(out[:SR // 2]) < _db(echo[:SR // 2]) and _db(echo[SR // 2:]) - _db(out[SR // 2:]) > 8


def test_silence_from_the_computer_changes_nothing():
    user = _voice(2, 4).astype(np.float32)
    out, near = _run(Echo(), user, np.zeros_like(user))
    assert np.array_equal(out, user) and near.all()
