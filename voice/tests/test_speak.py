"""The speaking process without a model, a loudspeaker or a microphone."""
import http.server
import os
import stat
import sys
import threading
import time

import numpy as np
import pytest

import dive_clean
import dive_speak
import speak_models
from dive_speak import MINE, Player, Recorder, Speaker, usable

RATE = 24000


def until(what, seconds=3.0):
    end = time.monotonic() + seconds
    while not what():
        assert time.monotonic() < end, "it never came to that"
        time.sleep(0.005)


class Link(list):
    def send(self, m):
        self.append(m)

    def of(self, t):
        return [m for m in list(self) if m["t"] == t]


class Model:
    """Half a second of sound for each piece; the piece itself tells what goes wrong."""
    rate, about = RATE, "a test"

    def __init__(self):
        self.own, self.spoke, self.why = [], [], None

    def voices(self):
        return [*self.own, "amelia"]

    def stream(self, text, voice):
        self.spoke.append((text, voice))
        if "broken" in text:
            raise RuntimeError("can't say that")
        words = text.split()
        for i in range(5):                               # its words come evenly over the half second, and are known a little late
            yield np.full(RATE // 10, 0.25, np.float32), [(w, k * 0.5 / len(words)) for k, w in enumerate(words) if k * 4 // len(words) == i - 1]

    def know(self, name, folder, text):
        if self.why:
            raise self.why
        (folder / f"{name}.mtv").write_bytes(b"made")
        self.own = [name]

    def unknow(self, name):
        self.own = []


@pytest.fixture
def heard(tmp_path, monkeypatch):
    """What reaches the loudspeaker, in a file."""
    at = tmp_path / "heard"
    at.touch()
    take = "import os,sys\nf=open(sys.argv[1],'ab',0)\nwhile b:=os.read(0,4096): f.write(b)"
    monkeypatch.setattr(Player, "command", lambda self: [sys.executable, "-c", take, str(at)])
    return lambda: at.stat().st_size / 2 / RATE


@pytest.fixture
def it(tmp_path, heard, monkeypatch):
    monkeypatch.setenv("DIVE_SPEAK_MODEL", str(tmp_path / "none"))     # no cleaner, unless a test gives one
    link = Link()
    s = Speaker(link, Model(), tmp_path / "voices")
    yield s, link
    s.player.stop()
    s.recorder.stop()


def said(link):
    return " ".join(m["text"] for m in link.of("saying"))


def test_an_answer_is_said_piece_by_piece_and_then_it_is_quiet(it, heard):
    s, link = it
    s.command({"t": "speak", "text": "The first one. And", "start": True})
    until(lambda: link.of("saying"))
    assert link.of("saying")[0] == {"t": "saying", "text": "The"}
    s.command({"t": "speak", "text": " the second.", "end": True})
    until(lambda: link.of("quiet"))
    assert [m["text"] for m in link.of("saying")] == "The first one. And the second.".split()
    until(lambda: heard() == pytest.approx(1.0, abs=0.01))
    assert not s.busy


def test_hush_is_silence_at_once_and_what_comes_after_is_heard(it, heard):
    s, link = it
    s.command({"t": "speak", "text": "One is long. Two is too. Three as well.", "start": True, "end": True})
    until(lambda: heard() > 0.1)
    s.command({"t": "hush"})
    had = heard()
    time.sleep(0.3)
    assert heard() <= had + 0.05 and had < 0.7           # never much further than what was heard
    assert len(link.of("quiet")) == 1
    s.command({"t": "speak", "text": "Something new.", "start": True, "end": True})
    until(lambda: len(link.of("quiet")) == 2)
    assert "Three" not in said(link) and said(link).endswith("Something new.")


def test_it_is_played_no_faster_than_it_is_heard(it, heard):
    s, _ = it
    t = time.monotonic()
    s.command({"t": "speak", "text": "One. Two. Three. Four.", "start": True, "end": True})
    until(lambda: heard() > 1.0)
    assert 0.8 < time.monotonic() - t < 1.6


def test_a_sentence_that_fails_is_told_and_the_next_is_said(it):
    s, link = it
    s.command({"t": "speak", "text": "This is broken. This is not.", "start": True, "end": True})
    until(lambda: link.of("quiet"))
    assert "can't say that" in link.of("error")[0]["detail"]
    assert said(link) == "This is not."


def test_a_sound_output_that_goes_away_loses_one_answer_only(it, heard, monkeypatch):
    s, link = it
    good = Player.command
    monkeypatch.setattr(Player, "command", lambda self: ["true"])
    s.command({"t": "speak", "text": "One. Two. Three.", "start": True, "end": True})
    until(lambda: link.of("quiet"))
    monkeypatch.setattr(Player, "command", good)
    s.command({"t": "hush"})
    s.command({"t": "speak", "text": "Here again.", "start": True, "end": True})
    until(lambda: heard() > 0.4)


def talk(seconds, level=0.3, gap=0.4):
    t = np.arange(int(seconds * RATE)) / RATE
    a = np.sin(2 * np.pi * 180 * t) * level * (np.sin(2 * np.pi * 1.5 * t) > -0.6)
    quiet = np.zeros(int(gap * RATE))
    return np.concatenate([quiet, a, quiet]).astype(np.float32)


def test_what_can_not_be_cloned_says_why():
    a, why = usable(talk(6), RATE)
    assert not why and 5.8 < len(a) / RATE < 6.6
    assert "Nothing was heard" in usable(np.zeros(5 * RATE, np.float32), RATE)[1]
    assert "Nothing was heard" in usable(np.zeros(0, np.float32), RATE)[1]
    assert "too short" in usable(talk(1.5), RATE)[1]
    assert "too loud" in usable(np.clip(talk(6, 3.0), -1, 1), RATE)[1]
    hiss = np.random.default_rng(1).normal(0, 0.1, 6 * RATE).astype(np.float32)
    assert "too noisy" in usable(talk(5.2)[:len(hiss)] + hiss[:len(talk(5.2))], RATE)[1]


def read_aloud(s, audio):
    s.command({"t": "clone", "do": "open"})
    s.recorder.start = lambda: None
    s.command({"t": "clone", "do": "record"})
    s.recorder.sound = bytearray((audio * 32767).astype("<i2").tobytes())
    s.command({"t": "clone", "do": "stop"})
    until(lambda: s.cloning != "recording")


def test_their_voice_is_theirs_alone_on_disk_and_is_gone_when_deleted(it):
    s, link = it
    read_aloud(s, talk(6))
    assert s.cloning == "recorded" and not s.folder.exists()     # nothing is kept before they say so
    s.command({"t": "clone", "do": "use"})
    until(lambda: s.cloning == "done")
    assert s.voice == MINE and {"t": "voice", "name": MINE} in link and link.of("ready")[-1]["voices"][0] == MINE
    kept = sorted(s.folder.iterdir())
    assert [k.name for k in kept] == ["mine.mtv", "mine.wav"]
    assert [stat.S_IMODE(k.stat().st_mode) for k in kept] == [0o600, 0o600] and stat.S_IMODE(s.folder.stat().st_mode) == 0o700
    assert MINE in Speaker(Link(), Model(), s.folder).names()    # and it is there after a restart
    s.command({"t": "clone", "do": "delete"})
    assert not list(s.folder.iterdir()) and s.voice == "" and MINE not in link.of("ready")[-1]["voices"]


def test_a_reading_that_can_not_be_used_leaves_nothing(it):
    s, link = it
    read_aloud(s, talk(1))
    assert link[-1]["state"] == "ready" and "too short" in link[-1]["why"]
    s.command({"t": "clone", "do": "use"})
    assert s.cloning == "ready"
    read_aloud(s, talk(6))
    s.model.why = ValueError("Other words were heard.")
    s.command({"t": "clone", "do": "use"})
    until(lambda: s.cloning == "ready")
    assert link[-1]["why"] == "Other words were heard." and not list(s.folder.iterdir())


def test_a_new_reading_that_can_not_be_used_leaves_the_voice_they_had(it):
    s, _ = it
    read_aloud(s, talk(6))
    s.command({"t": "clone", "do": "use"})
    until(lambda: s.cloning == "done")
    had, know = (s.folder / "mine.wav").read_bytes(), s.model.know

    def only_the_old(name, folder, text):
        if folder != s.folder:
            raise ValueError("Other words were heard.")
        know(name, folder, text)
    s.model.know = only_the_old
    read_aloud(s, talk(7))
    s.command({"t": "clone", "do": "use"})
    until(lambda: s.cloning == "ready")
    assert s.voice == MINE and MINE in s.names() and (s.folder / "mine.wav").read_bytes() == had
    assert sorted(k.name for k in s.folder.iterdir()) == ["mine.mtv", "mine.wav"]


def less_noise(audio, rate):
    """Takes out what is quiet, as a cleaner would."""
    return np.where(np.abs(audio) > 0.05, audio, 0).astype(np.float32)


def test_what_is_learnt_is_cleaned_and_noise_that_can_not_be_taken_out_says_so():
    hiss = np.random.default_rng(1).normal(0, 0.01, len(talk(6))).astype(np.float32)
    a, why = usable(talk(6) + hiss, RATE, less_noise)
    assert not why and np.mean(a == 0) > 0.1
    assert usable(talk(6), RATE, lambda a, r: a * 0.2)[1] == dive_speak.NOISY     # most of it was noise
    noise = np.random.default_rng(2).normal(0, 0.04, 4 * RATE).astype(np.float32)      # sounds like speech until it is taken out
    assert "too short" in usable(np.concatenate([talk(2), noise]), RATE, lambda a, r: np.where(np.arange(len(a)) < len(talk(2)), a, 0))[1]
    assert "Nothing was heard" in usable(np.zeros(5 * RATE, np.float32), RATE, less_noise)[1]


def test_a_cleaner_that_fails_changes_nothing_and_a_panel_closed_meanwhile_stays_closed(it):
    s, link = it
    assert not usable(talk(6), RATE, lambda a, r: 1 / 0)[1]
    go = threading.Event()
    s.clean = lambda a, r: (go.wait(3), a)[1]
    s.command({"t": "clone", "do": "open"})
    s.recorder.start = lambda: None
    s.command({"t": "clone", "do": "record"})
    s.recorder.sound = bytearray((talk(6) * 32767).astype("<i2").tobytes())
    s.command({"t": "clone", "do": "stop"})
    s.command({"t": "clone", "do": "close"})            # while it is still being cleaned
    go.set()
    with s._reading:                                     # and when that is over
        assert s.cloning == "" and s.sound is None and link.of("clone")[-1]["state"] == ""


class Net:
    """In place of the model: gives every step back as it was, two windows late."""
    class In:
        def __init__(self, name, shape):
            self.name, self.shape = name, shape

    def __init__(self):
        self.steps = 0

    def get_modelmeta(self):
        meta = {"state_size": "3848", "erb_norm_state_size": "1", "spec_norm_state_size": "1", "erb_norm_init": "0", "spec_norm_init": "0"}
        return type("", (), {"custom_metadata_map": meta})

    def get_inputs(self):
        return [self.In("spec", [1, 1, 481, 2]), self.In("state", [3848])]

    def run(self, _, feed):
        state = feed["state"]
        late = state[-4 * 962:].reshape(4, 481, 2)
        out = late[0].copy()
        state = state.copy()
        state[-4 * 962:] = np.concatenate([late[1:], feed["spec"][0]]).ravel()
        self.steps += 1
        return out[None, None], state


def test_cleaned_while_it_is_read_it_is_the_same_as_at_once_and_little_is_left_for_the_end():
    cleaner = dive_clean.Cleaner(None)
    cleaner.net = Net()
    x = np.random.default_rng(3).normal(0, 0.1, 3 * dive_clean.SR).astype(np.float32)
    whole = dive_clean.Run(cleaner).end(x)
    assert len(whole) == len(x) and np.abs(whole - x)[:-2000].max() < 1e-4
    run = dive_clean.Run(cleaner)
    for end in range(100, len(x), 2400):
        run.feed(x[:end])
    before = cleaner.net.steps
    assert np.array_equal(run.end(x), whole) and cleaner.net.steps - before < 15


def test_a_voice_learnt_before_is_cleaned_once_and_the_old_recording_stays(it, monkeypatch):
    s, _ = it
    read_aloud(s, talk(6) + np.float32(0.01))
    s.command({"t": "clone", "do": "use"})
    until(lambda: s.cloning == "done")
    old = (s.folder / "mine.wav").read_bytes()
    monkeypatch.setattr(speak_models, "cleaner", lambda: less_noise)
    again = Speaker(Link(), Model(), s.folder)
    assert MINE in again.names() and (s.folder / "mine.wav").read_bytes() != old
    assert (s.folder / "mine.before.wav").read_bytes() == old
    assert all(stat.S_IMODE(k.stat().st_mode) == 0o600 for k in s.folder.iterdir())
    new = (s.folder / "mine.wav").read_bytes()
    Speaker(Link(), Model(), s.folder)
    assert (s.folder / "mine.wav").read_bytes() == new
    again.command({"t": "clone", "do": "open"})
    again.command({"t": "clone", "do": "delete"})
    assert not list(s.folder.iterdir())
    again.player.stop()


def test_an_answer_is_not_said_into_their_recording(it, heard):
    s, link = it
    s.recorder.start = lambda: None
    s.command({"t": "clone", "do": "open"})
    s.command({"t": "clone", "do": "record"})
    s.command({"t": "speak", "text": "It is done.", "start": True, "end": True})
    time.sleep(0.2)
    assert not s.model.spoke and not s.busy and {"t": "quiet"} in link


def test_a_panel_closed_while_a_voice_is_learnt_stays_closed(it):
    s, link = it
    go, know = threading.Event(), s.model.know
    s.model.know = lambda *a: (go.wait(3), know(*a))
    read_aloud(s, talk(6))
    s.command({"t": "clone", "do": "use"})
    s.command({"t": "clone", "do": "close"})
    go.set()
    until(lambda: s.voice == MINE)
    time.sleep(0.1)
    assert s.cloning == "" and link.of("clone")[-1]["state"] == ""


def test_the_panel_must_be_open_to_record(it):
    s, link = it
    for do in ("record", "use", "play", "stop", "delete"):
        s.command({"t": "clone", "do": do})
    assert not link and s.recorder._proc is None


def test_what_the_computer_plays_is_no_microphone(monkeypatch, tmp_path):
    pactl = tmp_path / "pactl"
    pactl.write_text("#!/bin/sh\necho alsa_output.pci.analog-stereo.monitor\n")
    pactl.chmod(0o755)
    monkeypatch.setenv("PATH", f"{tmp_path}:{os.environ['PATH']}")
    with pytest.raises(OSError, match="no microphone"):
        Recorder(RATE, None, None).start()


def test_it_ends_when_there_is_nothing_to_say_for_long(it, monkeypatch):
    s, _ = it
    monkeypatch.setattr(dive_speak, "IDLE", 0.05)
    s.command({"t": "clone", "do": "open"})
    time.sleep(0.1)
    assert not s.idle()                                  # the panel is open
    s.command({"t": "clone", "do": "close"})
    s.last = time.monotonic() - 1
    assert s.idle()


class Files(http.server.BaseHTTPRequestHandler):
    whole = b"0123456789" * 1000
    asked = []

    def do_GET(self):
        self.asked.append((self.path, self.headers.get("Range")))
        at = int((self.headers.get("Range") or "bytes=0-")[6:-1])
        if self.path == "/shut/a.gguf":
            self.send_response(403)
            self.send_header("Content-Length", "0")
            self.end_headers()
            return
        self.send_response(206 if at else 200)
        self.send_header("Content-Length", str(len(self.whole) - at))
        self.end_headers()
        self.wfile.write(self.whole[at:])

    def log_message(self, *_):
        pass


def test_fetching_goes_on_where_it_broke_off_and_takes_nothing_damaged(tmp_path, monkeypatch):
    import hashlib
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Files)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    base = f"http://127.0.0.1:{server.server_port}/"
    monkeypatch.setattr(speak_models, "FILES", {"a.gguf": (10000, hashlib.sha256(Files.whole).hexdigest())})
    (tmp_path / "a.gguf.part").write_bytes(Files.whole[:4000])
    speak_models.fetch(tmp_path, base)
    assert Files.asked == [("/a.gguf", "bytes=4000-")] and (tmp_path / "a.gguf").read_bytes() == Files.whole
    speak_models.fetch(tmp_path, base)
    assert len(Files.asked) == 1                         # it is there
    (tmp_path / "a.gguf").unlink()
    monkeypatch.setattr(speak_models, "FILES", {"a.gguf": (10000, "0" * 64)})
    with pytest.raises(SystemExit, match="damaged"):
        speak_models.fetch(tmp_path, base)
    assert not list(tmp_path.iterdir())
    with pytest.raises(SystemExit, match="answered 403"):
        speak_models.fetch(tmp_path, base + "shut/")
    server.shutdown()
