#!/usr/bin/env python3
"""The whole way of a request but for the model itself: from the words to the message leaving for it, and from its answer to the first act and the end. One version next
to another, by turns, on the same pages. A stand-in for the CLI (fake-claude.py) answers at once, so nothing goes out and no subscription is used.
OTHER=/path/to/old/dive SCALE=1.25 SIZE=1920x1080 scripts/headless.sh python3 bench/flow.py chrome|firefox ROUNDS [CASE ...]
cold: the first request after the screen has not been looked at for a while; spoken: the same, a second and a half after the first words were heard;
warm: the five after it."""
import sys, pathlib
bench = pathlib.Path(__file__).resolve().parent; how, rounds, *cases = sys.argv[1], int(sys.argv[2]), *sys.argv[3:]
src = (bench / "describe.py").read_text().split('if how == "apps":')[0].replace("__file__", repr(str(bench / "describe.py"))); sys.argv = ["describe.py", "/tmp", how]; exec(src)
import lib
from collections import defaultdict
fake = run / "fake"; fake.mkdir(); (fake / "claude").symlink_to(bench / "fake-claude.py"); log = fake / "log"
ACTS = {"states": ("see to it that nothing here gets lost", "click('Pin')"), "sheet": ("make the figure for May stand out more", "click('Bold')"), "wiki": ("work out what comes after the first part", "scroll('down', 1)")}
(fake / "asks.json").write_text(json.dumps(dict(ACTS.values())))
bins = {"old": pathlib.Path(os.environ["OTHER"]), "new": lib.BIN}; got = defaultdict(list); load = []
assert bins["old"].read_bytes() != bins["new"].read_bytes(), "the same program twice"
def start(which, model):
    global c
    c.close(); lib.BIN = bins[which]
    c = Core(*([] if model else ["--no-model"]), "--no-ui", "--no-voice", env={"DIVE_WEB": "", "HOME": str(home), "MOZ_ENABLE_WAYLAND": "1", "DIVE_LEARN": "off", "FAKE_CLAUDE": str(fake), "PATH": f"{fake}:{os.environ['PATH']}"})
for case in cases or list(ACTS):
    start("new", False); go(f"open({json.dumps(PAGES[case])})"); settle(2.5, 9); ask, _ = ACTS[case]; l = c.look()["r"]; print(case, "is", l.split("\n")[0][:120], len(l), "letters", flush=True)
    for r in range(rounds):
        for which in ("old", "new") if r % 2 == 0 else ("new", "old"):
            start(which, True); time.sleep(1); load.append(float(open("/proc/loadavg").read().split()[0]))
            spoken = r % 4 > 1
            if spoken: f = c.connect("voice"); f.write(json.dumps({"t": "partial", "utt": 1, "text": "see to"}) + "\n"); f.flush(); time.sleep(1.5)
            for k in range(6):
                log.write_text(""); t = time.monotonic(); end = c.say(ask, limit=30)[-1]; lines = [json.loads(l) for l in log.read_text().splitlines()]
                sent = next((l for l in lines if l["sent"] == "ask"), None); steps = [l for l in lines if l["sent"] == "step"]
                if not sent or end.get("first_act_ms") is None: got[case, which, "failed"].append(str(end)[:200]); continue
                before = (sent["at"] - t) * 1e3; key = case, which, ("spoken" if spoken else "cold") if k == 0 else "warm"
                got[key].append((before, end["first_act_ms"], end["done_ms"], sent["letters"], sent["picture"] * 3 // 4 / 1024, steps[-1]["whole"] / 1024)); time.sleep(.3)
                if os.environ.get('EACH'): print(which, k, [round(x) for x in got[key][-1]], f"{time.monotonic() - t:.1f} s", str(end)[:300], flush=True)
    for which in bins:
        for state in ("cold", "spoken", "warm"):
            g = got[case, which, state]
            if g: q = lambda i: f"{pct([x[i] for x in g], .5):.0f} ({pct([x[i] for x in g], .25):.0f}-{pct([x[i] for x in g], .75):.0f})"; print(f"{how} {case:6} {which} {state} n={len(g)}: before sending {q(0)} ms, first act {q(1)} ms, all {q(2)} ms | {q(3)} letters, picture {q(4)} KB, last request {q(5)} KB", flush=True)
        if f := got[case, which, "failed"]: print(f"{case} {which}: {len(f)} FAILED, first: {f[0]}")
print(f"load {min(load)}-{max(load)}"); c.close()
