"""Timed jobs from the program that sets one to the model that gets it: due, missed while we were off, two at once, taken back, and kept over a restart.
The model is stood in for by bench/fake-claude.py. timed.py"""
from lib import *
run = pathlib.Path(os.environ["XDG_RUNTIME_DIR"])
fake = run / "fake"; fake.mkdir(); (fake / "claude").symlink_to(REPO / "bench/fake-claude.py"); (fake / "asks.json").write_text("{}"); log = fake / "log"
kept = run / "timed-data"; book = kept / "computer-dive/timed.json"
env = {"FAKE_CLAUDE": str(fake), "PATH": f"{fake}:{os.environ['PATH']}", "XDG_DATA_HOME": str(kept), "DIVE_LEARN": "off"}
bad = 0
def check(name, ok, *more):
    global bad
    bad += not ok; print("ok  " if ok else "FAIL", name, "" if ok else " ".join(str(m) for m in more)[:700], flush=True)
def start(): return Core("--no-ui", "--no-voice", env=env)
def go(code): return c.ask({"t": "go", "code": code}, limit=30)[0]["r"]
def told(): return [json.loads(l)["last"] for l in log.read_text().splitlines() if '"sent": "ask"' in l and "timed jobs." in l] if log.exists() else []
def wait_told(n, within=20):
    end = time.time() + within
    while time.time() < end and len(told()) < n: time.sleep(.2)
    return told()
c = start()
r = go('later("in 4 s", "drink water"); later("+4s", "stretch"); later("in 2 h", "never"); log(later())'); check("set and listed", "#1" in r and "drink water" in r and "#3" in r, r)
r = go('unplan(3); log(later())'); check("taken back", "taken back: never" in r and r.count("never") == 1, r)
m = wait_told(1); check("two that are due at once come in one, as not just said", len(m) == 1 and "drink water" in m[0] and "stretch" in m[0] and m[0].count("Due now") == 2 and "Not said by them just now" in m[0], m)
time.sleep(4); check("and only once", len(told()) == 1 and json.loads(book.read_text())["jobs"] == [], told(), book.read_text())
# Off while its time goes by.
go('later("in 1 h", "send the letter"); later("in 3 h", "the news", {every: "1 h"})'); c.close(); log.unlink()
k = json.loads(book.read_text()); [j.update(at=j["at"] - 4 * 3600) for j in k["jobs"]]; book.write_text(json.dumps(k))
c = start(); m = wait_told(1)
check("one whose time went by while off is asked about, not done", len(m) == 1 and m[0].count("was missed") == 2 and "Don't do it now" in m[0] and "Due now" not in m[0], m)
time.sleep(4); check("told once", len(told()) == 1, told())
r = go("log(later())"); check("the once-only one stays listed as missed, the repeating one goes on", "missed, they were asked" in r and "every 1 h: the news" in r, r)
say = c.say("what time is it", limit=30); last = [json.loads(l)["last"] for l in log.read_text().splitlines() if "what time is it" in l]
check("a request comes with the time and that jobs wait", bool(last) and "(Now " in last[0] and "1 timed job waits" in last[0], last)
c.close(); print("FAILED" if bad else "ALL PASSED", bad); sys.exit(bool(bad))
