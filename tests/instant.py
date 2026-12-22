"""Requests that need no model, timed from the request reaching the core. Uses the network for the last two."""
from lib import *
c = Core("--no-model", "--no-ui", "--no-voice", url=FIXTURE); print(c.ready); fails = 0; first = []
def say(t, want):
    global fails
    r = c.say(t)[-1]; time.sleep(.05); p = c.look()["r"]; good = r["t"] == "instant" and want in p; fails += not good; first.append(r.get("first_act_ms", 9999))
    print("ok  " if good else "FAIL", f'{t!r}: started {r.get("first_act_ms")} done {r.get("done_ms")} ms ({r.get("how")})', r.get("did"), "" if good else p[:300])
for _ in range(5):
    say("click subscribe", "- sub"); say("okay can you tap the close dialog button please", "- closed"); say("scroll down", "[screen 1.8"); say("scroll to the top", "Dive fixture")
say("click subscribe and scroll down", "[screen 1.8"); say("scroll to the top and press the subscribe button", "- sub")
say("take a screenshot", "fixture"); shots = list(pathlib.Path(os.environ["XDG_PICTURES_DIR"], "Screenshots").glob("*.jpg")); fails += len(shots) != 1; print("   saved", [(s.name, s.stat().st_size) for s in shots])
say("open a new tab and open wikipedia", "Wikipedia"); say("close this tab", "fixture")
say("open wikipedia and search for lake volta", "olta"); say("open youtube, search for lofi beats and play the first video", "youtube.com/watch")
print(f"started: p50 {pct(first,.5)} p95 {pct(first,.95)} ms"); c.close(); print("FAILED" if fails else "ALL PASSED", fails); sys.exit(bool(fails))
