"""The model does a task once; the same kind of request then runs from memory without it. Also: correcting it mid-task, and stop."""
import threading
from lib import *
c = Core("--model", sys.argv[1] if len(sys.argv) > 1 else "sonnet", "--no-ui", "--no-voice", url=FIXTURE); print(c.ready); fails = 0
def out(): return next((l for l in c.look()["r"].splitlines() if l.startswith("- ")), "")
def check(n, good, *x): global fails; fails += not good; print("ok  " if good else "FAIL", n, *x)
r = c.say("fill my name as Kofi and tick the remember me box")[-1]; print("  ", r.get("done_ms"), [a["a"] for a in r["acts"]])
r = c.say("Fill my name as Ama Serwaa and tick the remember me box")[-1]; full = c.look()["r"]
check("second time needs no model", r["t"] == "instant" and "Ama Serwaa" in full and "(checked)" in full, r.get("how"), r.get("first_act_ms"), r.get("done_ms"), r.get("did") or r.get("acts"))
# A correction sent while it works joins the same task.
f = c.connect("ctl"); f.write(json.dumps({"t": "text", "text": "put the name Yaw in the box, choose the colour red, then tell me what the first card says"}) + "\n"); f.flush(); time.sleep(.7)
t0 = time.perf_counter(); r = c.say("no wait, sorry, make the name Akua and the colour blue")[-1]; full = ""
# One that comes when the last step is already written is done right after it.
while not ('Akua' in full and '= "Blue"' in full) and time.perf_counter() - t0 < 15: time.sleep(.3); full = c.look()["r"]
check("correction mid-task", 'Akua' in full and '= "Blue"' in full, round((time.perf_counter() - t0) * 1000), repr(r.get("reply")), r.get("acts"), full[:0 if 'Akua' in full else 600])
f = c.connect("ctl"); f.write(json.dumps({"t": "text", "text": "click every button on this page one after the other, with half a second between them"}) + "\n"); f.flush(); time.sleep(2.5)
t0 = time.perf_counter(); r = c.say("nah nah leave it")[-1]; ms = (time.perf_counter() - t0) * 1000; a = out(); time.sleep(3); check("stop mid-task, in any words", a == out(), f"{ms:.0f} ms", a, out(), repr(r.get("reply")))
r = c.say("say hello in one word")[-1]; check("works after stop", bool(r.get("reply")), r.get("done_ms"), repr(r.get("reply")))
c.close(); print("FAILED" if fails else "ALL PASSED", fails); sys.exit(bool(fails))
