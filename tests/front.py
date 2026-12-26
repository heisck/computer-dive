"""What is opened is in front, or the program ends there: text meant for one app must never land in another. Window actions say what came of them.
   front.py [slow]   slow: apps that show no window, or refuse. No model."""
import threading
from chain import *
bad = 0; out = {}; apps = pathlib.Path(os.environ["XDG_DATA_HOME"], "applications"); apps.mkdir(parents=True, exist_ok=True)
ODD, RAN = str(REPO / "tests/pages/odd.py"), os.environ["XDG_RUNTIME_DIR"] + "/ran"
def check(name, ok, said=""):
    global bad; bad += not ok; print("ok  " if ok else "FAIL", name, "|", str(said)[:400].replace("\n", " / "), flush=True)
def entry(file, name, run, more=""): (apps / f"{file}.desktop").write_text(f"[Desktop Entry]\nType=Application\nName={name}\nExec={run}\n{more}")
def window(title, *how):
    p = subprocess.Popen(["/usr/bin/python3", "-u", ODD, title, *how], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True); out[title] = []
    threading.Thread(target=lambda: [out[title].append(l.strip()) for l in p.stdout], daemon=True).start(); return p
def typed(title, what, limit=2):
    end = time.time() + limit
    while time.time() < end and not any(what in l for l in out[title]): time.sleep(.02)
    return any(what in l for l in out[title])
def starter(name, line):
    f = pathlib.Path(os.environ["XDG_RUNTIME_DIR"], name); f.write_text("#!/bin/sh\n" + line + "\n"); f.chmod(0o700); return f
# Like T3 Code: the launcher has one name, the entry its window belongs to a longer one, which isn't shown.
entry("zebra", "Zebra Notes", starter("zebra", f"echo x >>'{RAN}'; exec /usr/bin/python3 '{ODD}' 'Zebra Notes'")); entry("dive.test.ZebraNotes", "Zebra Notes (Beta)", "false", "NoDisplay=true\n")
entry("silent", "Silent Thing", "true"); entry("late", "Late Riser", starter("late", f"exec /usr/bin/python3 '{ODD}' 'Late Riser' late=5"))
c = Core("--no-model", "--no-ui", "--no-voice"); r = lambda *a: [(x["ok"], x["r"], x["ms"]) for x in c.act(*a)]; go = lambda code: c.ask({"t": "go", "code": code})[0]["r"]
front = lambda: c.look()["r"].split("\n")[0]
def until(what, limit=8):
    end = time.time() + limit
    while time.time() < end and what not in front(): time.sleep(.1)
    return what in front()
a = window("Zebra Notes"); until("Zebra Notes"); end = time.time() + 10
while time.time() < end and not any("Beta" in w["app"] for w in windows()): time.sleep(.2)   # GNOME takes a moment to read a new entry
b = window("Other Things"); check("another window is in front to begin with", until("Other Things"), front())
if "slow" not in sys.argv:
    x = go("open('Zebra Notes'); type('', 'for the zebra')"); check("an app whose window has a longer name comes forward and gets the text", typed("Zebra Notes", "for the zebra") and not out["Other Things"], (x, out)); check("without being started again", not os.path.exists(RAN))
    x = r({"do": "window", "op": "minimize", "on": "Zebra Notes"}); check("minimize says which window", x[0][0] and "Zebra" in x[0][1], x); check("and it is gone from view", "Zebra" not in front(), front())
    x = r({"do": "open", "on": "Zebra Notes"}); check("a minimized one comes back", x[0][0] and "Zebra" in front(), (x, front()))
    x = r({"do": "window", "op": "maximize", "on": "Zebra Notes"}, {"do": "window", "op": "maximize", "on": "Zebra Notes"}); check("maximize works, and a second one says nothing changed", x[0][0] and "nothing" not in x[0][1] and "changed nothing" in x[1][1], x)
    x = r({"do": "window", "op": "raise", "on": "Other Things"}); check("raise", x[0][0] and "Other Things" in front(), x)
    x = r({"do": "open", "on": "Zebra Notes", "new": True}); check("one more window when asked for", x[0][0] and os.path.exists(RAN), (x, front()))
    # The user goes to another window by themselves while there is work in this one.
    def by_hand(part): w = next(w for w in windows() if part in w["title"]); subprocess.run(["gdbus", "call", "--session", "--dest", "org.computerdive.Shell", "--object-path", "/org/computerdive/Shell", "--method", "org.computerdive.Shell.FocusWindow", str(w["id"])], capture_output=True)
    r({"do": "type", "on": "", "text": "first"}); time.sleep(1.3); by_hand("Other Things"); ok = until("Other Things"); out["Other Things"].clear(); t = time.time(); x = r({"do": "type", "on": "", "text": " and on"})
    check(f"the work goes on in its own window, which comes back to the front ({(time.time() - t) * 1000:.0f} ms)", ok and x[0][0] and "Zebra" in front() and not typed("Other Things", "and on", .5), (x, front(), out["Other Things"]))
    time.sleep(1.3); n = window("New One"); until("New One"); x = r({"do": "type", "on": "", "text": "for the new"}); check("one that has just been opened is gone on with", typed("New One", "for the new"), (x, out)); n.terminate(); time.sleep(.5); r({"do": "window", "op": "raise", "on": "Other Things"})
    # It is in the list before it is drawn and in front: coming up a moment later, it isn't the user who went there.
    n = window("Slow Painter", "blank=2.5"); end = time.time() + 8
    while time.time() < end and not any("Slow Painter" in w["title"] for w in windows()): time.sleep(.02)
    early = [w for w in windows() if "Slow Painter" in w["title"]]; go("window('maximize', 'Slow Painter')"); ok = until("Slow Painter"); time.sleep(1.3); x = go("type('', 'for the slow one')")
    check("one that is acted on before it is drawn stays in front once it is", early and early[0].get("coming") and ok and "Slow Painter" in front(), (early, x, front())); n.terminate(); until("Slow Painter", 0); time.sleep(1)
    x = r({"do": "open", "on": "Late Riser"}); check("a slow one is waited for", x[0][0] and "Late Riser" in front() and x[0][2] > 4000, (x, front()))
else:
    t = time.time(); x = go("open('Silent Thing'); type('', 'not for you')"); check("an app that shows no window ends the program, and says what is in front", "FAILED" in x and "Other Things" in x.split("<screen>")[0] and not typed("Other Things", "not for you", .5), (f"{time.time() - t:.0f} s", x))
    s = window("Stubborn One", "stubborn"); until("Stubborn One"); x = r({"do": "window", "op": "close", "on": "Stubborn One"}); check("one that won't close is told of", not x[0][0] and "still open" in x[0][1], x); s.kill()
    k = window("Parent Thing", "child"); until("Parent Thing asks"); x = r({"do": "window", "op": "minimize", "on": "Parent Thing asks"}); check("one that can't be minimized is told of", not x[0][0] and "did nothing" in x[0][1], x); k.kill()
for p in (a, b): p.terminate()
c.close(); print("FAILED" if bad else "ALL PASSED", bad); sys.exit(bool(bad))
