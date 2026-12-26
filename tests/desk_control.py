"""Windows and settings by voice-style requests, no model. Needs WindowAction in the extension. System changes are dry runs (DIVE_DRY)."""
from lib import *
c = Core("--no-model", "--no-ui", "--no-voice", url=FIXTURE); print(c.ready); fails = 0; ms = []
def wins():
    r = subprocess.run("gdbus call --session --dest org.computerdive.Shell --object-path /org/computerdive/Shell --method org.computerdive.Shell.GetWindows", shell=True, capture_output=True, text=True).stdout
    return json.loads(r[r.index("["):r.rindex("]") + 1])
def box(app=""): return next(w for w in wins() if app in w["app"].lower() or app in w["title"].lower())
def say(t, ok):
    global fails
    r = c.say(t)[-1]; ms.append(r.get("done_ms") or 9999); w = None; end = time.time() + 3
    while True:   # the window settles a moment after the answer
        try: good = r["t"] == "instant" and ok(r)
        except Exception as e: good = False; w = repr(e)
        if good or time.time() > end: break
        time.sleep(.03)
    fails += not good; print("ok  " if good else "FAIL", t, "|", r.get("done_ms"), "ms", r.get("did") or r.get("error"), "" if good else (w, wins()))
for t, want in [("turn on bluetooth", "Bluetooth is on"), ("turn the wifi off", "nmcli radio wifi off"), ("set the volume to 40 percent", "volume 40%")]:
    say(t, lambda r: want in r["did"][0])
near = lambda a, b, t=12: abs(a - b) <= t
W, H = (int(int(n) / float(os.environ.get("SCALE", 1))) for n in os.environ.get("SIZE", "1280x800").split("x"))
say("open the text editor", lambda r: "Text Editor" in r["did"][0]); E = "text editor"
say("put this window in the middle of the screen", lambda r: (lambda w: near(w["x"] + w["w"] / 2, W / 2) and near(w["y"] + w["h"] / 2, 16 + H / 2, 20))(box(E)))
say("move the text editor to the left half", lambda r: (lambda w: near(w["x"], 0) and near(w["w"], W / 2))(box(E)))
say("put it in the top right corner", lambda r: (lambda w: near(w["x"], W / 2) and near(w["h"], H / 2 - 16, 20))(box(E)))
say("maximize it", lambda r: near(box(E)["w"], W)); say("minimize it", lambda r: box(E)["minimized"])
# From inside an app to the browser and back: what was asked for is in front each time.
def front(what, ours):
    global fails
    c.ask({"t": "go", "code": "window('raise','Text Editor')"}); c.ask({"t": "go", "code": what}); w = next(w for w in wins() if w["focused"])
    ok = ("editor" not in w["app"].lower()) == ours; fails += not ok; print("ok  " if ok else "FAIL", what, "| in front:", w["app"], w["title"])
front("1", False); front(f"open('{FIXTURE}')", True); front("tab('new')", True); front(f"open('{FIXTURE}'); open('about:blank')", True); front("back()", True); front("tab('1')", True); front("tab('Dive fixture')", True)
t = time.time(); front(f"open('{FIXTURE}'); open('Text Editor')", False); took = time.time() - t; n = sum("editor" in w["app"].lower() for w in wins()); ok = took < 1.5 and n == 1; fails += not ok; print("ok  " if ok else "FAIL", f"an app that is open comes back at once: {took:.2f} s, {n} window")
seen = c.look()["r"]; ok = "text-editor" in seen.split("\n")[0]; fails += not ok; print("ok  " if ok else "FAIL", "and it is what is read, not the browser with its two tabs |", seen[:90])
r = c.ask({"t": "go", "code": "log(read('first card'))"})[0]["r"]; ok = "First card" in r; fails += not ok; print("ok  " if ok else "FAIL", "from inside the app, the page behind it is read too")
say("close the text editor window", lambda r: not any(E in w["app"].lower() for w in wins()))
print(f"done: p50 {pct(ms,.5)} p95 {pct(ms,.95)} ms"); c.close(); print("FAILED" if fails else "ALL PASSED", fails); sys.exit(bool(fails))
