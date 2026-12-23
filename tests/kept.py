"""A program kept from an earlier job runs at the words it was kept for, without a model; one that no longer fits says where it broke. No AI."""
from lib import *
fails = 0
def check(n, good, *x): global fails; fails += not good; print("ok  " if good else "FAIL", n, *x, flush=True)
data = pathlib.Path(os.environ["XDG_DATA_HOME"], "computer-dive"); data.mkdir(parents=True, exist_ok=True); book = data / "learned.json"
def p(say, code, at="", **o): return {"does": "for the test", "say": say, "at": at, "code": code, **o}
book.write_text(json.dumps({"programs": {
    "name_and_tick": p(["put me down as {who}"], "function name_and_tick(who) { type('Name', who); click('Remember me', {set: true}); wait(() => see('Remember me').some((x) => /checked/.test(x.state))); return `Down as ${who}.`; }", "Dive fixture"),
    "press_gone": p(["press the gone button"], "function press_gone() { click('Subscribe'); click('Gone', {ms: 300}); }", "Dive fixture"),
    "wipe_all": p(["wipe all of it"], "function wipe_all() { click('Delete'); }", "Dive fixture"),
    "far_away": p(["water the plants"], "function far_away() { click('Water'); }", "Garden app")}}))
c = Core("--no-model", "--no-ui", "--no-voice", url=FIXTURE); print(c.ready)
def kept(): return json.loads(book.read_text())["programs"]
r = c.say("Please put me down as Ama Serwaa.")[-1]; full = c.look()["r"]
check("runs with what was said", r.get("how") == "kept" and "Ama Serwaa" in full and "(checked" in full, r.get("ran"), r.get("done_ms"), "ms", "" if r.get("how") == "kept" else r)
check("and is counted", kept()["name_and_tick"].get("worked") == 1, kept()["name_and_tick"])
r = c.say("press the gone button")[-1]; check("a step that fails ends it", r.get("how") != "kept" and kept()["press_gone"].get("failed") == 1, r)
r = c.say("press the gone button")[-1]; check("and it isn't tried like that again", kept()["press_gone"].get("failed") == 1)
for t, n in [("wipe all of it", "wipe_all"), ("water the plants", "far_away")]:
    r = c.say(t)[-1]; check(f"not without the model: {t}", r.get("how") != "kept" and not kept()[n].get("used"), r)
c.close(); print("FAILED" if fails else "ALL PASSED", fails); sys.exit(bool(fails))
