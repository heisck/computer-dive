"""The user goes to another window while a click is still waiting for what it is to press, so that it might have been the click that brought it up. Nothing is typed or pressed there until it is
said which window is meant. No model."""
import threading
from chain import *
sys.path.insert(0, str(REPO / "ui/tests")); from desktop import Desktop
bad = 0; out = pathlib.Path(os.environ["XDG_RUNTIME_DIR"], "notes.out"); ODD = REPO / "tests/pages/odd.py"
def check(name, ok, *said): global bad; bad += not ok; print("ok  " if ok else "FAIL", name, "|", *(str(x)[:400].replace("\n", " / ") for x in said), flush=True)
def start(*a, to=subprocess.DEVNULL): return subprocess.Popen(["/usr/bin/python3", "-u", ODD, *a], stdout=to, stderr=subprocess.DEVNULL)
c = Core("--no-model", "--no-ui", "--no-voice"); d = Desktop(); d.pump(.5); go = lambda s: c.ask({"t": "go", "code": s})[0]["r"].split("</done>")[0]
q = start("Notes to self", to=open(out, "w")); mine = title("Notes to self")["id"]; s = start("Slow thing", "slow", f"to={mine}"); title("Slow thing"); time.sleep(1.5)
def theirs(want=None):
    """What their window holds. Waited for where something is to come: a busy window writes it down late."""
    end = time.time() + 3; now = None
    while now is None or want is not None and now != want and time.time() < end: time.sleep(.3); now = ([""] + [l[7:-1] for l in out.read_text().splitlines()])[-1]
    return now
def away():
    time.sleep(.45); d.key(0xffe1); subprocess.run(["gdbus", "call", "--session", "--dest", "org.computerdive.Shell", "--object-path", "/org/computerdive/Shell", "--method", "org.computerdive.Shell.FocusWindow", str(mine)], capture_output=True)
def meanwhile(code): threading.Thread(target=away).start(); return go(code)
fine = lambda r: "FAILED" not in r
go("window('right', 'Notes to self'); window('left', 'Slow thing'); open('Slow thing'); wait(500)"); w = title("Notes to self"); at = f"{w['x'] + w['w'] // 2},{w['y'] + w['h'] // 2}"
r = go(f"click('{at}'); wait(300); type('', 'one')"); check("another window that was itself clicked on takes what is typed", fine(r) and theirs("one") == "one", r, theirs())
r = go("open('Slow thing'); wait(300); open('Notes to self'); type('', ' two')"); check("so does one that was opened", fine(r) and theirs("one two") == "one two", r, theirs())
r = go(f"open('Slow thing'); type('{at}', ' three'); type('', ' four')"); check("and one that was typed into at a place", fine(r) and theirs("one two three four") == "one two three four", r, theirs()); had = theirs()
for then in ("type('', '2024')", "key('ctrl+a'); key('BackSpace')", "wait(200); type('', '2024'); key('Return')"):
    go("open('Slow thing'); wait(300)"); r = meanwhile(f"click('Think'); click('Carry on'); {then}"); check(f"the user goes there while a click waits; then {then}: not in their window", theirs() == had, r, theirs())
# To us it is the same whether they went there just as the press was made or the press brought it up.
for then in ("type('', '2024'); key('Return')", "key('ctrl+a'); key('BackSpace')", "click('640,20'); key('x')"):
    for gap in ("", "", "", "wait(400); "):
        go("open('Slow thing'); wait(300)"); r = go(f"click('Hand over'); {gap}{then}"); now = theirs()
        # What is on its way through GNOME's input method just as it comes up still arrives, as below: a few letters, never the Enter, and nothing of theirs goes.
        late = bool(gap) and now != had and sorted(now) == sorted(had + "2024"[:len(now) - len(had)]) and "pressed Return" not in r
        check(f"it comes up with a press; then {gap}{then}: not there" + ", and it is said why" * bool(gap), (now == had or late) and (not gap or "is in front now instead of" in r and "open('Slow thing')" in r), r, now); had = now if late else had
# A select-all on its way as their window came up may have left their text selected.
r = go("key('ctrl+End'); type('', ' meant')"); check("asked for once more, it is meant", fine(r) and theirs(had + " meant") == had + " meant", r, theirs()); had = theirs()
for gap in ("", "wait(400); ", ""):
    go("open('Slow thing'); wait(300)"); r = go(f"click('Hand over'); {gap}window('maximize')"); time.sleep(.5); w = title("Notes to self")["w"]
    check(f"it comes up with a press; then {gap}window('maximize') without a name: not that one", w < 1200, r, w); go("window('left', 'Slow thing'); wait(300)")
long = "the quick brown fox jumps over the lazy dog " * 4
for code in (f"for(let i=0;i<60;i++) type('', '{long}'); key('Return')", "for(let i=0;i<60;i++) key('x', 50); key('Return')"):
    # What is on its way just as they get there still arrives: a few letters, never the Enter.
    go("open('Slow thing'); wait(300)"); r = meanwhile(code); check(f"the user goes there in the middle of {code[:40]}…: the rest is not for their window, and it is said how far it came, or it went on in its own", theirs().startswith(had) and len(theirs()) < len(had) + 5 and ("pressed Return" not in r if "FAILED" in r else title("Slow thing")["focused"]), r[-500:], theirs()); had = theirs()
go("open('Slow thing'); wait(300)"); threading.Thread(target=away).start(); time.sleep(1.2); r = go("window('maximize'); wait(300)"); end = time.time() + 3
# It may still be busy with the thousands of letters from before.
while (ws := [title(n)["w"] for n in ("Slow thing", "Notes to self")])[0] <= 1200 and time.time() < end: time.sleep(.1)
check("the user is elsewhere: window('maximize') is for the window the work is in", ws[0] > 1200 > ws[1], r, ws); go("window('left', 'Slow thing'); wait(300)")
go("open('Slow thing'); wait(300)"); meanwhile("click('Think'); click('Carry on')"); time.sleep(.3); subprocess.run(["gdbus", "call", "--session", "--dest", "org.computerdive.Shell", "--object-path", "/org/computerdive/Shell", "--method", "org.computerdive.Shell.FocusWindow", str(title("Slow thing")["id"])], capture_output=True)
time.sleep(1.2); r = go("type('', 'back')"); check("the user comes back by themselves: it goes on there", fine(r) and "Slowthing" in r and theirs() == had, r, theirs())
go("open('Slow thing'); wait(300)"); away(); time.sleep(1.5); r = c.say("maximize this window")[-1]; time.sleep(.5); ws = [title(n)["w"] for n in ("Slow thing", "Notes to self")]
check("the job is over and the user is elsewhere: what they say is for their window", ws[1] > 1200 > ws[0], r.get("did"), ws); go("window('right', 'Notes to self')")
for gap in ("", "wait(400); ", ""):
    go("open('Slow thing'); wait(300)"); r = go(f"click('Hand over'); {gap}window('close')"); time.sleep(.5); check(f"it comes up with a press; then {gap}window('close'): it stays open", any("Notes to self" in w["title"] for w in windows()), r)
    s.kill(); s = start("Slow thing", "slow", f"to={mine}"); title("Slow thing"); time.sleep(1.5)
q.kill(); s.kill(); c.close(); print("FAILED" if bad else "ALL PASSED", bad); sys.exit(bool(bad))
