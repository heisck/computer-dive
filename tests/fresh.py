"""A long conversation is emptied while nobody asks for anything: what comes next must still know what was asked, see the whole screen and work.
Also a request that comes right when it is being emptied. bench/fake-claude.py stands in for the model; no AI is used."""
from chain import *
fake = pathlib.Path(os.environ["XDG_RUNTIME_DIR"], "fake"); fake.mkdir(); (fake / "claude").symlink_to(REPO / "bench/fake-claude.py"); log = fake / "log"; log.write_text("")
ASKS = {"see to it that nothing here gets lost": "click('Pin')", "see that it is in bold from now on": "click('Expand quarterly report'); done('The report lies open.')", "undo what was done to it, please and thanks": "click('Pin')"}
(fake / "asks.json").write_text(json.dumps(ASKS)); first, second, third = ASKS; fails = 0
def check(ok, *what): global fails; fails += not ok; print("ok  " if ok else "FAIL", *what, flush=True)
def lines(kind): return [m for m in map(json.loads, log.read_text().splitlines()) if m["sent"] == kind]
c = Core("--no-ui", "--no-voice", env={"DIVE_WEB": "", "DIVE_LEARN": "off", "DIVE_FRESH_AT": "1", "FAKE_CLAUDE": str(fake), "PATH": f"{fake}:{os.environ['PATH']}"})
p = other("chrome-read", (REPO / "tests/pages/states.html").as_uri()); title("Settings of the workshop"); time.sleep(4)
def say(text): r = c.say(text, limit=30)[-1]; return r, lines("ask")[-1]
r, a = say(first); whole = len(a["last"]); check(r.get("acts"), "the first request works:", str(r)[:160])
r, a = say(second); check(not lines("clear") and len(a["last"]) < whole / 2, f"what follows at once tells only what is new: {len(a['last'])} letters after {whole}")
end = time.time() + 30
while time.time() < end and not lines("clear"): time.sleep(.05)
check(len(lines("clear")) == 1, "emptied once it is quiet"); time.sleep(1)
r, a = say(third); s = a["last"]
check(first in s and second in s, "it still knows what was asked before"); check("→ The report lies open." in s, "and what a program answered to it"); check("Settings of the workshop" in s and len(s) > whole * .7, f"and is told the whole screen: {len(s)} letters"); check(a["picture"] > 1000, f"with a picture of {a['picture'] // 1024} KB")
check(r.get("acts"), "and works:", str(r)[:160]); steps = lines("step"); check(steps[-1]["pictures"] <= 2, f"without the earlier pictures: {steps[-1]['pictures']}")
# A request right behind the emptying.
n = len(lines("clear")); end = time.time() + 30
while time.time() < end and len(lines("clear")) == n: time.sleep(.002)
t = time.time(); r, a = say(first); check(len(lines("clear")) == n + 1 and r.get("acts") and time.time() - t < 6, f"asked while it is emptied: {time.time() - t:.1f} s |", str(r)[:160]); check("Settings of the workshop" in a["last"], "with the whole screen")
p.terminate(); c.close(); print("ALL PASSED 0" if not fails else f"FAILED {fails}"); sys.exit(bool(fails))
