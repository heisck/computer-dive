"""A click into a text only puts the keyboard there, and one on a file picks it, in programs that list other things among their actions ("delete line" comes
first in GNOME's text editor). And when the user goes to another window right after a step, the next one doesn't type there. No model."""
from chain import *
sys.path.insert(0, str(REPO / "ui/tests")); from desktop import Desktop
bad = 0; home = pathlib.Path(os.environ["DIVE_RUN_HOME"]); docs = home / "Documents"; docs.mkdir(parents=True); env = {**os.environ, "HOME": str(home)}
def check(name, ok, *said): global bad; bad += not ok; print("ok  " if ok else "FAIL", name, "|", *(str(x)[:300].replace("\n", " / ") for x in said), flush=True)
def start(*a): return subprocess.Popen([str(x) for x in a], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
c = Core("--no-model", "--no-ui", "--no-voice"); d = Desktop(); d.pump(.5); go = lambda s: c.ask({"t": "go", "code": s})[0]["r"]; said = lambda r: r.split("</done>")[0]
f = docs / "list.txt"; f.write_text("one\ntwo\nthree\n"); (docs / "a-file.txt").write_text("a"); (docs / "b-file.txt").write_text("b")
p = start("gnome-text-editor", f); title("list.txt"); time.sleep(2)
def seen(what, secs=10):
    """The number of a control; said if it took more than the first look, and what that one saw."""
    end = time.time() + secs; first = None
    while time.time() < end:
        r = c.look()["r"]; first = first or r
        if (m := re.search(what, r)):
            if r is not first: print("     not in the first look, which saw:", repr(first[:400]), [(w["title"], w["focused"]) for w in windows()], flush=True)
            return m[1]
        time.sleep(.3)
    check(f"{what} is seen", False, first, windows()); c.close(); sys.exit(1)
field = seen(r"(d\d+) textbox")
for n in range(3):
    r = go(f"click('{field}'); key('ctrl+End'); key('x'); key('BackSpace'); key('ctrl+s'); wait(500)"); check("a click into a text changes nothing in it", f.read_text().strip() == "one\ntwo\nthree", said(r), repr(f.read_text()))
r = go(f"click('{field}'); key('ctrl+End'); type('', 'four'); key('ctrl+s'); wait(500)"); check("and what is typed next goes there", f.read_text().split() == ["one", "two", "threefour"], repr(f.read_text()))
f.write_text(""); p.kill(); p.wait(); f.write_text("top\n\n\n\nbottom\n"); p = start("gnome-text-editor", f); title("list.txt"); time.sleep(2); w = title("list.txt")
r = go(f"type('{w['x'] + w['w'] // 2},{w['y'] + w['h'] // 2}', ' here'); key('ctrl+s'); wait(500)"); check("typing at a place puts the keyboard there first", f.read_text().split() == ["top", "bottom", "here"], said(r), repr(f.read_text())); f.write_text("one\n"); time.sleep(.3)
p.kill(); p.wait(); p = start("gnome-text-editor", f); title("list.txt"); time.sleep(2); field = seen(r"(d\d+) textbox")
# The user goes elsewhere between two steps of one program.
q = start("/usr/bin/python3", REPO / "tests/pages/odd.py", "Notes to self"); mine = title("Notes to self")["id"]; time.sleep(1); go("open('list.txt')"); import threading
def away():
    time.sleep(.45); d.key(0xffe1); subprocess.run(["gdbus", "call", "--session", "--dest", "org.computerdive.Shell", "--object-path", "/org/computerdive/Shell", "--method", "org.computerdive.Shell.FocusWindow", str(mine)], capture_output=True)
threading.Thread(target=away).start(); r = go(f"click('{field}'); key('ctrl+End'); wait(700); type('', ' five'); key('ctrl+s'); wait(500)"); check("what comes after the user went to another window still goes where the work is", f.read_text().split()[-1] == "five", said(r), repr(f.read_text()))
# And during a drag, which can't have brought that window up. What is typed there would be the user's to find.
threading.Thread(target=lambda: (time.sleep(.25), away())).start(); go("open('list.txt'); drag(['620,380','760,380','620,400','760,400','620,420','760,420','620,440','760,440','620,460','760,460']); key('ctrl+End'); type('', ' six'); key('ctrl+s'); wait(500)")
note = c.ask({"t": "go", "code": "open('Notes to self')"})[0]["r"]; check("nor does what comes after a drag", f.read_text().split()[-1] == "six" and "six" not in note, repr(f.read_text()), note[-300:])
# Typed after another window came up unasked: the model is told how to take back just that. After it went there on purpose, it isn't.
go("window('right', 'Notes to self'); window('left', 'list.txt'); open('list.txt'); wait(500)"); w = title("Notes to self")
r = go(f"click('{w['x'] + w['w'] // 2},{w['y'] + w['h'] // 2}'); wait(400); type('', 'zz')"); check("words that may have gone astray come with the way to take them back", "ctrl+z" in said(r), said(r))
r = go("open('Notes to self'); wait(300); type('', 'yy')"); check("not those typed where it went on purpose", "ctrl+z" not in said(r) and "typed" in said(r), said(r))
p.kill(); n = start("nautilus", "--new-window", docs); title("Documents"); time.sleep(2.5); r = c.look()["r"]; cell = next((l for l in r.split("\n") if "a-file" in l), ""); id = re.search(r"\bd\d+\b", cell)
r = go(f"click('{id[0]}'); key('F2'); wait(600); type('', 'renamed'); key('Return'); wait(700)") if id else "no such file seen: " + r; check("a click on a file picks it", (docs / "renamed.txt").exists() or (docs / "renamed").exists(), said(r), [x.name for x in docs.iterdir()])
n.kill(); q.kill(); c.close(); print("FAILED" if bad else "ALL PASSED", bad); sys.exit(bool(bad))
