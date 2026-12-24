"""Talking to the core: JSON lines over its Unix socket, or on stdout when DIVE_SOCK is unset."""
from __future__ import annotations

import json
import os
import socket
import threading
import time


class StdoutLink:
    def __init__(self, stream):
        self.stream = stream
        self._lock = threading.Lock()

    def send(self, msg: dict) -> None:
        with self._lock:
            try:
                self.stream.write(json.dumps(msg, ensure_ascii=False) + "\n")
                self.stream.flush()
            except (BrokenPipeError, ValueError):
                os._exit(0)

    def wait(self, seconds: float) -> None:
        pass

    def close(self) -> None:
        pass


class SocketLink:
    """Reconnects for as long as we run. Messages made while disconnected are dropped: a late clause must not act."""

    def __init__(self, path: str, token: str, on_command, role: str = "voice"):
        self.path, self.token, self.on_command, self.role = path, token, on_command, role
        self._sock: socket.socket | None = None
        self._lock = threading.Lock()
        self._lasting: dict = {}                 # what stays true (ready, clear), told again to every new connection
        self._up = threading.Event()
        self._closed = False
        threading.Thread(target=self._run, daemon=True).start()

    def send(self, msg: dict) -> None:
        with self._lock:
            if msg.get("t") in ("ready", "clear"):
                self._lasting[msg["t"]] = msg
            if self._sock is None:
                return
            try:
                self._write(self._sock, msg)
            except OSError:
                self._drop()

    @staticmethod
    def _write(sock, msg):
        sock.sendall((json.dumps(msg, ensure_ascii=False) + "\n").encode())

    def _drop(self):
        if self._sock is not None:
            try:
                self._sock.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass
            self._sock.close()
            self._sock = None

    def _run(self):
        delay = 0.1
        while not self._closed:
            sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
            try:
                sock.settimeout(2.0)           # a core that stops reading must not freeze the audio loop
                sock.connect(self.path)
                with self._lock:
                    self._write(sock, {"t": "hello", "role": self.role, "token": self.token})
                    for msg in self._lasting.values():
                        self._write(sock, msg)
                    self._sock = sock
                    self._up.set()
                delay = 0.1
                self._read(sock)
            except OSError:
                pass
            with self._lock:
                self._drop()
            sock.close()
            time.sleep(delay)
            delay = min(delay * 2, 2.0)

    def _read(self, sock):
        buf = b""
        while not self._closed:
            try:
                chunk = sock.recv(65536)
            except TimeoutError:
                continue
            if not chunk:
                return
            buf += chunk
            *lines, buf = buf.split(b"\n")
            for line in lines:
                try:
                    msg = json.loads(line)
                except ValueError:
                    continue
                if isinstance(msg, dict):
                    self.on_command(msg)

    def wait(self, seconds: float) -> None:
        """Until the first connection is there, for a message that must not be lost at startup."""
        self._up.wait(seconds)

    def close(self):
        self._closed = True
        with self._lock:
            self._drop()
