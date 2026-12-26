"""What helps with screens that never rest: how a play went comes with its report, a better program takes over between two frames, a thing is followed by its looks,
a picture of what moves says so and is taken at once. No model.   scripts/headless.sh python3 tests/plays.py"""
from lib import *
import re, threading
run = pathlib.Path(os.environ["XDG_RUNTIME_DIR"]); fake = run / "fake"; fake.mkdir(); (fake / "claude").symlink_to(REPO / "bench/fake-claude.py"); G = (REPO / "tests/game.html").as_uri(); fails = 0
def check(ok, *what): global fails; fails += not ok; print("ok  " if ok else "FAIL", *what, flush=True)
BAT = "(s, io) => { const b = s.find('#ffffff', {tol: 40, min: 100}); if (b) io.move(b.cx, s.y + 565) }"
asks = {"lose the ball": "reflex((s, io) => { io.move(s.x + 5, s.y + 565); if (s.t > 16000) io.stop('three gone') }, {seconds: 14}); picture()",
        "watch the figure": "picture()"}
(fake / "asks.json").write_text(json.dumps(asks))
c = Core("--no-ui", "--no-voice", env={"DIVE_LEARN": "off", "FAKE_CLAUDE": str(fake), "PATH": f"{fake}:{os.environ['PATH']}"})
def go(code): t = time.time(); r = c.ask({"t": "go", "code": code}, limit=60)[0]["r"]; go.ms = (time.time() - t) * 1000; return r
page = lambda q: go(f"open('{G}?{q}'); wait(500)")
title = lambda: c.look()["r"].splitlines()[0]
def report(r): return json.JSONDecoder().raw_decode(r[r.index('{"area"'):] if '{"area"' in r else r[r.index("{"):])[0]
from PIL import Image
# How it went, with the report: pictures from before the end, though the end was seconds ago, and what it did.
page("bat"); c.say("lose the ball", limit=60); last = (fake / "last").read_text(); im = Image.open(fake / "picture"); m = re.search(r"at ([\d., ]+) s of it", last)
check(m and "What the program did last: " in last and "move" in last, "how it went is told:", (last.split("below it, ")[-1])[:330]); at = [float(x) for x in m[1].split(",")] if m else [99]
check(len(at) >= 5 and at == sorted(at) and at[-1] < 13.5, "its last pictures are of the last movement, not of the still screen after it", at); check(im.height > im.width * .75, "below the picture that was asked for", im.size)
if os.environ.get("KEEP"): im.convert("RGB").save(os.environ["KEEP"] + "/strip.png")
# A picture of what moves: at once, and it says so.
page("figure"); time.sleep(3); t = time.time(); c.say("watch the figure", limit=30); last = (fake / "last").read_text(); check("moving as it was taken" in last and re.search(r"px/s (left|right|up|down)", last), "a picture says what moves and where to:", last.split("moving as")[-1][:200])
# Another program takes over: the ball isn't lost, what the first kept is there, its key is let go.
page("bat"); r = report(go(f"key('F5'); wait(300); log(reflex((s, io, mem) => {{ mem.n = (mem.n ?? 0) + 1; mem.last = s.t; const b = s.find('#ffffff', {{tol: 40, min: 100}}); if (b) io.move(b.cx, s.y + 565) }}, {{seconds: 60, tell: 4}}))"))
check(r["reason"] == "it plays on" and 3.9 < r["seconds"] < 5 and r["mem"]["n"] > 100, "it reports and plays on:", {k: r[k] for k in ("reason", "seconds", "frames", "mem")}); balls = lambda: re.search(r"balls \d", title())[0]; left = balls(); time.sleep(3); check(balls() == left != "balls 0", "nobody looks and it plays:", title())  # one may be gone before it began
bad = go("reflex('let x = ;', {seconds: 5})"); time.sleep(1.5); check("plays on" in bad and balls() == left, "one that is wrong doesn't end it:", bad[:160].replace("\n", " "))
r2 = report(go("log(reflex((s, io, mem) => { mem.gap ??= s.t - mem.last; mem.second = true; const b = s.find('#ffffff', {tol: 40, min: 100}); if (b) io.move(b.cx, s.y + 565) }, {seconds: 4}))"))
check(r2["mem"]["n"] > r["mem"]["n"] and r2["mem"]["gap"] < 150 and balls() == left, f"the next one goes on with what it kept, {r2['mem'].get('gap', 1e9):.0f} ms between their frames:", title())
page("bat"); go("reflex((s, io) => io.down('left'), {seconds: 60, tell: 1})"); t = time.time(); go("click('500,300')"); check(time.time() - t < 3, f"anything else done with the mouse ends it, {time.time() - t:.1f} s")
go("reflex((s, io, mem) => { mem.n = 1 }, {seconds: 60, tell: 1})"); go("reflex(null)"); r = report(go("log(reflex((s, io, mem) => io.stop(String(mem.n)), {seconds: 3}))")); check(r["reason"] == "undefined", "and so does reflex(null)", r["reason"])
# By its looks, on a ground of the same colours: where it is against where the page says.
page("figure"); r = report(go("""const box = page(() => { const [x, y] = document.title.match(/\\d+/g).map(Number), o = __dive.origin(); return [o[0], o[1]] });
log(reflex((s, io, mem) => { if (!mem.it) { const all = s.moved({min: 30}); const b = all[0]; if (!b || b.w > 90 || b.h > 90) return; mem.seen = (mem.seen ?? 0) + 1; if (mem.seen < 3) return;
  const g = [Math.max(s.x, b.x - 4), Math.max(s.y, b.y - 4), b.w + 8, b.h + 8]; mem.it = s.cut(g); mem.w = g; return }
  const f = s.find(mem.it, {min: 55}); mem.all = (mem.all ?? 0) + 1; if (f) { mem.got = (mem.got ?? 0) + 1; if (mem.x !== undefined && Math.hypot(f.x - mem.x, f.y - mem.y) > 80) mem.jumps = (mem.jumps ?? 0) + 1; mem.x = f.x; mem.y = f.y } }, {seconds: 6}))"""))
k = r.get("mem") or {}; check(k.get("got", 0) > .9 * k.get("all", 1e9) and k.get("jumps", 0) == 0, f"a thing is followed by its looks: seen in {k.get('got')} of {k.get('all')} frames, the program took {r['script_ms_p50']} ms (p95 {r['script_ms_p95']})")
c.close(); print("FAILED" if fails else "ALL PASSED", fails); sys.exit(bool(fails))
