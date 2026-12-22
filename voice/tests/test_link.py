import json
import socket
import threading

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
    conn.sendall(b'{"t":"duck","on":true}\nnot json\n')
    assert seen.wait(3) and got == [{"t": "duck", "on": True}]
    conn.shutdown(socket.SHUT_RDWR)                    # core restarts
    conn.close()
    conn, _ = server.accept()
    assert [m["t"] for m in lines(conn, 2)] == ["hello", "ready"]
    link.close()
    conn.close()
    server.close()
