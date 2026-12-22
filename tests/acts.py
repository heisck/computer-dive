"""Every browser action against the fixture page, checked by what the page itself recorded, with timings."""
import threading, json, time
from lib import *
c = Core("--no-model", "--no-ui", "--no-voice", url=FIXTURE, env={"DIVE_CAREFUL": "1"}); print(c.ready)
fails = 0; times = {}
def check(name, acts, want=None, ok=True):
    global fails
    r = c.act(*acts); out = next((l for l in c.look()["r"].splitlines() if l.startswith("- ") ), "")
    good = all(x["ok"] == ok for x in r[-1:]) and (want is None or out == "- " + want)
    times.setdefault(acts[-1]["do"], []).append(r[-1]["ms"])
    fails += not good; print("ok  " if good else "FAIL", name, [f'{x["ms"]}ms {x["r"]}' for x in r], "" if good else out)
C = lambda on, **k: {"do": "click", "on": on, **k}
print(c.look()["r"])
check("by name", [C("Subscribe")], "sub"); check("with role word", [C("subscribe button")], "sub"); check("aria label", [C("close dialog")], "closed")
check("number", [C(next(l.split()[0] for l in c.look()["r"].splitlines() if "Subscribe" in l))], "sub")
check("disabled refused", [C("Frozen", ms=100)], ok=False)
check("missing explains", [C("Subscrib to nothing", ms=100)], ok=False)
check("type", [{"do": "type", "on": "your name", "text": "Ama Kofi é"}], "name=Ama Kofi é")
check("retype replaces", [{"do": "type", "on": "your name", "text": "Bo"}], "name=Bo")
check("search enter", [{"do": "type", "on": "search box", "text": "lofi", "enter": True}], "search=lofi")
check("password refused", [{"do": "type", "on": "Password", "text": "x"}], ok=False)
check("checkbox", [C("remember me")], "agree=true"); check("custom div", [C("second card")], "card2")
check("menu then item", [C("Open menu"), C("Export")], "exported")
check("waits for late", [C("Load more"), C("Arrived late")], "late ok")
check("shadow dom", [C("shadow button")], "shadow ok"); check("iframe", [C("in the frame")], "frame ok")
check("tall, middle below the fold", [{"do": "scroll", "to": "Above the tall one"}, C("Tall thumbnail"), {"do": "scroll", "to": "top"}], "tall ok"); check("offscreen", [C("Deep button")], None); check("scroll top", [{"do": "scroll", "to": "top"}], "deep ok")
# Careful mode: a one-line question, answered by voice or typing; nothing happens before that.
def answer(ok):
    for l in c.ui:
        m = json.loads(l)
        if m.get("tone") == "ask": print("   asked:", m["text"]); c.ui_send({"t": "text", "text": "yes" if ok else "no"}); return
for ok, want in [(False, "deep ok"), (True, "deleted")]:
    t = threading.Thread(target=answer, args=(ok,)); t.start(); check(f"delete, user says {ok}", [C("Delete")], want, ok=ok); t.join()
t = threading.Thread(target=answer, args=(True,)); t.start(); check("sending a message asks", [{"do": "type", "on": "type a message", "text": "hi", "enter": True}], "sent=hi"); t.join()
check("page load between", [C("Next page"), C("Subscribe")], "sub"); check("back", [{"do": "back"}, C("Subscribe")], "sub")
check("wait text", [{"do": "wait", "text": "fixture"}]); check("open bad", [{"do": "open", "on": "no such thing at all"}], ok=False)
# Stop cancels a waiting action at once.
f = c.connect("ctl"); f.write(json.dumps({"t": "act", "actions": [C("never there", ms=20000)]}) + "\n"); f.flush(); time.sleep(.2); t0 = time.perf_counter()
c.ask({"t": "stop"}); r = json.loads(f.readline()); dt = (time.perf_counter() - t0) * 1000; good = "stopped" in r["r"] and dt < 50; fails += not good; print("ok  " if good else "FAIL", f"stop took {dt:.1f} ms:", r["r"])
v = [c.act(C("Subscribe"))[0]["ms"] for _ in range(60)]; print(f"click by name x60: p50 {pct(v,.5)} p95 {pct(v,.95)} ms")
v = [c.look()["ms"] for _ in range(40)]; print(f"look x40: p50 {pct(v,.5)} p95 {pct(v,.95)} ms")
v = [c.act({"do": "type", "on": "your name", "text": "hello there"})[0]["ms"] for _ in range(40)]; print(f"type x40: p50 {pct(v,.5)} p95 {pct(v,.95)} ms")
c.close(); print("FAILED" if fails else "ALL PASSED", fails); sys.exit(bool(fails))
