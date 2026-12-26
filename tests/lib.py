"""Starts the core inside the current (private, headless) desktop and talks to it."""
import json, os, pathlib, shutil, socket, subprocess, sys, tempfile, time
REPO = pathlib.Path(__file__).resolve().parent.parent
BIN = pathlib.Path(os.environ.get("DIVE_BIN") or REPO / "core/target" / os.environ.get("DIVE_BUILD", "release") / "dive")
FIXTURE = (REPO / "tests/fixture.html").as_uri()
def local(path):
    """Something git leaves out, such as the venv or the recordings: a worktree has none of its own, so the main checkout's serve."""
    if (REPO / path).exists(): return REPO / path
    return pathlib.Path(subprocess.check_output(["git", "-C", REPO, "rev-parse", "--path-format=absolute", "--git-common-dir"], text=True).strip()).parent / path

class Core:
    def __init__(self, *args, url="about:blank", env=None):
        assert os.environ.get("DIVE_HEADLESS"), "run this through scripts/headless.sh"
        chrome = sorted(pathlib.Path(os.environ.get("REAL_HOME", os.environ["HOME"]), ".cache/ms-playwright").glob("chromium-*/chrome-linux64/chrome"))[-1]
        self.dir = os.path.join(os.environ["XDG_RUNTIME_DIR"], "computer-dive")
        # Another version, for a comparison, goes with the scripts of its own tree.
        repo = next((d for d in BIN.parents if (d / "eyes/dive_eyes.py").exists()), REPO)
        e = {**os.environ, "DIVE_BROWSER": str(chrome), "DIVE_START_URL": url, "DIVE_HOME": str(repo), "DIVE_DRY": "1", "DIVE_WEB": "own", **(env or {})}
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

def office(kind, body):
    """A LibreOffice document as one plain file, which opens without a question first."""
    ns = " ".join(f'xmlns:{n}="urn:oasis:names:tc:opendocument:xmlns:{n}:1.0"' for n in ("office", "text", "table"))
    return f'<?xml version="1.0"?><office:document {ns} office:version="1.3" office:mimetype="application/vnd.oasis.opendocument.{kind}"><office:body>{body}</office:body></office:document>'
def report(lines): return office("text", "<office:text>" + "".join(f"<text:p>{t}</text:p>" for t in lines) + "</office:text>")
def sheet(rows):
    cell = lambda c: f'<table:table-cell office:value-type="float" office:value="{c}"><text:p>{c}</text:p></table:table-cell>' if isinstance(c, (int, float)) else f'<table:table-cell office:value-type="string"><text:p>{c}</text:p></table:table-cell>'
    return office("spreadsheet", '<office:spreadsheet><table:table table:name="Sales">' + "".join("<table:table-row>" + "".join(map(cell, r)) + "</table:table-row>" for r in rows) + "</table:table></office:spreadsheet>")

def pct(v, p): v = sorted(v); return v[min(len(v) - 1, int(len(v) * p))]
