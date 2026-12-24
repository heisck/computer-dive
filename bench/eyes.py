#!/usr/bin/env python3
"""What looking at the screen costs, one version next to another: CPU of the core, its capture process and GNOME's shell, and the memory of the first two. At rest, and while
somebody speaks, with a still screen and with a film over all of it. No model.
OTHER=/path/to/old/dive SCALE=1.25 SIZE=1920x1080 scripts/headless.sh python3 bench/eyes.py [seconds of each part, 6]"""
import sys, pathlib; sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent / "tests")); secs = float(sys.argv[1]) if len(sys.argv) > 1 else 6
import threading, lib
from lib import *
bins = {"old": pathlib.Path(os.environ["OTHER"]), "new": lib.BIN}; HZ = os.sysconf("SC_CLK_TCK"); run = os.environ["XDG_RUNTIME_DIR"]
def procs(): return [(int(p), open(f"/proc/{p}/cmdline").read()) for p in os.listdir("/proc") if p.isdigit() and os.path.exists(f"/proc/{p}/cmdline") and os.stat(f"/proc/{p}").st_uid == os.getuid()]
def mine(p):
    try: return f"XDG_RUNTIME_DIR={run}\0" in open(f"/proc/{p}/environ").read()
    except OSError: return False
def cpu(p): f = open(f"/proc/{p}/stat").read().rsplit(")", 1)[1].split(); return (int(f[11]) + int(f[12])) / HZ
def pss(p): return sum(int(l.split()[1]) for l in open(f"/proc/{p}/smaps_rollup") if l.startswith("Pss:")) / 1024
shell = next(p for p, a in procs() if a.startswith("gnome-shell\0--headless") and mine(p))
def part(which, screen, state):
    who = {"core": c.p.pid, "gnome-shell": shell, **{"capture": p for p, a in procs() if "dive_eyes.py" in a and mine(p)}}
    a, t = {k: cpu(p) for k, p in who.items()}, time.time(); time.sleep(secs); t = time.time() - t
    print(f"{which} {screen:5} {state:8} " + ", ".join(f"{k} {(cpu(p) - a[k]) / t * 100:.1f} %" for k, p in who.items()) + " | " + ", ".join(f"{k} {pss(p):.0f} MB" for k, p in who.items() if k != "gnome-shell") + f" | load {os.getloadavg()[0]:.0f}", flush=True)
for screen in ("still", "film"):
    for which in ("old", "new"):
        lib.BIN = bins[which]; c = Core("--no-model", "--no-ui", "--no-voice"); time.sleep(2)  # the film comes last, so that nothing lies over it
        film = subprocess.Popen(["/usr/bin/python3", str(REPO / "ui/tests/backdrop.py"), "--video"], stdout=subprocess.DEVNULL) if screen == "film" else None; time.sleep(2)
        part(which, screen, "at rest"); v = c.connect("voice"); on = [True]
        def talk():
            while on: v.write(json.dumps({"t": "partial", "utt": 1, "text": "and then we"}) + "\n" + json.dumps({"t": "vad", "speaking": True}) + "\n"); v.flush(); time.sleep(.5)
        threading.Thread(target=talk, daemon=True).start(); time.sleep(1.5); part(which, screen, "speaking"); on.clear(); time.sleep(.6); c.close(); film and film.terminate()
