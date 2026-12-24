"""Capture without a microphone: the recorder is a stand-in."""
import queue
import threading
import time

import numpy as np
import pytest

import dive_voice
from dive_session import SR, Job
from dive_text import make_word
from dive_voice import Clock, Engine, Mic, Speakers


class Recorder:
    """A recorder process that gives `blocks` of quiet and then ends."""

    def __init__(self, blocks=0, size=dive_voice.BLOCK * 2):
        self.left, self.size, self.killed = blocks, size, False
        self.stdout = self

    def read(self, n):
        self.left -= 1
        return bytes(self.size) if self.left >= 0 else b""

    read1 = read

    def poll(self):
        return None

    def terminate(self):
        pass

    def kill(self):
        self.killed = True

    def wait(self, timeout=None):
        return 0


def until(condition, seconds=3.0):
    end = time.monotonic() + seconds
    while not condition() and time.monotonic() < end:
        time.sleep(0.005)
    assert condition()


@pytest.fixture
def mic(monkeypatch):
    made, mics = [], []

    def start(blocks=0, clean=None):
        monkeypatch.setattr(dive_voice, "_record", lambda source=None: made.append(Recorder(blocks)) or made[-1])
        monkeypatch.setattr(Mic, "RETRY", 0.005)
        if clean:
            monkeypatch.setattr(Mic, "_clean", clean)
        mics.append(Mic(queue.Queue()))
        return mics[-1], made

    yield start
    for m in mics:
        m.set(False)
    time.sleep(0.05)


def errors(events):
    return [e[1] for e in list(events.queue) if e[0] == "error"]


def test_a_microphone_that_is_gone_is_said_once(mic):
    m, made = mic()
    until(lambda: len(made) >= 8)
    assert errors(m.events) == ["cannot open the microphone"]


def test_nothing_ends_the_capture_thread_and_no_recorder_stays(mic):
    def broken(self, block):
        raise ValueError("odd block")

    m, made = mic(blocks=5, clean=broken)
    until(lambda: len(made) >= 3)
    assert errors(m.events) == ["microphone: ValueError: odd block"]
    assert made[0].killed and made[1].killed


def test_the_clock_catches_up_after_the_recorder_was_gone():
    clock = Clock()
    clock.block(16000, 101.0)
    clock.block(320, 101.05)                      # jitter only
    assert clock.t0 == pytest.approx(100.0, abs=0.001)
    clock.block(320, 111.04)                      # ten seconds with no audio
    assert clock.t0 == pytest.approx(110.0, abs=0.001)


def test_what_the_speakers_played_does_not_pile_up_while_the_mic_is_stuck():
    speakers = Speakers()
    proc = speakers._proc = Recorder(blocks=200, size=4096)
    speakers._follow(proc)
    assert len(speakers._buf) <= speakers.MOST and speakers.fresh


def test_stopping_the_monitor_waits_for_the_follower():
    speakers = Speakers()
    speakers._proc, speakers._live = Recorder(), True
    with speakers._lock:                          # the follower is in the middle of a chunk
        t = threading.Thread(target=speakers.stop)
        t.start()
        t.join(0.05)
        assert t.is_alive() and speakers._proc is not None
    t.join(1)
    assert speakers._proc is None and not speakers._live


def test_a_short_sound_without_a_word_is_read_once_more_with_quiet_around_it():
    asked = []

    class Stt:
        def transcribe(self, audio):
            asked.append(len(audio))
            return [make_word("Stop", 0.6, 0.9)] if len(audio) > SR else []

    en = Engine.__new__(Engine)
    en.stt, en.names, en.decode_ms = Stt(), type("N", (), {"fix": lambda self, w: w})(), []
    word, = en._decode(Job(1, np.zeros(SR // 2, np.float32), 0, SR // 2))
    assert asked == [SR // 2, SR * 3 // 2] and (round(word.start, 3), round(word.end, 3)) == (0.1, 0.4)
    asked.clear()
    en.stt.transcribe = lambda audio: asked.append(len(audio)) or []
    assert en._decode(Job(1, np.zeros(SR * 4, np.float32), 0, SR * 4)) == [] and asked == [SR * 4]
