"""A wait that is a guess ends once what it was for has come, however the program wrote it; a wait with a purpose stays whole. No model."""
import subprocess, sys, time
from lib import *

c = Core("--no-model", "--no-ui", "--no-voice", url=FIXTURE); fails = 0

def go(code):
    t = time.time(); r = c.ask({"t": "go", "code": code})[0]["r"]; took = time.time() - t
    assert "FAILED" not in r, r[:900]
    return r, took

def check(name, took, low, high):
    global fails
    ok = low <= took <= high; fails += not ok
    print("ok  " if ok else "FAIL", f"{name}: {took:.2f} s, wanted {low} to {high}", flush=True)

# Something large that arrives after `ms`, and before it, if asked, `busy` ms of something going round.
def coming(ms, busy=0):
    return f"""page((ms, busy) => {{
  document.querySelectorAll(".late").forEach((e) => e.remove());
  const box = (tag, css) => {{ const e = document.body.insertBefore(document.createElement(tag), document.body.firstChild); e.className = "late"; e.style.cssText = css; return e; }};
  if (busy) {{ const spin = box("div", "width:200px;height:200px"); let n = 0; const turn = setInterval(() => spin.style.background = ++n % 2 ? "#333" : "#ccc", 100); setTimeout(() => {{ clearInterval(turn); spin.remove(); }}, busy); }}
  setTimeout(() => box("h1", "height:300px;background:#c33").textContent = "Arrived at last", ms);
}}, {ms}, {busy})"""

def fresh():
    go('page(() => document.querySelectorAll(".late").forEach((e) => e.remove()))')

for name, code in [
    ("first statement", "wait(5000)"),
    ("after a look", 'see("subscribe"); wait(5000)'),
    ("in a block", "if (see().length) { wait(5000) }"),
    ("with other code on its line", "const n = 1; if (n) wait(5000), log(n)"),
    ("in a helper", "const later = (ms) => wait(ms); later(5000)"),
]:
    fresh(); go(coming(2500))  # late enough that a slow look on a loaded machine still comes before it
    r, took = go(code); check(name, took, 0.3, 3.8); check("  and what it waited for is there", float("Arrived at last" in r), 1, 1); "Arrived at last" in r or print(r[:1500])

# What the browser's own bars do is nothing that was waited for: here a long address comes to stand in them.
fresh(); go(coming(2500)); go('page(() => void setTimeout(() => history.replaceState(null, "", "#" + "WM".repeat(200)), 700))')
r, took = go("wait(5000)"); check("while the browser's own bar changes", took, 0.3, 3.8); check("  and what it waited for is there", float("Arrived at last" in r), 1, 1)

# A sign that goes round until the thing is there is waited out, though it soon counts as moving by itself.
for name, code in [("a sign that goes round after a click", 'click("Subscribe"); wait(5000)'), ("and as the first statement", "wait(5000)")]:
    fresh(); go(coming(4000, busy=3900))
    r, took = go(code + '; log("there:", page(() => !!document.querySelector("h1.late")))'); check(name, float("there: true" in r), 1, 1); check("  and the wait ends once it is", took, 0.3, 4.9)

fresh()
_, took = go('click("Subscribe"); say("there"); wait(3000)'); check("words said in between", took, 0, 1.5)
go(coming(600))
_, took = go('click("Subscribe"); wait(() => see("arrived").length); wait(4000)'); check("after what was waited for has shown", took, 0.5, 2.8)
fresh()
_, took = go("wait(1500)"); check("nothing comes: in full", took, 1.45, 2.4)
_, took = go('for (let i = 0; i < 3; i++) { click("Subscribe"); wait(600) }'); check("a loop sets its own pace", took, 1.8, 3.5)
_, took = go('[1, 2].forEach(() => { click("Subscribe"); wait(600) })'); check("so does forEach", took, 1.2, 2.8)
go('const pace = () => { for (let i = 0; i < 3; i++) { click("Subscribe"); wait(500) } }')
_, took = go("pace()"); check("and a loop in a function of its own, from its second turn", took, 1.0, 3)

# Over 5 s: only what was seen at work for a while and then stayed done.
go(coming(3500, busy=3400))
r, took = go('click("Subscribe"); wait(20000)'); check("a long wait for a job seen to end", took, 5.5, 9.5); check("  and its result is there", float("Arrived at last" in r), 1, 1)
# A caret that blinks all along is no work: the job is still seen to end.
go("""page(() => { const c = document.body.appendChild(document.createElement("div")); c.id = "caret"; c.style.cssText = "position:fixed;left:40px;bottom:40px;width:2px;height:24px;background:#000"; window.blink = setInterval(() => c.style.opacity ^= 1, 500); })""")
fresh(); go(coming(3500, busy=3400))
_, took = go('click("Subscribe"); wait(20000)'); check("so is one beside a blinking caret", took, 5.5, 9.5)
go('page(() => { clearInterval(window.blink); document.querySelector("#caret").remove(); })')
fresh(); go(coming(600))
_, took = go('click("Subscribe"); wait(7000)'); check("not for one change, however large", took, 7, 8.5)
fresh(); go(coming(1200, busy=1100))
_, took = go('click("Subscribe"); wait(7000)'); check("nor after a moment's movement", took, 7, 8.5)
fresh(); go(coming(60000, busy=60000))
_, took = go('click("Subscribe"); wait(8000)'); check("nor while it still goes on", took, 8, 9.5)
fresh()
player = subprocess.Popen([sys.executable, str(REPO / "tests/pages/player.py"), "dive_test"], stdout=subprocess.PIPE, text=True); assert player.stdout.readline() == "ready\n"
go(coming(3500, busy=3400))
_, took = go('click("Subscribe"); wait(9000)'); check("nor while something plays", took, 9, 10.5)
player.terminate()
c.close(); print("ALL PASSED" if not fails else f"{fails} FAILED"); raise SystemExit(bool(fails))
