"""What it is told while its program runs comes with the picture, so that it needn't look first; and a request the service failed on is asked again by itself, unless something new was said.
bench/fake-claude.py stands in for the model; no AI is used."""
from chain import *
fake = pathlib.Path(os.environ["XDG_RUNTIME_DIR"], "fake"); fake.mkdir(); (fake / "claude").symlink_to(REPO / "bench/fake-claude.py"); log = fake / "log"; log.write_text(""); fails = 0
ASKS = {"failed for a moment": "click('Pin')", "the long one": "run('sleep 6')", "the unlucky one": "FAIL", "the other one": "FAIL", "the costly one": "LIMIT", "the new one": "click('Expand quarterly report')"}
(fake / "asks.json").write_text(json.dumps(ASKS))
def check(ok, *what): global fails; fails += not ok; print("ok  " if ok else "FAIL", *what, flush=True)
def lines(kind): return [m for m in map(json.loads, log.read_text().splitlines()) if m["sent"] == kind]
def steps(): return [m for m in lines("step") if m["whole"] > 10000]   # the lead's own: the listener is sent far less
def until(f, limit=10):
    end = time.time() + limit
    while time.time() < end and not f(): time.sleep(.05)
    return f()
def tell(text): c.ui_send({"t": "text", "text": text})
c = Core("--no-ui", "--no-voice", env={"DIVE_WEB": "", "DIVE_LEARN": "off", "FAKE_CLAUDE": str(fake), "PATH": f"{fake}:{os.environ['PATH']}"})
p = other("chrome-read", (REPO / "tests/pages/states.html").as_uri()); title("Settings of the workshop"); time.sleep(4)
tell("please do the long one of them"); until(lambda: any("long one" in a["last"] for a in lines("ask"))); time.sleep(1); t = time.time(); n = len(steps()); tell("and make sure it is the blue one")
until(lambda: len(steps()) > n, 4); s = steps(); check(len(s) > n and time.time() - t < 3, f"it is told while the program runs: {time.time() - t:.1f} s"); check(any(x["pictures"] for x in s[n:]), "with a picture:", [x["pictures"] for x in s])
time.sleep(.5); tell("and be quick about it")  # it has left its program to it
until(lambda: any("quick about" in a["last"] for a in lines("ask")), 3); a = next((a for a in lines("ask") if "quick about" in a["last"]), {}); check(a.get("picture", 0) > 1000, "and what they say while it leaves its program to it comes with one:", a.get("picture")); time.sleep(7)
again = lambda: [a for a in lines("ask") if "failed for a moment" in a["last"]]
tell("please do the unlucky one"); check(until(again), "a request the service failed on is asked again by itself"); check(again() and "the unlucky one" in again()[0]["last"], "with what they wanted"); time.sleep(4); n = len(again()); check(n == 1, "and once it has worked, not once more:", n)
tell("please do the other one"); time.sleep(1); tell("please do the new one"); time.sleep(5); check(len(again()) == n, "but not when they have said something new:", len(again()) - n)
n = len(again()); tell("please do the costly one"); time.sleep(5); check(len(again()) == n, "nor when a limit is used up:", len(again()) - n)
p.terminate(); c.close(); print("FAILED" if fails else "ALL PASSED", fails); sys.exit(bool(fails))
