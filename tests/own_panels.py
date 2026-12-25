"""Buttons in Computer Dive's own panels, a widget and the one for the user's own voice, are pressed by name, and nothing under them is touched; a click
by place still goes through to what lies beneath. No model and no voice part: own_panels.py"""
import re, threading
from lib import *
page = pathlib.Path(os.environ["XDG_RUNTIME_DIR"]) / "under.html"
page.write_text("<title>Under</title><body style='margin:0;height:100vh'>")
c = Core("--no-model", "--no-voice", url=page.as_uri()); time.sleep(3)
bad = 0
def check(name, ok, *more):
    global bad
    bad += not ok; print("ok  " if ok else "FAIL", name, "" if ok else " ".join(str(m) for m in more)[:600], flush=True)
def go(code): return c.ask({"t": "go", "code": code}, limit=30)[0]["r"]
def under():
    r = c.act({"do": "script", "text": "return window.N"})[0]["r"]
    return int(r.split()[-1]) if r.split()[-1].isdigit() else r
c.act({"do": "script", "text": "window.N=0;addEventListener('mousedown',()=>N++,true)"})
# The voice part's place, to open its panel and hear which of its buttons were pressed.
voice = c.connect("speak"); heard = []
def listen():
    for l in voice:
        m = json.loads(l)
        if m.get("t") == "clone": heard.append(m["do"])
threading.Thread(target=listen, daemon=True).start()
def panel(**k): voice.write(json.dumps({"t": "clone", "text": "Read me.", "have": False, **k}) + "\n"); voice.flush(); time.sleep(.8)
go("""widget('t', `<button onclick="dive.send('started')">Start</button> <button onclick="dive.send('reset')">Reset</button><button disabled>Later</button>`, {title: 'Timer', x: 300, y: 320, w: 320})"""); time.sleep(1.5)
look = c.look()["r"]
check("the screen lists the widget's buttons", all(re.search(rf'p\d+ button "{n}"', look) for n in ("Start", "Reset", "Later")) and '"Timer"' in look, look)
r = go('click("Start")'); check("a button of the widget is pressed by name, and what it says comes back", 'pressed "Start"' in r and "started" in r, r)
r = go('log(see("Reset")[0].id); click(see("Reset")[0])'); check("and by the number that see gives", 'pressed "Reset"' in r and "reset" in r, r)
r = go('click("Later")'); check("one that can't be pressed is said so", "can't be pressed" in r, r)
check("the app beneath got nothing", under() == 0, under())
r = go('click("460,420"); click("330,360")'); time.sleep(.5)
check("a click by place goes through to the app", under() == 2, under(), r)
r = go('click("Start")'); check("and right after it the panel can be pressed again", 'pressed "Start"' in r and "started" in r, r)
panel(state="ready")
look = c.look()["r"]; check("the recording panel's buttons are listed", re.search(r'button "Record"', look) and "Your own voice" in look, look)
r = go('click("Record")'); time.sleep(.5); check("Record is pressed by name", 'pressed "Record"' in r and heard == ["record"], r, heard)
panel(state="recording")
r = go('click("Done reading")'); time.sleep(.5); check("and the same button by its new word", heard == ["record", "stop"], r, heard)
panel(state="recorded", have=True)
r = go('click("Listen")'); time.sleep(.5); check("Listen", heard[-1:] == ["play"], r, heard)
r = go('click("Close")'); time.sleep(.5); check("Close", heard[-1:] == ["close"], r, heard)
panel(state="")
check("a panel that has gone isn't listed", "Your own voice" not in c.look()["r"])
go("widget('t', null)"); time.sleep(.8)
r = go('click("Start", {ms: 300})') ; check("nor is a closed widget's button", "your own panel" not in r, r)
check("the app beneath got only the clicks by place", under() == 2, under())
voice.close(); c.close(); print("FAILED" if bad else "ALL PASSED", bad); sys.exit(bool(bad))
