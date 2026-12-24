#!/usr/bin/env python3
"""dive-voice: microphone -> VAD -> speech to text -> clauses, over docs/PROTOCOL.md.

  stt/.venv/bin/python voice/dive_voice.py                 live mic
  ... voice/dive_voice.py --wav file.wav                   replay a file at real time
  ... voice/dive_voice.py --wav file.wav --wav-fast        same pipeline as fast as it decodes
With DIVE_SOCK set it connects to the core (DIVE_TOKEN in the hello line), else it prints the JSON lines.
"""
from __future__ import annotations

import argparse
import ctypes
import os
import queue
import shutil
import signal
import subprocess
import sys
import threading
import time
import wave

import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import dive_gate                                     # noqa: E402
from dive_keep import Keep, wanted                   # noqa: E402
from dive_link import SocketLink, StdoutLink          # noqa: E402
from dive_names import Names, installed               # noqa: E402
from dive_session import SR, Config, Session          # noqa: E402
from dive_sounds import Sounds                        # noqa: E402
from dive_stt import DEFAULT_THREADS, SileroVad, load  # noqa: E402
from echo import Echo                                 # noqa: E402

BLOCK = 320                                            # 20 ms
AROUND = np.zeros(SR // 2, np.float32)


def read_wav(path: str) -> np.ndarray:
    with wave.open(path, "rb") as w:
        if w.getsampwidth() != 2:
            raise SystemExit(f"{path}: need 16-bit PCM")
        a = np.frombuffer(w.readframes(w.getnframes()), "<i2").astype(np.float32) / 32768.0
        if w.getnchannels() > 1:
            a = a.reshape(-1, w.getnchannels()).mean(axis=1)
        rate = w.getframerate()
    if rate != SR:
        a = np.interp(np.arange(0, len(a), rate / SR), np.arange(len(a)), a).astype(np.float32)
    return a


def _die_with_parent():
    if sys.platform == "linux":
        ctypes.CDLL(None).prctl(1, signal.SIGKILL)     # PR_SET_PDEATHSIG


def capture_command(source: str | None = None) -> list[str]:
    if shutil.which("parec"):                          # 20 ms chunks here; pw-record delivered 128 ms ones
        return ["parec", "--raw", f"--rate={SR}", "--channels=1", "--format=s16le", "--latency-msec=20",
                "--client-name=computer-dive", "--stream-name=voice", *([f"--device={source}"] if source else [])]
    if source:
        raise OSError("parec is needed to hear what the computer plays")
    return ["pw-record", "--raw", f"--rate={SR}", "--channels=1", "--format=s16", "--latency=20ms", "-"]


def _record(source: str | None = None) -> subprocess.Popen:
    return subprocess.Popen(capture_command(source), stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, preexec_fn=_die_with_parent)


class Speakers:
    """What the computer is playing, sample for sample next to the microphone. Recorded only while something plays:
    a running recording would keep the sound card awake."""
    LINGER = 60.0                                      # a paused video usually goes on, and then the room is known
    WAIT = 0.15
    MOST = SR * 2 * 5                                  # bytes kept for a microphone that has stopped being read

    def __init__(self):
        self.want = False
        self.until = 0.0
        self.fresh = False                             # the next sample starts a new recording
        self._proc: subprocess.Popen | None = None
        self._lock = threading.Lock()
        self._buf = bytearray()
        self._owed = 0                                 # bytes already stood in for by silence, or to be left out
        self._lead = 0                                 # so many more bytes the microphone was found to be ahead
        self._came = True                              # what was waited for has come
        self._live = False
        self._retry = 0.0

    def play(self, on: bool):
        self.want, self.until = on, time.monotonic() + self.LINGER

    def stop(self):
        with self._lock:                               # or the follower could mark the stopped recording as live again
            proc, self._proc, self._live = self._proc, None, False
        if proc:
            proc.terminate()

    def _follow(self, proc: subprocess.Popen):
        while raw := proc.stdout.read1(4096):
            with self._lock:
                if self._proc is not proc:
                    break
                if not self._live:
                    self._buf[:] = bytes(max(0, -self._lead))
                    self._owed, self._live, self.fresh = max(0, self._lead), True, True
                skip = min(self._owed, len(raw))
                self._owed -= skip
                self._buf += raw[skip:]
                if len(self._buf) > self.MOST:         # it would never line up again: start over, and keep it bounded
                    print("dive-voice: the microphone is read over 5 s late; the echo filter starts anew", file=sys.stderr, flush=True)
                    self._buf.clear()
                    self._owed, self.fresh = 0, True
        proc.wait()
        if self._proc is proc:
            self._proc, self._live = None, False

    def shift(self, n: int):
        """From here on everything comes `n` samples earlier, or later if that is less than 0."""
        with self._lock:
            self._lead += n * 2
            if n < 0:
                self._buf[:0] = bytes(-n * 2)
            else:
                gone = min(n * 2, len(self._buf))
                del self._buf[:gone]
                self._owed += n * 2 - gone

    def take(self, n: int) -> np.ndarray | None:
        """The next `n` samples, or None when nothing is being recorded."""
        now = time.monotonic()
        if self.want or now < self.until:
            if self._proc is None and now >= self._retry:
                self._retry = now + 2
                try:
                    self._proc = _record("@DEFAULT_MONITOR@")
                    threading.Thread(target=self._follow, args=(self._proc,), daemon=True).start()
                except OSError as exc:
                    self._retry = float("inf")
                    print(f"dive-voice: {exc}; a playing video will drown you out", file=sys.stderr)
        elif self._proc:
            self.stop()
        # The microphone may be the quicker one of the two; it waits, but not for one that brings nothing.
        end = now + self.WAIT
        while self._live and len(self._buf) < n * 2 and self._came and time.monotonic() < end:
            time.sleep(0.004)
        with self._lock:
            if not self._live:
                return None
            self._came = len(self._buf) >= n * 2
            raw = bytes(self._buf[:n * 2])
            del self._buf[:n * 2]
            self._owed += n * 2 - len(raw)
        return np.frombuffer(raw.ljust(n * 2, b"\0"), "<i2").astype(np.float32) / 32768.0


class Mic:
    """Feeds ('audio', block, wall_time) into `events`, without what the computer itself is playing, and ('ears', ...)
    before it when what can be told of it has changed. Off means the recorder process is gone, not just ignored."""
    RETRY = 2.0

    def __init__(self, events: queue.Queue):
        self.events = events
        self.on = threading.Event()
        self.on.set()
        self.speakers = Speakers()
        self.echo = Echo()
        self._told = (True, False, None)
        self._proc: subprocess.Popen | None = None
        threading.Thread(target=self._run, daemon=True).start()

    def set(self, on: bool):
        if on:
            self.on.set()
        else:
            self.on.clear()
            self.stop()

    def stop(self):
        self.speakers.stop()
        proc = self._proc
        if proc and proc.poll() is None:
            proc.terminate()

    def _clean(self, block: np.ndarray) -> np.ndarray:
        played = self.speakers.take(len(block))
        if played is not None:
            if self.speakers.fresh:
                self.speakers.fresh = False
                self.echo.restart()
            block = self.echo.clean(block, played)
            if self.echo.shift:
                print(f"dive-voice: what is played and what is heard were {self.echo.shift / SR * 1000:.0f} ms from where they belong", file=sys.stderr, flush=True)
                self.speakers.shift(self.echo.shift)
                self.echo.restart()
        ears = (self.echo.near, self.echo.settled, self.echo.over) if played is not None else (True, False, None)
        if ears != self._told:
            self._told = ears
            self.events.put(("ears", ears, None))
        return block

    def _run(self):
        said: set = set()                              # errors told since the mic last worked: every retry fails alike
        while True:
            self.on.wait()
            try:
                self._proc = _record()
                got = 0
                while self.on.is_set():
                    raw = self._proc.stdout.read(BLOCK * 2)
                    if len(raw) < BLOCK * 2:
                        break
                    got += 1
                    if got == SR // BLOCK:             # a second of sound: working again
                        said.clear()
                    at = time.monotonic()
                    self.events.put(("audio", self._clean(np.frombuffer(raw, "<i2").astype(np.float32) / 32768.0), at))
                self.stop()
                self._proc.wait(timeout=2)
                if not self.on.is_set():
                    continue
                why = "microphone stream ended" if got else "cannot open the microphone"
            except Exception as exc:                   # noqa: BLE001  (the only ears there are: nothing may end this thread)
                why = f"microphone: {type(exc).__name__}: {exc}"
                self.speakers.stop()
                if self._proc:                         # no recorder stays behind
                    self._proc.kill()
                    self._proc.wait()
            if why not in said:
                said.add(why)
                self.events.put(("error", why, None))
            time.sleep(self.RETRY)


def replay(audio: np.ndarray, events: queue.Queue):
    """Put a file on the queue at real-time pace, as the microphone would."""
    def run():
        t0 = time.monotonic()
        for i in range(0, len(audio), BLOCK):
            due = t0 + (i + BLOCK) / SR
            time.sleep(max(0.0, due - time.monotonic()))
            events.put(("audio", audio[i:i + BLOCK], time.monotonic()))
        events.put(("eof", None, None))
    threading.Thread(target=run, daemon=True).start()


class Clock:
    """Wall time of stream sample 0, taken from the earliest-arriving blocks (arrival jitter only adds delay)."""

    def __init__(self):
        self.samples = 0
        self.t0: float | None = None

    def block(self, n: int, arrived: float):
        self.samples += n
        t0 = arrived - self.samples / SR
        if self.t0 is not None:
            self.t0 += 0.0005 * n / SR          # let the estimate follow a sound card that runs slow (< 500 ppm)
        # A second late is no jitter: the recorder was gone for a while, and the stream is that much behind the wall from here.
        if self.t0 is None or t0 < self.t0 or t0 > self.t0 + 1.0:
            self.t0 = t0

    def now(self) -> float:
        return time.monotonic() - self.t0 if self.t0 is not None else 0.0


class Engine:
    """A warm model + VAD that can run several streams one after another (bench.py reuses it)."""

    def __init__(self, threads: int = DEFAULT_THREADS):
        self.vad = SileroVad()
        self.stt = load(threads)
        self.names = Names(installed())
        self.gate = dive_gate.load()
        self.sounds = Sounds(lambda exc: self.events.put(("error", f"Can't listen for sounds: {exc}", None)))
        self.jobs: queue.Queue = queue.Queue()
        self.events: queue.Queue = queue.Queue()
        self.decode_ms: list[float] = []
        threading.Thread(target=self._decoder, daemon=True).start()

    def _decode(self, job):
        t = time.perf_counter()
        try:
            words = self.stt.transcribe(job.audio)
            if not words and len(job.audio) < 3 * SR:       # of a lone short word the model often makes nothing without quiet around it
                words = self.stt.transcribe(np.concatenate([AROUND, job.audio, AROUND]))
                for w in words:
                    w.start, w.end = w.start - len(AROUND) / SR, w.end - len(AROUND) / SR
            words = self.names.fix(words)
        except Exception as exc:                        # noqa: BLE001  (one bad decode must not stop the mic)
            self.events.put(("error", f"decode failed: {exc}", None))
            words = []
        self.decode_ms.append((time.perf_counter() - t) * 1000)
        del self.decode_ms[:-2000]
        return words

    def _decoder(self):
        while True:
            job = self.jobs.get()
            self.events.put(("result", job, self._decode(job)))

    def run_file(self, audio: np.ndarray, emit, *, realtime: bool = True, config: Config | None = None) -> None:
        self.vad.reset()
        audio = np.concatenate([audio, np.zeros(SR * 5 // 2, np.float32)])   # let the last utterance end
        if not realtime:
            pending: list = []
            session = Session(emit, self.vad, pending.append, lambda: session.pos / SR, config, gate=self.gate)
            session.cfg.min_new_s = max(session.cfg.min_new_s, 0.2)
            for i in range(0, len(audio), BLOCK):
                session.feed(audio[i:i + BLOCK])
                while pending:
                    job = pending.pop()
                    session.on_result(job, self._decode(job))
            session.finish()
            return
        clock = self.clock = Clock()
        session = Session(emit, self.vad, self.jobs.put, clock.now, config, gate=self.gate)
        replay(audio, self.events)
        done = False
        while not (done and not session.pending()):
            if done and not session._busy:
                session.feed(np.zeros(BLOCK, np.float32))   # the file is over; the mic would still be hearing quiet
                time.sleep(BLOCK / SR)
                continue
            kind, a, b = self.events.get()
            if kind == "audio":
                clock.block(len(a), b)
                session.feed(a)
                for sound in self.sounds.feed(a):
                    emit({"t": "sound", "sound": sound})
            elif kind == "result":
                session.on_result(a, b)
            elif kind == "eof":
                done = True
            elif kind == "error":
                emit({"t": "error", "detail": a})
            elif kind == "cmd":
                self.command(a, session, None, None)
        session.finish()

    def run_mic(self, link) -> None:
        clock = Clock()
        session = Session(link.send, self.vad, self.jobs.put, clock.now, gate=self.gate, keep=Keep() if wanted() else None)
        mic = Mic(self.events)
        try:
            while True:
                kind, a, b = self.events.get()
                if kind == "audio":
                    if not mic.on.is_set():
                        continue
                    clock.block(len(a), b)
                    session.feed(a)
                    for sound in self.sounds.feed(a):
                        # A clap in a video is not the user's.
                        if session.near and (session.settled or not session.ducked):
                            link.send({"t": "sound", "sound": sound})
                elif kind == "ears":
                    if a[1] != session.settled:        # the core trusts words heard over a video only then
                        link.send({"t": "clear", "on": a[1]})
                    session.near, session.settled, session.over = a
                elif kind == "result":
                    session.on_result(a, b)
                elif kind == "error":
                    link.send({"t": "error", "detail": a})
                elif kind == "cmd":
                    self.command(a, session, mic, link)
                    if a.get("t") == "mic":
                        clock.t0 = None
        finally:
            mic.on.clear()
            mic.stop()

    def command(self, msg: dict, session: Session, mic: Mic | None, link) -> None:
        t = msg.get("t")
        if t == "hotwords" and isinstance(msg.get("words"), list):
            self.stt.set_hotwords(msg["words"])
            self.names.set([str(w) for w in msg["words"]])
        elif t == "doing":
            session.doing = str(msg.get("text") or "")
        elif t == "cut":
            session.cut(msg.get("utt"))
        elif t == "sounds" and isinstance(msg.get("want"), list):
            self.sounds.listen(msg["want"])
        elif t == "duck":
            session.ducked = bool(msg.get("on"))
            if mic is not None:
                mic.speakers.play(session.ducked)
        elif t == "mic" and mic is not None:
            on = bool(msg.get("on"))
            mic.set(on)
            if not on:
                session.abort()
                self.vad.reset()
                self.sounds.reset()
                link.send({"t": "level", "v": 0.0})


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--wav", help="replay this file instead of the microphone")
    ap.add_argument("--wav-fast", action="store_true", help="with --wav: no real-time pacing")
    ap.add_argument("--threads", type=int, default=int(os.environ.get("DIVE_STT_THREADS", DEFAULT_THREADS)))
    args = ap.parse_args()

    # keep stdout for the protocol: anything the model libraries print goes to stderr
    out = os.fdopen(os.dup(1), "w", encoding="utf-8")
    os.dup2(2, 1)

    events_cmd: list = []
    engine = None

    def on_command(msg):
        if engine is None:
            events_cmd.append(msg)
        else:
            engine.events.put(("cmd", msg, None))

    path = os.environ.get("DIVE_SOCK")
    link = SocketLink(path, os.environ.get("DIVE_TOKEN", ""), on_command) if path else StdoutLink(out)
    t = time.monotonic()
    try:
        loaded = Engine(args.threads)
    except BaseException as exc:                       # fermion raises SystemExit for a missing model
        why = f"speech model failed to load: {type(exc).__name__}: {exc}"
        print(f"dive-voice: {why}", file=sys.stderr, flush=True)
        link.wait(5)                                   # it can fail before the core has been reached
        link.send({"t": "error", "detail": why})
        return 1
    engine = loaded
    for msg in events_cmd:
        engine.events.put(("cmd", msg, None))
    link.send({"t": "ready", "detail": f"{loaded.stt.name}, {args.threads} threads, {time.monotonic() - t:.1f}s"})
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(0))      # raised in the main loop, ahead of any queued audio
    try:
        if args.wav:
            engine.run_file(read_wav(args.wav), link.send, realtime=not args.wav_fast)
        else:
            engine.run_mic(link)
    except (KeyboardInterrupt, SystemExit):
        pass
    finally:
        link.close()
    return 0


if __name__ == "__main__":
    code = main()
    sys.stderr.flush()
    os._exit(code)        # daemon threads may be inside native decode code; skip interpreter teardown
