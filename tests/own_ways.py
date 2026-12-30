"""Does a real model use what the desktop can do by itself, and what it is told of the windows, rather than guess at places? Several different things, each checked by what came of it.
Uses the AI subscription (a minute or so).   own_ways.py [middle | own] [model] [effort]"""
from chain import *
import re, threading
args = [a for a in sys.argv[1:] if a not in ("middle", "own")]; model, effort = (args + ["claude-sonnet-5-6", "low"][len(args):])[:2]; ODD = REPO / "tests/pages/odd.py"; NAMES = ["Notes to self", "Second list", "Third list"]; bad = 0
c = Core("--no-ui", "--no-voice", "--model", model, "--effort", effort, env={"DIVE_LEARN": "off"}); procs = []
def programs():
    """What it has written so far, from the core's own record."""
    out = []
    for f in sorted(pathlib.Path(os.environ["XDG_STATE_HOME"]).rglob("*.jsonl")):
        for l in f.read_text().splitlines():
            try: m = json.loads(l)
            except ValueError: continue
            if isinstance(m.get("what"), str) and m["what"].startswith("go: "): out.append(m["what"][4:].replace("\n", " "))
    return out
def at(n): return next((x for x in windows() if x["title"] == n), None)
for n in NAMES:
    procs.append(subprocess.Popen(["/usr/bin/python3", str(ODD), n], stdout=subprocess.DEVNULL)); end = time.time() + 20
    while at(n) is None and time.time() < end: time.sleep(.02)
    time.sleep(.4)
def overview(): return "true" in subprocess.run(["gdbus", "call", "--session", "--dest", "org.gnome.Shell", "--object-path", "/org/gnome/Shell", "--method", "org.freedesktop.DBus.Properties.Get", "org.gnome.Shell", "OverviewActive"], capture_output=True, text=True).stdout
def pictures(): return {p for r in (os.environ["XDG_PICTURES_DIR"], os.environ["DIVE_RUN_HOME"]) for p in pathlib.Path(r).rglob("*.png")}
had = pictures(); H = max(x["y"] + x["h"] for x in windows())
def beside(a, b): a, b = at(a), at(b); return a["x"] < 24 and abs(a["w"] - 640) < 40 and abs(b["x"] - 640) < 40 and abs(b["w"] - 640) < 40
ASKS = [("Put Second list on the left half of my screen and Notes to self on the right half", lambda: beside(NAMES[1], NAMES[0])),
        ("Take Third list to another workspace, but I want to stay here with the other two", lambda: at(NAMES[2])["workspace"] != at(NAMES[0])["workspace"]),
        ("Show me all of my open windows at once so I can pick one", overview),
        ("Okay close that view, and save me a picture of just the Second list window", lambda: bool(pictures() - had) and not overview())]
def told(what, ask, done, r, took, k):
    global bad
    time.sleep(.8); ok = bool(done()); bad += not ok; now = programs()[k:]
    places = sum(len(re.findall(r"(?:click|drag|hover)\(\[?['\"]i?\d+,\d+|move:\d", p)) for p in now)
    print("ok  " if ok else "FAIL", f"{took:.1f} s, {r.get('steps')} turns, {len(now)} programs, {places} by places | {what}{ask} | {' ## '.join(now)[:900]} | said: {str(r.get('reply'))[:100]}", flush=True)
def middle():
    # In the middle of a job something opens that it has never been told of.
    k = len(programs()); t = time.time(); r = {}
    job = threading.Thread(target=lambda: r.update(c.say("Bring Third list to the front and make it fill the screen, wait fifteen seconds, then make it a normal size again", limit=100)[-1])); job.start(); time.sleep(6)
    procs.append(subprocess.Popen(["/usr/bin/python3", str(ODD), "Shopping"], stdout=subprocess.DEVNULL)); end = time.time() + 20
    while at("Shopping") is None and time.time() < end: time.sleep(.02)
    c.act({"do": "window", "op": "raise", "on": "Third list"}); time.sleep(1); t = time.time()
    c.ui_send({"t": "text", "text": "while that goes on, put the window that has just opened on the left half of the screen and Second list on the right half"})
    while not (at("Shopping") and beside("Shopping", NAMES[1])) and time.time() < t + 45: time.sleep(.1)
    took = time.time() - t; job.join(); time.sleep(4)
    told("while it works: ", "the window that has just opened next to another", lambda: beside("Shopping", NAMES[1]), r, took, k)
# A desktop that isn't like the others: these shortcuts are its own, and the usual ones do nothing.
def key(name, to): subprocess.run(["gsettings", "set", "org.gnome.shell.keybindings", name, to], check=True)
def another():
    """A picture that wasn't there, as a file or only copied."""
    global had
    copied = subprocess.run(["wl-paste", "--type", "image/png"], capture_output=True, timeout=5).stdout; new = pictures() - had | ({hash(copied)} - had if copied else set()); had |= new; return bool(new)
OWN = [("Take a picture of just the window that is in front, with the desktop's own shortcut for that", another), ("Show me the list of all my apps", overview)]
if "middle" in sys.argv: middle(); ASKS = []
if "own" in sys.argv: key("screenshot-window", "['<Super>F9']"); key("toggle-application-view", "['<Super>F7']"); key("toggle-overview", "[]"); subprocess.run(["gsettings", "set", "org.gnome.mutter", "overlay-key", ""], check=True); ASKS = OWN; time.sleep(1)
for ask, done in ASKS:
    k = len(programs()); t = time.time(); r = c.say(ask, limit=80)[-1]; took = time.time() - t; told("", ask, done, r, took, k)
for p in procs: p.kill()
c.close(); print("ALL PASSED" if not bad else f"FAILED {bad}"); sys.exit(bool(bad))
