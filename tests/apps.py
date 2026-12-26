"""Desktop apps: unnamed buttons, sliders, long windows, waiting, reading, windows behind, text the keyboard hasn't got, Electron. No model: apps.py [electron]"""
import json, re, threading
from lib import *
bad = 0; out = {}
def check(name, ok, said=""):
    global bad; bad += not ok; print("ok  " if ok else "FAIL", name, "|", str(said)[:400].replace("\n", " / "), flush=True)
def window(title, *slow):
    p = subprocess.Popen(["/usr/bin/python3", "-u", str(REPO / "tests/pages/window.py"), title, *slow], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True); out[title] = []
    threading.Thread(target=lambda: [out[title].append(l.strip()) for l in p.stdout], daemon=True).start(); return p
def said(title, what, limit=2):
    end = time.time() + limit
    while time.time() < end:
        if any(what in l for l in out[title]): return True
        time.sleep(.02)
    return False
os.makedirs(os.path.join(os.environ["XDG_DATA_HOME"], "applications"), exist_ok=True)
c = Core("--no-model", "--no-ui", "--no-voice"); r = lambda *a: [(x["ok"], x["r"], x["ms"]) for x in c.act(*a)]
if "electron" in sys.argv:
    d = os.environ["XDG_CONFIG_HOME"]; (P := pathlib.Path(os.environ["XDG_DATA_HOME"], "applications")).mkdir(parents=True, exist_ok=True)
    (P / "elec.desktop").write_text(f"[Desktop Entry]\nType=Application\nName=Test Editor\nStartupWMClass=code\nExec=/usr/bin/code --user-data-dir {d}/code --extensions-dir {d}/x --ozone-platform=wayland --disable-workspace-trust --password-store=basic --new-window %F\n")
    x = r({"do": "open", "on": "test editor"}); end = time.time() + 20
    while time.time() < end and "Open File" not in c.look()["r"]: time.sleep(.5)
    seen = c.look()["r"]; check("an Electron app can be read", len(re.findall(r'\bd\d+ \w+ "', seen)) >= 8, (x, seen))
    x = r({"do": "click", "on": "New File..."}); time.sleep(1.2); check("and used", x[0][0] and c.look()["r"] != seen, (x, c.look()["r"]))
    c.close(); subprocess.run(["pkill", "-f", d + "/code"]); print("FAILED" if bad else "ALL PASSED", bad); sys.exit(bool(bad))
a = window("First Things"); end = time.time() + 20
# A new window is not taken to the front before it is drawn, which takes seconds on a busy computer. Until Dive's own raise has worked, the work
# is still in the browser to it: a look from outside does not move it.
while not c.act({"do": "window", "op": "raise", "on": "First Things"})[0]["ok"] and time.time() < end: time.sleep(.3)
while time.time() < end and "First Things" not in c.look()["r"]: time.sleep(.3)
seen = c.look()["r"]
check("a button with only a picture has a name", 'button "Move to Trash"' in seen, seen)
check("sliders show where they are", re.search(r'slider "Brightness" = "0 \(0 to 100\)"', seen), re.findall(r".*(?:Brightness|Copies).*", seen))
x = r({"do": "click", "on": "move to trash"}); check("and it can be pressed", said("First Things", "trash"), x)
x = r({"do": "type", "on": "Brightness", "text": "70"}, {"do": "type", "on": "Copies", "text": "12"}); check("sliders and numbers take a value", said("First Things", "Brightness 70") and said("First Things", "Copies 12"), x)
x = r({"do": "click", "on": "Start"}, {"do": "wait", "text": "Export finished"}); check("waiting works in apps", x[-1][0] and 500 < x[-1][2] < 1500, x)
x = r({"do": "hover", "on": "Hover here"}); check("hover", said("First Things", "hovered"), x)
x = r({"do": "read", "on": "Row 117"}); check("reading finds what isn't in view", x[0][0] and "Row 117" in x[0][1] or "Row 117" in c.look()["r"], x)
x = r({"do": "click", "on": "Copy mine", "double": True}); time.sleep(.2)
# The field that hides from readers, by its place in the window, wherever that is on this screen.
o = subprocess.run(["gdbus", "call", "--session", "--dest", "org.computerdive.Shell", "--object-path", "/org/computerdive/Shell", "--method", "org.computerdive.Shell.GetWindows"], capture_output=True, text=True).stdout
w = next(w for w in json.loads(o[o.index("["):o.rindex("]") + 1]) if w["title"] == "First Things")
s = "Café ✓ naïve — 東京\nsecond line"; r({"do": "click", "on": f"{w['x'] + 350},{w['y'] + 189}"})
x = r({"do": "type", "on": "", "text": s}); check("text the keyboard hasn't got", said("First Things", repr(s)), (x, out["First Things"][-2:]))
# Nobody can say whether text for wherever the keyboard is has arrived, so it stays on offer for 10 s.
end = time.time() + 14
while time.time() < end:
    time.sleep(1); x = r({"do": "click", "on": "Show clipboard", "double": True}); time.sleep(.2)
    if "the user's own words" in "".join(out["First Things"][-1:]): break
check("and the user's clipboard is as it was", "the user's own words" in "".join(out["First Things"][-1:]), (x, out["First Things"][-1:]))
b = window("Second Things"); time.sleep(1.6); c.act({"do": "window", "op": "raise", "on": "Second Things"}); time.sleep(.3); out["Second Things"].clear(); out["First Things"].clear()
seen = c.ask({"t": "look", "window": "First Things"})[0]["r"]; n = re.search(r'(d\d+) button "Move to Trash"', seen); check("a window behind can be read", n and "behind" in seen.split("\n")[0], seen)
x = r({"do": "click", "on": n[1] if n else "?"}); front = c.look()["r"].split("\n")[0]
check("and comes to the front to be used", said("First Things", "trash") and "First Things" in front and "trash" not in out["Second Things"], (x, front))
d = window("Third Things", "1.5"); time.sleep(.4)
while not (x := r({"do": "window", "op": "raise", "on": "Third Things"}))[0][0] and "no window" in x[0][1]: time.sleep(.1)
y = r({"do": "click", "on": "move to trash"}); check("a window that is slow to be drawn is raised, and can be pressed at once", x[0][0] and y[0][0] and said("Third Things", "trash"), (x, y))
for p in (a, b, d): p.terminate()
c.close(); print("FAILED" if bad else "ALL PASSED", bad); sys.exit(bool(bad))
