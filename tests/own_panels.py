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
def got(want):
    for _ in range(50):
        if heard[-len(want):] == want: return True
        time.sleep(.1)
    return False
def panel(**k): voice.write(json.dumps({"t": "clone", "text": "Read me.", "have": False, **k}) + "\n"); voice.flush(); time.sleep(.8)
go("""widget('t', `<button onclick="dive.send('started')">Start</button> <button onclick="dive.send('reset')">Reset</button><button disabled>Later</button>`, {title: 'Timer', x: 300, y: 320, w: 320})""")
# Its page takes a moment to be up, longer on a busy computer.
def listed(word):
    for _ in range(50):
        look = c.look()["r"]
        if word in look: break
        time.sleep(.2)
    return look
look = listed('"Start"')
check("the screen lists the widget's buttons", all(re.search(rf'p\d+ button "{n}"', look) for n in ("Start", "Reset", "Later")) and '"Timer"' in look, look)
r = go('click("Start")'); check("a button of the widget is pressed by name, and what it says comes back", 'pressed "Start"' in r and "started" in r, r)
r = go('log(see("Reset")[0].id); click(see("Reset")[0])'); check("and by the number that see gives", 'pressed "Reset"' in r and "reset" in r, r)
r = go('click("Later")'); check("one that can't be pressed is said so", "can't be pressed" in r, r)
check("the app beneath got nothing", under() == 0, under())
r = go('click("460,420"); click("330,360")'); time.sleep(.5)
check("a click by place goes through to the app", under() == 2, under(), r)
r = go('click("Start")'); check("and right after it the panel can be pressed again", 'pressed "Start"' in r and under() == 2, r)
panel(state="ready")
look = listed('"Record"'); check("the recording panel's buttons are listed", re.search(r'button "Record"', look) and "Your own voice" in look, look)
r = go('click("Record")'); ok = got(["record"]); check("Record is pressed by name", 'pressed "Record"' in r and ok, heard, r)
panel(state="recording")
r = go('click("Done reading")'); ok = got(["record", "stop"]); check("and the same button by its new word", ok, heard, r)
panel(state="recorded", have=True)
r = go('click("Listen")'); ok = got(["play"]); check("Listen", ok, heard, r)
r = go('click("Close")'); ok = got(["close"]); check("Close", ok, heard, r)
panel(state="")
check("a panel that has gone isn't listed", "Your own voice" not in c.look()["r"])
go("widget('t', null)"); time.sleep(.8)
r = go('click("Start", {ms: 300})') ; check("nor is a closed widget's button", "your own panel" not in r, r)
check("the app beneath got only the clicks by place", under() == 2, under())
c.close(); print("FAILED" if bad else "ALL PASSED", bad, flush=True); os._exit(bool(bad))  # the thread that listens would hold up the way out
