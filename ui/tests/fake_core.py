#!/usr/bin/python3
"""A stand-in for `dive`: serves the core socket, records what the UI sends, and plays a demo of every message type.

  python3 ui/tests/fake_core.py                  # serve on $DIVE_SOCK (or a temp path), start the host, play the demo
  python3 ui/tests/fake_core.py --no-host        # only serve; start ui/host/dive_ui.py yourself
The regression test (host_test.py) imports FakeCore.
"""
import json
import os
import queue
import socket
import subprocess
import sys
import tempfile
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
HOST = os.path.join(HERE, "..", "host", "dive_ui.py")


class FakeCore:
    def __init__(self, path=None, token="test-token"):
        self.path = path or os.path.join(tempfile.mkdtemp(prefix="dive-fake-"), "core.sock")
        self.token, self.inbox, self.seen, self.client = token, queue.Queue(), [], None
        self.connected = threading.Event()
        if os.path.exists(self.path):
            os.unlink(self.path)
        self.server = socket.socket(socket.AF_UNIX)
        self.server.bind(self.path)
        os.chmod(self.path, 0o600)
        self.server.listen(1)
        threading.Thread(target=self._serve, daemon=True).start()

    def _serve(self):
        while True:
            try:
                client, _ = self.server.accept()
            except OSError:
                return
            reader = client.makefile("r", encoding="utf-8")
            hello = json.loads(reader.readline() or "{}")
            if hello != {"t": "hello", "role": "ui", "token": self.token}:
                client.close()
                continue
            self.client = client
            self.connected.set()
            try:
                for line in reader:
                    message = json.loads(line)
                    self.seen.append(message)
                    self.inbox.put(message)
            except OSError:
                pass
            self.connected.clear()

    def send(self, t, **fields):
        self.client.sendall((json.dumps({"t": t, **fields}) + "\n").encode())

    def expect(self, t, timeout=3.0):
        """The next message of type `t` from the UI (others are kept in .seen)."""
        end = time.monotonic() + timeout
        while True:
            try:
                message = self.inbox.get(timeout=max(0.01, end - time.monotonic()))
            except queue.Empty:
                raise AssertionError(f"the UI never sent {t!r}; it sent {[m['t'] for m in self.seen[-8:]]}") from None
            if message["t"] == t:
                return message

    def drain(self):
        while not self.inbox.empty():
            self.inbox.get()

    def env(self):
        return {**os.environ, "DIVE_SOCK": self.path, "DIVE_TOKEN": self.token}

    def start_host(self, *args, **popen):
        return subprocess.Popen(["/usr/bin/python3", HOST, *args], env=self.env(), **popen)

    def close(self):
        if self.client:
            try:
                self.client.shutdown(socket.SHUT_RDWR)  # close() alone leaves the reader's handle open
            except OSError:
                pass
            self.client.close()
        self.server.close()


WIDGET = """<div class="row between"><div><div class="big">4:12</div><div class="muted">most replayed moment</div></div>
<span class="tag good">found</span></div>
<svg class="chart" viewBox="0 0 320 90"><path class="grid" d="M0 80H320M0 45H320M0 10H320"/>
<path class="area" d="M0 80V66C30 60 50 74 80 62S130 70 160 58 200 72 215 30 232 8 240 14 262 66 280 62 310 70 320 68V80Z"/>
<path class="line" d="M0 66C30 60 50 74 80 62S130 70 160 58 200 72 215 30 232 8 240 14 262 66 280 62 310 70 320 68"/>
<circle class="dot" cx="232" cy="10" r="4"/></svg>
<div class="row"><button class="primary" onclick="dive.send({play: 252})">Play from 4:12</button><button class="quiet" onclick="dive.close()">Dismiss</button></div>"""


ANSWER = """Your battery is at **82%**, about 5 hours left. Two things use the most:

- Chrome, with `18` tabs open
- A video call that is still running

Want me to close the call?"""


def stream(core, text, pause=1.0):
    """Sends an answer the way the model writes it: in uneven pieces, then whole."""
    at, sizes = 0, (3, 11, 2, 19, 5, 7, 31, 4)
    while at < len(text):
        size = sizes[at % len(sizes)]
        core.send("say_delta", text=text[at:at + size], start=at == 0)
        at += size
        time.sleep(0.02 * pause)
    core.send("say", text=text, tone="done")


def demo(core, pause=1.0):
    """One pass over every core → ui message, roughly as a real request would produce them."""
    def step(t, wait=1.0, **fields):
        core.send(t, **fields)
        time.sleep(wait * pause)

    step("vad", 0.1, speaking=True)
    step("state", 0.2, mode="listening")
    for i in range(20):
        step("level", 0.05, v=0.25 + 0.6 * abs((i % 7) - 3) / 3)
    step("transcript", 0.3, text="open YouTube and find", final=False)
    step("predict", 0.4, box=[420, 300, 180, 42], label="YouTube")
    step("vad", 0.3, speaking=False)
    step("transcript", 0.3, text="open YouTube and find the newest MKBHD video", final=True)
    step("state", 0.3, mode="thinking")
    step("state", 0.3, mode="acting")
    step("cursor", 0.5, x=200, y=600, ms=0, act="move")
    step("cursor", 0.6, x=510, y=321, ms=160, act="click", label="YouTube")
    step("predict", 0.2, box=None, label="")
    for i in range(40):  # a drag, at 60 updates a second
        core.send("cursor", x=510 + i * 6, y=321 + i * 3, ms=16, act="drag")
        time.sleep(1 / 60)
    step("cursor", 0.4, x=300, y=420, ms=180, act="type", label="Marques Brownlee")
    step("cursor", 0.4, x=420, y=520, ms=180, act="scroll")
    step("draw", 2.6, id="demo", shapes=[
        {"k": "circle", "x": 180, "y": 220, "r": 64, "color": "blue"},
        {"k": "text", "x": 120, "y": 320, "text": "this one!", "color": "green", "size": 40},
        {"k": "arrow", "x1": 420, "y1": 180, "x2": 262, "y2": 214},
        {"k": "rect", "x": 420, "y": 120, "w": 210, "h": 100},
        {"k": "step", "x": 420, "y": 120, "n": 1},
        {"k": "highlight", "x": 100, "y": 470, "w": 330, "h": 34},
        {"k": "path", "d": "M110 560C170 510 230 610 290 560S410 510 450 560", "color": "red"},
        {"k": "text", "x": 110, "y": 610, "text": "This switch turns on dark mode everywhere.", "fill": True},
    ])
    step("widget", 1.2, id="heat", title="Heat map", html=WIDGET, x=560, y=400, w=360)
    step("erase", 0.3, id="demo")
    step("widget_close", 0.3, id="heat")
    stream(core, ANSWER, pause)
    time.sleep(1.5 * pause)
    step("say", 1.5, text="No replay data yet for this one.", tone="warn")
    step("say", 1.5, text="Send this message to Ama? Say yes or no.", tone="ask")
    step("cursor", 0.3, act="idle")
    step("state", 0.5, mode="idle")

def main():
    core = FakeCore(os.environ.get("DIVE_SOCK"), os.environ.get("DIVE_TOKEN", "test-token"))
    print("serving", core.path, flush=True)
    host = None if "--no-host" in sys.argv else core.start_host("--exit-with-core")
    try:
        if not core.connected.wait(30):
            sys.exit("no UI connected")
        time.sleep(1.0)
        demo(core)
    finally:
        core.close()
        if host:
            try:
                host.wait(3)
            except subprocess.TimeoutExpired:
                host.kill()


if __name__ == "__main__":
    main()
