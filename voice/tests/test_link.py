import json
import os
import socket
import subprocess
import sys
import threading
from pathlib import Path

from dive_link import SocketLink


def serve(path):
    s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    s.bind(path)
    s.listen(1)
    s.settimeout(5)
    return s


def lines(conn, n):
    f = conn.makefile("r")
    return [json.loads(f.readline()) for _ in range(n)]


def test_hello_ready_commands_and_reconnect(tmp_path):
    path = str(tmp_path / "core.sock")
    server = serve(path)
    got, seen = [], threading.Event()
    link = SocketLink(path, "tok", lambda m: (got.append(m), seen.set()))
    link.send({"t": "ready", "detail": "x"})          # before or after the connect: must arrive once either way
    conn, _ = server.accept()
    hello, ready = lines(conn, 2)
    assert hello == {"t": "hello", "role": "voice", "token": "tok"} and ready["t"] == "ready"
    link.wait(3)
    link.send({"t": "clear", "on": False})
    link.send({"t": "clear", "on": True})             # the core forgets it with the connection
    assert [m["on"] for m in lines(conn, 2)] == [False, True]
    conn.sendall(b'{"t":"duck","on":true}\nnot json\n')
    assert seen.wait(3) and got == [{"t": "duck", "on": True}]
    conn.shutdown(socket.SHUT_RDWR)                    # core restarts
    conn.close()
    conn, _ = server.accept()
    hello, ready, clear = lines(conn, 3)
    assert [hello["t"], ready["t"], clear] == ["hello", "ready", {"t": "clear", "on": True}]
    link.close()
    conn.close()
    server.close()


def test_a_model_that_fails_at_once_is_still_told_to_the_core(tmp_path):
    path = str(tmp_path / "core.sock")
    server = serve(path)
    code = ("import sys, dive_voice\n"
            "def broken(threads): raise SystemExit('no model here')\n"
            "dive_voice.Engine = broken\n"
            "sys.argv = ['dive_voice']\n"
            "sys.exit(dive_voice.main())\n")
    env = {**os.environ, "DIVE_SOCK": path, "DIVE_TOKEN": "tok", "PYTHONPATH": str(Path(__file__).parent.parent)}
    child = subprocess.Popen([sys.executable, "-c", code], env=env, stderr=subprocess.PIPE, text=True)
    conn, _ = server.accept()
    hello, error = lines(conn, 2)
    assert error == {"t": "error", "detail": "speech model failed to load: SystemExit: no model here"}
    assert "no model here" in child.communicate(timeout=20)[1] and child.returncode == 1
    conn.close()
    server.close()
