#!/usr/bin/env python3
"""dive-speak: says answers aloud, over docs/PROTOCOL.md. The core starts it when there is something to say, and it ends by itself
after a few idle minutes, which gives all its memory back.

  DIVE_SOCK=… DIVE_TOKEN=… stt/.venv/bin/python voice/dive_speak.py
  … voice/dive_speak.py --wav out.wav "Some words."        into a file instead, with the times it took
  … voice/dive_speak.py --fetch                             gets the model, for install.sh
"""
from __future__ import annotations

import argparse
import ctypes
import fcntl
import json
import os
import queue
import shutil
import signal
import subprocess
import sys
import threading
import time
import wave
from pathlib import Path

import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import dive_clean                                      # noqa: E402
import speak_models                                    # noqa: E402
from dive_link import SocketLink                       # noqa: E402
from speak_text import Pieces                          # noqa: E402

IDLE = 300.0                                           # seconds without a word, and then it ends
SOFT, SOFT_FOR = 0.25, 2.0         # so loud while the user speaks, for so long after the last sign of it
BLOCK = 0.02
MINE = "mine"
READ = "The sky was clear this morning, so I walked along the river and thought about the days ahead."
LEAST, MOST = 3.0, 20.0                                # seconds of a recording that can be used
NOISY = "It is too noisy here. Try again where it is quiet."


def _die_with_parent():
    if sys.platform == "linux":
        ctypes.CDLL(None).prctl(1, signal.SIGKILL)     # PR_SET_PDEATHSIG


def data() -> Path:
    base = os.environ.get("XDG_DATA_HOME") or os.path.expanduser("~/.local/share")
    return Path(base, "computer-dive")


class Player:
    """Plays what it is given at the pace it is heard, so that stopping is stopping: nothing much is ever on its way."""
    NAME = "computer-dive-speech"                      # the core's own small sounds have another: these words are to be taken out of the microphone

    def __init__(self, rate: int, begun, silent):
        self.rate, self.begun, self.silent = rate, begun, silent
        self._parts: queue.Queue = queue.Queue()
        self._turn = 0
        self._loud, self._soft = 1.0, 0.0              # how loud it is now, and until when it is to be quieter
        self._proc: subprocess.Popen | None = None
        self._lock = threading.Lock()
        threading.Thread(target=self._run, daemon=True).start()

    def command(self) -> list[str]:
        if shutil.which("pacat"):
            return ["pacat", "--playback", "--raw", f"--rate={self.rate}", "--channels=1", "--format=s16le", "--latency-msec=40",
                    f"--client-name={self.NAME}", "--stream-name=voice"]
        return ["pw-cat", "--playback", "--raw", f"--rate={self.rate}", "--channels=1", "--format=s16", "--latency=40ms", "-"]

    def add(self, turn: int, audio: np.ndarray | None, words=(), start: bool = False):
        """`start` begins a piece, whose words come with their seconds from there; no audio ends the answer."""
        self._parts.put((turn, audio, words, start))

    def soften(self):
        self._soft = time.monotonic() + SOFT_FOR

    def _paced(self, raw: bytes) -> bytes:
        """As loud as it is to be now; it gets there within the block, without a click."""
        to = SOFT if time.monotonic() < self._soft else min(1.0, self._loud + 0.05)
        was, self._loud = self._loud, to
        if was == to == 1.0:
            return raw
        a = np.frombuffer(raw, "<i2")
        return (a * np.linspace(was, to, len(a))).astype("<i2").tobytes()

    def stop(self) -> int:
        """Silence, now. Gives the number under which something new may be said."""
        with self._lock:
            self._turn += 1
            proc, self._proc = self._proc, None
            turn = self._turn
        if proc:
            proc.kill()
            proc.wait()
        return turn

    def _write(self, turn: int, raw: bytes) -> bool:
        with self._lock:
            if turn != self._turn:
                return False
            if self._proc is None:
                self._proc = subprocess.Popen(self.command(), stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, preexec_fn=_die_with_parent, bufsize=0)
                fcntl.fcntl(self._proc.stdin, fcntl.F_SETPIPE_SZ, 4096)
            proc = self._proc
        try:
            proc.stdin.write(raw)
            return True
        except (BrokenPipeError, ValueError):
            with self._lock:
                gone = turn == self._turn
                if self._proc is proc:
                    self._proc = None
            if gone:
                raise OSError("the sound output closed") from None
            return False

    def _run(self):
        n = int(self.rate * BLOCK) * 2
        lost, at, words = -1, 0, []                    # how far into the piece, and what is still to be told of it
        due = 0.0                                      # when what was written has been heard
        while True:
            turn, audio, more, start = self._parts.get()
            if start:
                at, words = 0, []
            words += more
            if turn != self._turn or turn == lost:
                continue
            try:
                if audio is None:
                    time.sleep(max(0.0, due - time.monotonic()) + 0.12)
                    with self._lock:
                        over = turn == self._turn
                        proc, self._proc = (self._proc, None) if over else (None, self._proc)
                    if proc:
                        proc.stdin.close()             # it plays out what it still has
                        threading.Thread(target=proc.wait, daemon=True).start()
                    if over:
                        self.silent()
                    continue
                raw = (np.clip(audio, -1, 1) * 32767).astype("<i2").tobytes()
                for i in range(0, len(raw), n):
                    at += n // 2
                    while words and words[0][1] * self.rate <= at:
                        self.begun(words.pop(0)[0])
                    ahead = due - time.monotonic()
                    if ahead > 0.1:
                        time.sleep(ahead - 0.1)
                    if not self._write(turn, self._paced(raw[i:i + n])):
                        break
                    due = max(due, time.monotonic()) + len(raw[i:i + n]) / 2 / self.rate
            except OSError as exc:
                print(f"dive-speak: {exc}", file=sys.stderr, flush=True)
                lost = turn                            # the rest of that answer is not to be heard from its middle on
                self.silent()


class Recorder:
    """The microphone, for as long as the user reads. Only ever that: a file or what the computer plays is no voice of theirs."""

    def __init__(self, rate: int, level, over):
        self.rate, self.level, self.over = rate, level, over
        self.sound = bytearray()
        self._proc: subprocess.Popen | None = None

    @staticmethod
    def command(rate: int) -> list[str]:
        if shutil.which("parec"):
            return ["parec", "--raw", f"--rate={rate}", "--channels=1", "--format=s16le", "--latency-msec=30", "--client-name=computer-dive", "--stream-name=own voice"]
        return ["pw-record", "--raw", f"--rate={rate}", "--channels=1", "--format=s16", "-"]

    @staticmethod
    def live() -> bool:
        """Whether the source is a microphone, and not the sound output listened to."""
        if not shutil.which("pactl"):
            return True
        name = subprocess.run(["pactl", "get-default-source"], capture_output=True, text=True, timeout=5).stdout.strip()
        return not name.endswith(".monitor") and not name.startswith("@")      # "@DEFAULT_SOURCE@" is none at all

    def start(self):
        self.stop()
        if not self.live():
            raise OSError("no microphone is chosen in the sound settings")
        self.sound = bytearray()
        self._proc = subprocess.Popen(self.command(self.rate), stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, preexec_fn=_die_with_parent)
        threading.Thread(target=self._follow, args=(self._proc,), daemon=True).start()

    def _follow(self, proc):
        n = int(self.rate * 0.05) * 2
        while len(self.sound) < MOST * self.rate * 2 and (raw := proc.stdout.read(n)):
            if self._proc is not proc:
                return
            self.sound += raw
            a = np.frombuffer(raw[:len(raw) // 2 * 2], "<i2").astype(np.float32) / 32768
            self.level(round(min(1.0, float(np.sqrt(np.mean(a * a))) * 8), 3))
        if self._proc is proc:                         # it got too long, or the microphone went away
            self.stop()
            self.over()

    def stop(self):
        proc, self._proc = self._proc, None
        if proc:
            proc.kill()
            proc.wait()

    def audio(self) -> np.ndarray:
        return np.frombuffer(bytes(self.sound[:len(self.sound) // 2 * 2]), "<i2").astype(np.float32) / 32768


def usable(a: np.ndarray, rate: int, clean=None) -> tuple[np.ndarray, str]:
    """The words without the noise behind them and the silence around them, or what is wrong with them."""
    n = int(rate * 0.02)

    def levels(x):
        loud = np.sqrt(np.mean(x[:len(x) // n * n].reshape(-1, n) ** 2, axis=1)) if len(x) >= n else np.zeros(1)
        return loud, float(np.percentile(loud, 95))
    raw, (loud, top) = a, levels(a)
    if top < 0.004:
        return a, "Nothing was heard. Is the microphone on?"
    if clean:
        try:
            a = clean(raw, rate)
        except Exception as exc:                       # noqa: BLE001  (uncleaned is what it was before)
            print(f"dive-speak: cleaning: {type(exc).__name__}: {exc}", file=sys.stderr, flush=True)
        if dive_clean.removed_db(raw, a) < dive_clean.NOISY_DB:
            return raw, NOISY
        loud, top = levels(a)
    on = np.flatnonzero(loud > max(0.1 * top, 0.002))
    if not len(on):
        return raw, NOISY
    words = slice(max(0, on[0] - 8) * n, (on[-1] + 10) * n)
    a, raw = a[words], raw[words]
    if len(a) < LEAST * rate:
        return a, "That was too short. Read all of it."
    if float(np.mean(np.abs(raw) > 0.985)) > 0.002:
        return a, "That was too loud. Move back a little and read it again."
    if float(np.percentile(loud, 10)) > 0.25 * top:
        return a, NOISY
    return a * min(8.0, 0.7 / max(1e-3, float(np.max(np.abs(a))))), ""


class Speaker:
    """What the core asks for, one thing at a time."""

    def __init__(self, link, model=None, folder: Path | None = None):
        self.link = link
        self.folder = folder or data() / "voices"
        self.clean = speak_models.cleaner()
        self.model = model or speak_models.load()
        self.voice = ""
        self.pieces = Pieces()
        self.turn = 0
        self.sound: np.ndarray | None = None           # what they read, until the panel closes
        self.cloning = ""                              # what the panel shows, "" while it is closed
        self.last = time.monotonic()
        self.busy = False
        self._work: queue.Queue = queue.Queue()
        self.player = Player(self.model.rate, self._begun, self._silent)
        self.recorder = Recorder(dive_clean.SR if self.clean else self.model.rate, lambda v: self.link.send({"t": "clone_level", "v": v}), self._read)
        self._run: dive_clean.Run | None = None        # the recording being made, cleaned while it is made
        self._reading = threading.Lock()
        self._mine()
        threading.Thread(target=self._make, daemon=True).start()

    # -- speaking --------------------------------------------------------------------------------------------------------
    def _begun(self, text: str):
        self.last = time.monotonic()
        self.link.send({"t": "saying", "text": text})

    def _silent(self):
        self.busy, self.last = False, time.monotonic()
        self.link.send({"t": "quiet"})
        if self.cloning == "playing":
            self._show("recorded")

    def _make(self):
        while True:
            turn, text = self._work.get()
            if turn != self.turn:
                continue
            if text is None:
                self.player.add(turn, None)
                continue
            try:
                start = True
                for audio, words in self.model.stream(text, self.voice):
                    if turn != self.turn:
                        break                          # leaving the generator ends the work on it
                    self.player.add(turn, audio, words, start)
                    start = False
            except Exception as exc:                   # noqa: BLE001  (one sentence it can't say must not silence the rest)
                self.link.send({"t": "error", "detail": f"speaking failed: {type(exc).__name__}: {exc}"})

    def hush(self):
        was, self.busy = self.busy, False
        self.turn = self.player.stop()
        self.pieces = Pieces()
        self.last = time.monotonic()
        if was:
            self.link.send({"t": "quiet"})

    def speak(self, text: str, start: bool, end: bool):
        if self.cloning in ("recording", "playing"):   # it would be in their recording
            if end:
                self.link.send({"t": "quiet"})
            return
        if start:
            self.pieces = Pieces()                     # an answer that is still being said is not cut off by the next one
        self.busy, self.last = True, time.monotonic()
        for piece in self.pieces.feed(text, end):
            self._work.put((self.turn, piece))
        if end:
            self._work.put((self.turn, None))

    # -- the user's own voice --------------------------------------------------------------------------------------------
    def _mine(self):
        """Makes their voice known to the model, if there is one."""
        if (self.folder / "mine.wav").exists():
            if self.clean and not (self.folder / "mine.clean").exists():
                self._clean_old()
            try:
                self.model.know(MINE, self.folder, READ)
            except Exception as exc:                   # noqa: BLE001
                self.link.send({"t": "error", "detail": f"your own voice can't be used: {exc}"})

    def _clean_old(self):
        """A voice learnt before recordings were cleaned is learnt again from a cleaned one, once. The recording stays beside it."""
        (self.folder / "mine.clean").touch(0o600)      # first: whatever goes wrong, it is not tried at every start
        try:
            was = (self.folder / "mine.wav").read_bytes()
            with wave.open(str(self.folder / "mine.wav")) as w:
                rate, raw = w.getframerate(), np.frombuffer(w.readframes(w.getnframes()), "<i2").astype(np.float32) / 32768
            audio, wrong = usable(raw, rate, self.clean)
            if wrong or rate != self.model.rate:
                return
            self.keep(audio, was)
        except Exception as exc:                       # noqa: BLE001  (the voice they have is as good as before)
            print(f"dive-speak: cleaning your voice: {type(exc).__name__}: {exc}", file=sys.stderr, flush=True)

    def names(self) -> list[str]:
        return self.model.voices()

    def tell(self):
        self.link.send({"t": "ready", "voices": self.names(), "detail": self.model.about})

    def _show(self, state: str, why: str = ""):
        self.cloning = state
        self.last = time.monotonic()
        self.link.send({"t": "clone", "state": state, "text": READ, "have": MINE in self.names(), "why": why})

    def _clean_along(self, run: dive_clean.Run):
        """While they read, so that there is next to nothing left to do when they stop."""
        try:
            while run is self._run and self.recorder._proc:
                run.feed(self.recorder.audio())
                time.sleep(0.1)
        except Exception as exc:                       # noqa: BLE001  (then the whole of it is cleaned at the end)
            print(f"dive-speak: cleaning: {type(exc).__name__}: {exc}", file=sys.stderr, flush=True)
            if run is self._run:
                self._run = None

    def _read(self):
        """The reading is over."""
        with self._reading:                            # their stop and its getting too long may come at once
            if self.cloning != "recording":
                return
            self.recorder.stop()
            made, run, self._run = self.recorder.sound, self._run, None
            sound, rate = self.recorder.audio(), self.model.rate
            clean = self.clean if not run else lambda *_: dive_clean.resample(run.end(sound), self.recorder.rate, rate)
            audio, wrong = usable(dive_clean.resample(sound, self.recorder.rate, rate), rate, clean)
            if self.cloning != "recording" or self.recorder.sound is not made:
                return                                 # closed or deleted meanwhile
            self.sound = None if wrong else audio
            self._show("ready" if wrong else "recorded", wrong)

    def clone(self, do: str):
        if do == "open":
            self.sound = None
            self._show("ready")
        elif not self.cloning:
            return
        elif do == "record":
            self.hush()
            try:
                self.recorder.start()
                self._show("recording")
                if isinstance(self.clean, dive_clean.Cleaner):
                    self._run = dive_clean.Run(self.clean)
                    threading.Thread(target=self._clean_along, args=(self._run,), daemon=True).start()
            except (OSError, subprocess.SubprocessError) as exc:
                self._show("ready", str(exc).capitalize() + ".")
        elif do == "stop" and self.cloning == "recording":
            threading.Thread(target=self._read, daemon=True).start()     # so that "close" is heard meanwhile
        elif do == "play" and self.cloning == "recorded":
            self.hush()
            self.busy = True
            self._show("playing")
            self.player.add(self.turn, self.sound)
            self.player.add(self.turn, None)
        elif do == "stop" and self.cloning == "playing":
            self.hush()
            self._show("recorded")
        elif do == "use" and self.sound is not None and self.cloning in ("recorded", "playing"):
            self.hush()
            self._show("making")
            threading.Thread(target=self._use, args=(self.sound,), daemon=True).start()
        elif do == "delete":
            self.hush()
            self.recorder.stop()
            self.sound = None
            self.forget()
            self._show("ready")
        elif do == "close":
            self.recorder.stop()
            if self.cloning == "playing":
                self.hush()
            self.sound = None
            self.cloning = ""
            self.link.send({"t": "clone", "state": ""})

    def _use(self, audio: np.ndarray):
        try:
            self.keep(audio)
        except Exception as exc:                       # noqa: BLE001
            print(f"dive-speak: cloning: {type(exc).__name__}: {exc}", file=sys.stderr, flush=True)
            if self.cloning == "making":               # else the panel was closed meanwhile
                self.sound = None
                self._show("ready", str(exc) if isinstance(exc, ValueError) else "That didn't work. Read it once more, a little slower.")
            return
        self.voice = MINE
        self.tell()
        self.link.send({"t": "voice", "name": MINE})
        if self.cloning == "making":
            self._show("done")

    def keep(self, audio: np.ndarray, before: bytes | None = None):
        """Makes it their voice. If it can't be used, the one they had stays. `before` is the recording it was cleaned from."""
        new = self.folder / "new"
        shutil.rmtree(new, ignore_errors=True)
        new.mkdir(mode=0o700, parents=True)
        os.chmod(self.folder, 0o700)
        at = new / "mine.wav"
        with os.fdopen(os.open(at, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600), "wb") as f, wave.open(f, "wb") as w:
            w.setparams((1, 2, self.model.rate, 0, "NONE", ""))
            w.writeframes((np.clip(audio, -1, 1) * 32767).astype("<i2").tobytes())
        if before:
            with os.fdopen(os.open(new / "mine.before.wav", os.O_WRONLY | os.O_CREAT, 0o600), "wb") as f:
                f.write(before)
        self.model.unknow(MINE)
        try:
            self.model.know(MINE, new, READ)
        except Exception:
            shutil.rmtree(new)
            self._mine()
            raise
        for old in self.folder.glob("mine.*"):
            old.unlink()
        for made in new.glob("mine.*"):
            os.chmod(made, 0o600)
            made.rename(self.folder / made.name)
        new.rmdir()
        if self.clean:
            (self.folder / "mine.clean").touch(0o600)

    def forget(self):
        """The recording and the voice made from it, on disk and in the model."""
        had = MINE in self.names()
        self.model.unknow(MINE)
        for made in self.folder.glob("mine.*"):
            made.unlink()
        shutil.rmtree(self.folder / "new", ignore_errors=True)
        if had:
            self.voice = "" if self.voice == MINE else self.voice
            self.tell()

    # -- what comes from the core ----------------------------------------------------------------------------------------
    def command(self, m: dict):
        t = m.get("t")
        if t == "speak":
            self.speak(str(m.get("text") or ""), m.get("start") is True, m.get("end") is True)
        elif t == "hush":
            self.hush()
        elif t == "soften":
            self.player.soften()
        elif t == "voice":
            self.voice = str(m.get("name") or "")
        elif t == "clone":
            self.clone(str(m.get("do") or ""))

    def idle(self) -> bool:
        return not self.busy and not self.cloning and time.monotonic() - self.last > IDLE


def to_file(path: str, text: str, voice: str):
    t = time.monotonic()
    model = speak_models.load()
    if (data() / "voices/mine.wav").exists():
        model.know(MINE, data() / "voices", READ)
    print(f"{model.about}: loaded in {(time.monotonic() - t) * 1000:.0f} ms; voices: {', '.join(model.voices())}")
    t, first, all = time.monotonic(), None, []
    p = Pieces()
    for piece in p.feed(text, True):
        for a, _ in model.stream(piece, voice):
            first = first or time.monotonic() - t
            all.append(a)
    took, sound = time.monotonic() - t, np.concatenate(all)
    with wave.open(path, "wb") as w:
        w.setparams((1, 2, model.rate, 0, "NONE", ""))
        w.writeframes((np.clip(sound, -1, 1) * 32767).astype("<i2").tobytes())
    long = len(sound) / model.rate
    print(json.dumps({"first_ms": round(first * 1000), "took_s": round(took, 2), "long_s": round(long, 2), "rtf": round(took / long, 3)}))


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("text", nargs="*")
    ap.add_argument("--wav")
    ap.add_argument("--voice", default="")
    ap.add_argument("--fetch", action="store_true")
    args = ap.parse_args()
    if args.fetch:
        speak_models.fetch()
        return 0
    if args.wav:
        to_file(args.wav, " ".join(args.text), args.voice)
        return 0
    os.umask(0o077)
    inbox: queue.Queue = queue.Queue()
    link = SocketLink(os.environ["DIVE_SOCK"], os.environ.get("DIVE_TOKEN", ""), inbox.put, role="speak")
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(0))
    try:
        speaker = Speaker(link)
    except Exception as exc:                           # noqa: BLE001
        why = str(exc) if isinstance(exc, FileNotFoundError) else f"the voice can't be loaded: {type(exc).__name__}: {exc}"
        print(f"dive-speak: {why}", file=sys.stderr, flush=True)
        link.wait(5)
        link.send({"t": "error", "detail": why})
        return 1
    speaker.tell()
    try:
        while not speaker.idle():
            try:
                speaker.command(inbox.get(timeout=5))
            except queue.Empty:
                pass
    except (KeyboardInterrupt, SystemExit):
        pass
    finally:
        speaker.player.stop()
        speaker.recorder.stop()
        link.close()
    return 0


if __name__ == "__main__":
    code = main()
    sys.stdout.flush()
    sys.stderr.flush()
    os._exit(code)
