"""The echo filter must take a video out and leave the user's voice whole."""
import numpy as np
from dive_voice import Speakers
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
    assert near[4 * 50:6 * 50].mean() < 0.1 and near[int(6.5 * 50):].mean() > 0.95, "for as long as they speak"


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


def test_known_within_the_first_second_and_the_user_is_heard_over_it():
    video, user = _voice(4, 6), _voice(4, 7) * 0.4
    user[:int(1.2 * SR)] = 0
    echo, e = _room(video), Echo()
    out, near = _run(e, echo + user, video)
    first, both = slice(int(.6 * SR), int(1.2 * SR)), slice(int(1.3 * SR), 4 * SR)
    assert _db(echo[first]) - _db(out[first]) > 10
    assert _db(user[both]) - _db(out[both] - user[both]) > 5
    assert near[0] is None and near[int(1.4 * 50):].mean() > 0.95


def test_with_headphones_on_nothing_is_added_and_the_user_is_heard():
    video, user = _voice(6, 8), _voice(6, 9) * 0.2
    user[:3 * SR] = 0
    mic = user + np.random.default_rng(1).normal(size=len(user)) * 0.0008
    e = Echo()
    out, near = _run(e, mic, video)
    assert _db(mic) - _db(out - mic) > 20
    assert e.settled is True and near[int(3.2 * 50):].mean() > 0.95


def test_with_headphones_on_a_stop_is_heard_as_soon_as_a_sound_begins():
    video, user = _voice(9, 12), _voice(9, 13) * 0.2
    video[4 * SR:5 * SR] = user[:5 * SR] = 0            # quiet for a second; then both begin at once
    _, near = _run(Echo(), user + np.random.default_rng(2).normal(size=len(user)) * 0.0008, video)
    assert np.mean(near[int(5.15 * 50):int(6.2 * 50)] == True) > 0.8    # noqa: E712  (it can be None)


def test_when_the_headphones_come_off_the_video_is_soon_known_again():
    video = _voice(14, 14)
    mic = np.random.default_rng(3).normal(size=len(video)) * 0.0008
    video[4 * SR:5 * SR] = 0
    mic[5 * SR:] += _room(video)[5 * SR:]
    _, near = _run(Echo(), mic, video)
    assert np.mean(near[8 * 50:] == True) < 0.1    # noqa: E712  (it can be None)


def test_the_room_is_still_known_after_the_user_cut_in():
    """They speak on after the computer fell silent; when it speaks again, that is not them."""
    video, user = _voice(12, 10), _voice(12, 11) * 0.8
    video[4 * SR:9 * SR] = 0
    user[:3 * SR] = user[8 * SR:] = 0
    e = Echo()
    _, near = _run(e, _room(video) + user, video)
    assert np.mean(near[int(3.3 * 50):4 * 50] == True) > 0.95 and np.mean(near[int(9.1 * 50):] == True) < 0.1    # noqa: E712  (it can be None)


def test_when_the_sound_comes_another_way_after_a_pause_that_is_not_the_user():
    video, user = _voice(12, 12), _voice(12, 13) * 0.4
    video[3 * SR:7 * SR] = 0
    user[:10 * SR] = 0
    echo = _room(video)
    echo[5 * SR:] = np.roll(echo[5 * SR:], 130)
    e, over = Echo(), []
    mic = echo + user
    for i in range(0, len(mic) - 319, 320):
        e.clean(mic[i:i + 320], video[i:i + 320])
        over.append(e.over)
    again = [o for o in over[7 * 50:10 * 50] if o is not None]
    assert len(again) > 80 and np.mean(np.array(again) > 0) < 0.15, over[7 * 50:9 * 50]
    assert np.mean([o or 0 for o in over[int(10.2 * 50):]]) > 2.5


def test_tells_when_the_two_recordings_are_apart():
    """The microphone is ahead: no filter can know what is yet to be played."""
    video = _voice(9, 14)
    echo = np.concatenate([_room(video)[900:], np.zeros(900)])
    e, played, shifts, left = Echo(), np.concatenate([video, np.zeros(4000)]), [], []
    for i in range(0, len(echo) - 4000, 320):
        at = i + sum(shifts)
        left.append(e.clean(echo[i:i + 320], played[at:at + 320]))
        if e.shift:
            shifts.append(e.shift)
            e.restart()
    assert len(shifts) == 1 and 400 < shifts[0] < 1000, shifts
    after = slice(6 * SR, 8 * SR)
    assert _db(echo[after]) - _db(np.concatenate(left)[after]) > 15
    user = _voice(6, 15)
    _run(e := Echo(), _room(video[:6 * SR]) + user, video[:6 * SR])
    assert e.shift == 0, "somebody speaking over it is no reason"


def test_what_is_played_can_be_moved(monkeypatch):
    s = Speakers()
    s._proc, s._live, s.want = object(), True, True
    put = lambda *v: s._buf.extend(np.array(v, "<i2").tobytes())     # noqa: E731
    got = lambda n: [round(v * 32768) for v in s.take(n)]            # noqa: E731
    put(1, 2, 3, 4, 5, 6)
    assert got(2) == [1, 2]
    s.shift(1)
    assert got(2) == [4, 5]
    s.shift(-2)
    assert got(3) == [0, 0, 6]
    s.shift(2)
    assert s._owed == 4, "what isn't there yet is left out when it comes"
