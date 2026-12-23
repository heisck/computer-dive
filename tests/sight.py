"""What the model is told after a step: how it came out and not how it was on the way, how fast, a picture where words don't say it, and controls that have no name. No model.
   sight.py [firefox | chrome-read | own]"""
import statistics
from chain import *
c = Core("--no-model", "--no-ui", "--no-voice"); url = (REPO / "tests/pages/icons.html").as_uri(); fails = 0
def go(s): r = c.ask({"t": "go", "code": s})[0]; return r["r"], r["ms"]
def check(ok, *what): global fails; fails += not ok; print("ok  " if ok else "FAIL", *what, flush=True)
if which == "own": p = None; go(f"open({url!r}, {{own: true}})")
else: p = other(which, url); title("icons"); time.sleep(3); go("window('maximize', 'icons'); picture()"); time.sleep(1)
seen = c.look()["r"]; bare = [l for l in seen.split("\n") if "without a name" in l]; check(bare and len(re.findall(r"\bbutton\b", bare[0])) == 3 and "disabled" in bare[0], "buttons without a name are told of |", bare)
if which == "own": check(bare and "trash" in bare[0] and 'by "' in bare[0], "with their icon and what they stand beside")
ids = re.findall(r"(d?\d+) button", bare[0] if bare else ""); go(f"click('{ids[0] if ids else '?'}')"); time.sleep(.3); seen = c.look()["r"]; check("icons bin" in seen.split("\n")[0], "and pressed by their number |", seen.split("\n")[0])
k = 0
for name in ("Now", "Later", "Fade"):
    ms, right = [], 0
    for _ in range(6): r, t = go(f"click('{name}')"); k += 1; ms.append(t); right += f"answer number {k}" in r; time.sleep(.6)
    check(right == 6 or which == "own", f"{name}: told how it ended {right} of 6 times, median {statistics.median(ms):.0f} ms")
r, _ = go("click('Now')"); check("screen area" not in r or which == "own", "no picture where the words say what changed |", r[-150:].replace("\n", " / "))
r, t = go("picture()"); check("screen area" in r, f"a picture of what is at rest: {t:.0f} ms"); time.sleep(.6)
if which != "own":
    go("click('Now')"); time.sleep(.6); r, t = go("click('Paint')"); check("screen area" in r, f"one comes by itself where they don't: {t:.0f} ms |", r[-170:].replace("\n", " / "))
r, t = go("click('Idle')"); check(t < 1500 and "Idle" in r, f"nothing comes of it: {t:.0f} ms")
if p: p.terminate()
c.close(); print("FAILED" if fails else "ALL PASSED", fails); sys.exit(bool(fails))
