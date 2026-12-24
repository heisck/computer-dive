"""Which recogniser is taken, and how its file gets here. No model is loaded."""
import hashlib
import http.server
import threading

import pytest

import dive_stt

DATA = bytes(range(256)) * 5000


@pytest.fixture
def server():
    asked = []

    class Handler(http.server.BaseHTTPRequestHandler):
        def do_GET(self):
            begin = int((self.headers.get("Range") or "bytes=0-")[6:-1])
            asked.append(begin)
            self.send_response(416 if begin >= len(DATA) else 206 if begin else 200)
            self.end_headers()
            self.wfile.write(DATA[begin:])

        def log_message(self, *_):
            pass

    s = http.server.HTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=s.serve_forever, daemon=True).start()
    yield f"http://127.0.0.1:{s.server_port}/m.gguf", asked
    s.shutdown()


@pytest.mark.parametrize("have", [0, 1000, len(DATA)])
def test_a_download_goes_on_where_it_stopped(server, tmp_path, have):
    url, asked = server
    path = tmp_path / "stt" / "m.gguf"
    path.parent.mkdir()
    path.with_suffix(".part").write_bytes(DATA[:have])
    sha = hashlib.sha256(DATA).hexdigest()
    assert dive_stt.fetch(url, path, sha).read_bytes() == DATA and asked == [have]
    dive_stt.fetch(url, path, sha)
    assert len(asked) == 1 and not path.with_suffix(".part").exists()


def test_a_damaged_download_is_not_kept(server, tmp_path):
    with pytest.raises(OSError, match="damaged"):
        dive_stt.fetch(server[0], tmp_path / "m.gguf", "0" * 64)
    assert list(tmp_path.iterdir()) == []


class Stub:
    def __init__(self, *a):
        self.quick = Stub.fast


@pytest.mark.parametrize("model, chip, fast, fermion, want", [
    ("", True, True, True, "Parakeet"), ("", True, False, True, "Phonon"), ("", True, False, False, "Parakeet"),
    ("", False, False, True, "Phonon"), ("", False, False, False, "Parakeet"), ("phonon-2.5-en", True, True, True, "Phonon"), ("/x/y.gguf", False, False, True, "Parakeet")])
def test_the_quicker_one_is_taken(monkeypatch, model, chip, fast, fermion, want):
    Stub.fast = fast
    monkeypatch.setattr(dive_stt, "MODEL", model)
    monkeypatch.setattr(dive_stt, "graphics", lambda: chip)
    monkeypatch.setattr(dive_stt, "phonon", lambda: fermion)
    monkeypatch.setattr(dive_stt, "fetch", lambda *a: None)
    for name in ("Parakeet", "Phonon"):
        monkeypatch.setattr(dive_stt, name, type(name, (Stub,), {}))
    assert type(dive_stt.load()).__name__ == want


def test_hotwords_are_few_and_the_control_words_are_among_them():
    words = dive_stt.hotwords(["wait", "  T3   Code ", "", "x" * 33, *(f"app {i}" for i in range(40))])
    assert words[:2] == ["wait", "T3 Code"] and len(words) <= 25
    assert {"Stop", "YouTube", "Gmail"} <= set(words) and "Wait" not in words
