"""What helps with screens that never rest: how a play went comes with its report, a better program takes over between two frames, a thing is followed by its looks,
a picture of what moves says so and is taken at once. No model.   scripts/headless.sh python3 tests/plays.py"""
from lib import *
import re, threading
run = pathlib.Path(os.environ["XDG_RUNTIME_DIR"]); fake = run / "fake"; fake.mkdir(); (fake / "claude").symlink_to(REPO / "bench/fake-claude.py"); G = (REPO / "tests/game.html").as_uri(); fails = 0
def check(ok, *what): global fails; fails += not ok; print("ok  " if ok else "FAIL", *what, flush=True)
BAT = "(s, io) => { const b = s.find('#ffffff', {tol: 40, min: 100}); if (b) io.move(b.cx, s.y + 565) }"
asks = {"lose the ball": "reflex((s, io, mem) => { const b = s.find('#ffffff', {tol: 40, min: 100}); if (b && b.cx !== mem.x) { mem.x = b.cx; mem.at = s.t } io.move(s.x + 5, s.y + 565); if (s.t - (mem.at || 0) > 3000) io.stop('three gone') }, {seconds: 40}); picture()",
        "leave it to it": f"reflex({BAT}, {{seconds: 7, tell: 1}})", "watch the figure": "picture()"}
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
check(len(at) >= 5 and at == sorted(at) and at[-1] < float(re.search(r"did last: ([\d.]+)", last)[1]) - 2, "its last pictures are of the last movement, not of the still screen after it", at); check(im.height > im.width * .75, "below the picture that was asked for", im.size)
if os.environ.get("KEEP"): im.convert("RGB").save(os.environ["KEEP"] + "/strip.png")
# A picture of what moves: at once, and it says so.
# Two frames are needed for that, and a very busy computer may have none for 400 ms: then the picture goes without. So two of three.
page("figure"); time.sleep(6); told = []
for _ in range(3): c.say("watch the figure", limit=30); last = (fake / "last").read_text(); told.append(bool("moving as it was taken" in last and re.search(r"px/s (left|right|up|down)", last)))
check(sum(told) >= 2, "a picture says what moves and where to:", told, repr(last[-260:]))
# Left to its program, it plays on after the model's turn, and the model hears how it ended.
page("bat"); (fake / "log").write_text(""); t = time.time(); c.say("leave it to it", limit=60); took = time.time() - t; last = (fake / "last").read_text(); check(6 < took < 14 and "(Your reflex program has ended.)" in last and '"reason":"time is up"' in last and "how the play went" in last, f"it plays on after `-` and its end is told, {took:.1f} s:", repr(last[:200]))
# Another program takes over: the ball isn't lost, what the first kept is there, its key is let go.
page("bat"); r = report(go(f"key('F5'); wait(300); log(reflex((s, io, mem) => {{ mem.n = (mem.n ?? 0) + 1; mem.last = s.t; const b = s.find('#ffffff', {{tol: 40, min: 100}}); if (b) io.move(b.cx, s.y + 565) }}, {{seconds: 60, tell: 4}}))"))
check(r["reason"] == "it plays on" and 3.9 < r["seconds"] < 5 and r["mem"]["n"] > 40, "it reports and plays on:", {k: r[k] for k in ("reason", "seconds", "frames", "mem")}); time.sleep(2)
bad = go("reflex('let x = ;', {seconds: 5})"); check("plays on" in bad, "one that is wrong is told, and doesn't end it:", bad[:160].replace("\n", " ")); time.sleep(1)
r2 = report(go("log(reflex((s, io, mem) => { mem.gap ??= s.t - mem.last; const b = s.find('#ffffff', {tol: 40, min: 100}); if (b) io.move(b.cx, s.y + 565) }, {seconds: 3}))"))
check(r2["mem"]["n"] > r["mem"]["n"] + 40 and r2["mem"]["gap"] < 200, f"nobody looks and it plays: {r['mem']['n']} frames, then {r2['mem']['n']}; the next one goes on with what it kept, {r2['mem'].get('gap', 1e9):.0f} ms between their frames:", title())
page("bat"); go("reflex((s, io) => io.down('left'), {seconds: 60, tell: 1})"); t = time.time(); go("click('500,300')"); check(time.time() - t < 3, f"anything else done with the mouse ends it, {time.time() - t:.1f} s")
go("reflex((s, io, mem) => { mem.n = 1 }, {seconds: 60, tell: 1})"); go("reflex(null)"); r = report(go("log(reflex((s, io, mem) => io.stop(String(mem.n)), {seconds: 3}))")); check(r["reason"] == "undefined", "and so does reflex(null)", r["reason"])
# A game that is over: it isn't played on for a minute. One that only waits may.
page("jump"); go("reflex((s, io) => { if (s.t % 400 < 20) io.tap('left') }, {seconds: 2})"); t = time.time(); r = report(go("log(reflex((s, io) => { if (s.t % 400 < 20) io.tap('left') }, {seconds: 40}))")); check("nothing has changed" in r["reason"] and "plays on" in r["reason"] and time.time() - t < 20, f"pressing keys for nothing is told after {r['seconds']:.0f} s:", r["reason"], title())
time.sleep(7); r = report(go("log(reflex((s, io) => { io.move(s.x + 300, s.y + 300) }, {seconds: 7}))")); check("nothing has changed" in r.get("before", "") and r["reason"] == "time is up", "and ends it when nobody looks; one that only waits goes on:", r.get("before", "")[:120], r["reason"])
page("jump"); go("key('F5')"); t = time.time(); r = report(go("log(reflex((s, io) => {}, {seconds: 40}))")); check(r["reason"] == "for 5 s nothing has moved any more; it plays on" and time.time() - t < 30, f"nor is a game that is over watched for a minute, {r['seconds']:.0f} s:", r["reason"], title()); go("reflex(null)")
r = report(go("log(reflex((s, io) => { io.log('ball', 1.5, [2], undefined); io.stop('x') }, {seconds: 3}))")); check(r["log"] == ["ball 1.5 [2] undefined"], "all that is logged is told:", r["log"])
# By its looks, on a ground of the same colours: where it is against where the page says.
go(f"open('{G}?figure')"); r = report(go("""log(reflex((s, io, mem) => { mem.it ??= s.cut([s.x + 450, s.y + 270, 42, 40]); const f = s.find(mem.it); mem.all = (mem.all ?? 0) + 1; if (!f) return;
  const x = f.x - s.x, y = f.y - s.y; let off = 1e9; for (let t = 0; t < 10; t += .01) off = Math.min(off, Math.hypot(450 + 400 * Math.sin(t * .9) - x, 270 + 230 * Math.sin(t * 1.3) - y));
  mem.got = (mem.got ?? 0) + 1; mem.far = Math.max(mem.far ?? 0, Math.abs(x - 450)); if (off > 5) (mem.beside ??= []).push([Math.round(x), Math.round(y), f.score]) }, {seconds: 9}))"""))
# Where it was found is measured against the way it takes, however few frames a busy computer shows.
k = r.get("mem") or {}; check(k.get("got", 0) > .9 * k.get("all", 1e9) and k.get("far", 0) > 150 and not k.get("beside"), f"a thing is followed by its looks: seen in {k.get('got')} of {k.get('all')} frames, not on its way: {k.get('beside', [])[:20]}, the program and this check of it took {r['script_ms_p50']} ms (p95 {r['script_ms_p95']})")
c.close(); print("FAILED" if fails else "ALL PASSED", fails); sys.exit(bool(fails))
