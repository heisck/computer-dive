"""Reading and working another browser by the words on its page, each step named before it is there. browsers.py firefox | chrome-read [max]"""
from chain import *
c = Core("--no-model", "--no-ui", "--no-voice"); p = other(which, (REPO / "tests/pages/threads.html").as_uri()); title("threads"); time.sleep(2); fails = 0
def go(s): t = time.time(); r = c.ask({"t": "go", "code": s})[0]["r"]; return r, (time.time() - t) * 1000
def check(ok, *what): global fails; fails += not ok; print("ok  " if ok else "FAIL", *what)
if "max" in sys.argv: go("window('maximize', 'threads')"); time.sleep(1)
ms = [c.look()["ms"] for _ in range(6)]; r = c.look()["r"]; check("New thread" in r and "Release notes" in r and "textbox" in r, f"the page as text, in {pct(ms, .5):.0f} ms |", r[-120:].replace("\n", " / "))
r, ms = go("click('New thread'); click('mobile-app'); type('', 'the login button is cut off'); key('Enter')"); time.sleep(.3); w = [w["title"] for w in windows()]
check(any("sent to mobile-app: the login button is cut off" in t for t in w), f"four steps by name in one program: {ms:.0f} ms |", w[-1]); r, _ = go("click('New thread'); click('nowhere')"); check("no \"nowhere\"" in r and "server" in r, "a wrong guess stops there and shows what is there instead |", r[:230].replace("\n", " / "))
# A button that has only just come up: Firefox says it pressed it when asked to, and does nothing.
p.terminate(); time.sleep(.5); p = other(which, (REPO / "tests/pages/cards.html").as_uri()); title("cards"); time.sleep(2); go("window('maximize', 'cards')"); time.sleep(1)
at, C = [3, 0], [4, 2]; top = 125 if which == "firefox" else 90   # where the page begins, about
go("; ".join(f"drag('{175 + C[i] * 170},{top + 180}', '{175 + at[i] * 170},{top + 520}')" for i in (0, 1))); time.sleep(.4); check(title("cards 2"), "two cards dragged one after the other")
r, _ = go(f"drag('{175 + 170 * 5},{top + 180}', '{175 + 170 * 2},{top + 520}'); done('ok')"); check('Nothing at all changed' in r and 'to 515' in r, "a drag that a box in the way swallows is told of, with its place |", r[:220].replace("\n", " / "))
r, _ = go("wait('Keep playing'); click('Keep playing')"); time.sleep(.3); r = go("see('Keep playing')"); check('Keep playing' not in r[0], "a button that has only just come up is really pressed |", r[0][:200].replace("\n", " / "))
p.terminate(); c.close(); print("FAILED" if fails else "ALL PASSED", fails); sys.exit(bool(fails))
