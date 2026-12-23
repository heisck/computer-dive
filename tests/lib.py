"""Starts the core inside the current (private, headless) desktop and talks to it."""
import json, os, pathlib, shutil, socket, subprocess, sys, tempfile, time
REPO = pathlib.Path(__file__).resolve().parent.parent
BIN = pathlib.Path(os.environ.get("DIVE_BIN") or REPO / "core/target" / os.environ.get("DIVE_BUILD", "release") / "dive")
FIXTURE = (REPO / "tests/fixture.html").as_uri()

class Core:
    def __init__(self, *args, url="about:blank", env=None):
        assert os.environ.get("DIVE_HEADLESS"), "run this through scripts/headless.sh"
        chrome = sorted(pathlib.Path(os.environ.get("REAL_HOME", os.environ["HOME"]), ".cache/ms-playwright").glob("chromium-*/chrome-linux64/chrome"))[-1]
        self.dir = os.path.join(os.environ["XDG_RUNTIME_DIR"], "computer-dive")
        e = {**os.environ, "DIVE_BROWSER": str(chrome), "DIVE_START_URL": url, "DIVE_HOME": str(REPO), "DIVE_DRY": "1", "DIVE_WEB": "own", **(env or {})}
        if (e.get("DIVE_PROVIDER") == "gemini" or "gemini" in args) and e.get("REAL_DBUS"):
            # Only `agy` is given the real bus, for its keyring; the core and everything else stay on the private one.
            shim = pathlib.Path(self.dir).parent / "shim"; shim.mkdir(exist_ok=True)
            (shim / "agy").write_text(f'#!/bin/sh\nDBUS_SESSION_BUS_ADDRESS="$REAL_DBUS" exec "{shutil.which("agy")}" "$@"\n'); (shim / "agy").chmod(0o700)
            e["PATH"] = f"{shim}:{e['PATH']}"
        self.p = subprocess.Popen([BIN, "run", *args], env=e, stdout=subprocess.PIPE, text=True)
        line = self.p.stdout.readline()
        assert "ready" in line, line
        self.ready = line.strip()
        self.ui = self.connect("ui")
    def connect(self, role, limit=None):
        s = socket.socket(socket.AF_UNIX); s.settimeout(limit); s.connect(self.dir + "/core.sock"); f = s.makefile("rw")
        f.write(json.dumps({"t": "hello", "role": role, "token": open(self.dir + "/token").read()}) + "\n"); f.flush(); return f
    def ask(self, m, role="ctl", limit=None):
        f = self.connect(role, limit); f.write(json.dumps(m) + "\n"); f.flush(); out = []
        for l in f:
            v = json.loads(l)
            if v.get("t") == "end": break
            out.append(v)
        return out
    def act(self, *a): return self.ask({"t": "act", "actions": list(a)})
    def look(self): return self.ask({"t": "look"})[0]
    def say(self, text, limit=None): return self.ask({"t": "text", "text": text}, limit=limit)
    def ui_send(self, m): self.ui.write(json.dumps(m) + "\n"); self.ui.flush()
    def close(self): self.p.terminate(); self.p.wait(10)

def pct(v, p): v = sorted(v); return v[min(len(v) - 1, int(len(v) * p))]
