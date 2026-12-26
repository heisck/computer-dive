"""A window that has only just been made is put where it was told to go, not where it would have opened. No model."""
from chain import *
bad = 0; c = Core("--no-model", "--no-ui", "--no-voice"); ODD = REPO / "tests/pages/odd.py"
for i in range(10):
    p = subprocess.Popen(["/usr/bin/python3", str(ODD), "Notes to self"], stdout=subprocess.DEVNULL); end = time.time() + 20
    while not any(w["title"] == "Notes to self" for w in windows()) and time.time() < end: time.sleep(.01)
    side = ("left", "right")[i % 2]; r = c.act({"do": "window", "op": side, "on": "Notes to self"})[0]; time.sleep(.8)
    w = next((w for w in windows() if w["title"] == "Notes to self"), {"x": -1, "y": -1, "w": 0, "h": 0}); ok = r["ok"] and w["x"] == (0 if side == "left" else 640) and w["w"] == 640
    bad += not ok; print("ok  " if ok else "FAIL", side, r["ms"], (w["x"], w["y"], w["w"], w["h"]), r["r"], flush=True); p.kill(); p.wait(); time.sleep(.3)
c.close(); print("FAILED" if bad else "ALL PASSED", bad); sys.exit(bool(bad))
