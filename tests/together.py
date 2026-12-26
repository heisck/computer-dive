"""The whole thing at once: core, model, bead, ink and shell extension, looked at from outside. together.py [model]
Screenshots go to tests/shots/."""
import threading
from lib import *
sys.path.insert(0, str(REPO / "ui/tests"))
from desktop import Desktop
page = pathlib.Path(os.environ["XDG_RUNTIME_DIR"], "under.html"); page.write_text("<title>none</title><body style='margin:0;height:100vh' onclick=\"if (event.screenX > 20) document.title='hit'+(globalThis.n=(globalThis.n||0)+1)\"><h1>Under</h1><p>Some page the user is reading.</p>")
prefs = pathlib.Path(os.environ["XDG_CONFIG_HOME"], "computer-dive/ui.json"); prefs.parent.mkdir(parents=True, exist_ok=True); prefs.write_text('{"v": "bottom", "h": "right"}')   # over the page, not the tab bar
c = Core("--model", sys.argv[1] if len(sys.argv) > 1 else "sonnet", "--no-voice", url=page.as_uri()); print(c.ready); fails = 0
d = Desktop(); d.pump(2); d.hide_overview(); d.pump(1); shots = REPO / "tests/shots"
def check(n, good, note=""): global fails; fails += not good; print("ok  " if good else "FAIL", n, note, flush=True)
seen = []; watch = c.connect("ctl"); watch.write('{"t":"watch"}\n'); watch.flush()
threading.Thread(target=lambda: [seen.append((time.time(), json.loads(l))) for l in watch], daemon=True).start()
ui = []; threading.Thread(target=lambda: [ui.append((time.time(), json.loads(l))) for l in c.ui], daemon=True).start()
v = c.connect("voice"); utt = 0
def busy(): return c.ask({"t": "busy"})[0]["busy"]
def tell(text, wait=25, during=None):
    global utt; utt += 1; words = []
    for x in text.split(): d.pump(.25); words.append(x); v.write(json.dumps({"t": "partial", "utt": utt, "text": " ".join(words)}) + "\n"); v.flush()
    t = time.time(); v.write(json.dumps({"t": "clause", "utt": utt, "seq": 0, "text": text, "final": True}) + "\n"); v.flush(); d.pump(.3)
    while time.time() - t < wait and (time.time() - t < 1.5 or busy()):
        if during and during(t): break
        d.pump(.04)
    return t
d.shot(shots / "1-ready.png")
r = c.act({"do": "click", "on": "1190,768"}); d.pump(.4)
check("a click aimed under the bead reaches the page", c.look()["r"].startswith("hit"), c.look()["r"].splitlines()[0]); d.shot(shots / "2-through.png")
c.act({"do": "click", "on": "1191,769"}); d.pump(.4)
check("so does the next one, from there", c.look()["r"].startswith("hit2"), c.look()["r"].splitlines()[0])
t = tell("let's play tic tac toe draw the board on my screen I'm zero and I start"); d.pump(.5); d.shot(shots / "3-board.png")
t = tell("zero in the top left corner"); d.pump(.5); d.shot(shots / "4-move.png")
end = time.time() + 15
while sum(m["t"] == "draw" for _, m in ui) < 3 and time.time() < end: d.pump(.1)  # a busy computer is still at it
ink = [m for _, m in ui if m["t"] == "draw"]; check("board and both marks are drawn", len(ink) >= 3, len(ink))
grew = []
def film(t):
    parts = [at for at, m in ui if at > t and m["t"] == "say_delta"]
    if parts and len(grew) < 3 and time.time() - parts[0] > .15 * (len(grew) + 1): d.shot(shots / f"5-answer-{len(grew)}.png"); grew.append(1)
t = tell("wipe that off and explain in four sentences how a sailing boat can go against the wind", during=film); d.pump(1); d.shot(shots / "6-answer.png")
parts = [(round(1000 * (at - t)), m["text"]) for at, m in ui if at > t and m["t"] == "say_delta"]; check("the answer is streamed", len(parts) > 3, f"first {parts[0][0] if parts else None} ms, last {parts[-1][0] if parts else None} ms, {len(parts)} pieces at {[p[0] for p in parts]}")
if len(parts) <= 3: [print("   ", round(1000 * (at - t)), json.dumps(m)[:200]) for at, m in seen if at > t - 6]
check("the drawing is gone", any(m["t"] == "erase" for at, m in ui if at > t))
def grab(t):
    if busy() and time.time() - t > 1.2:
        for i in range(12): d.move(400 + 9 * i, 400); d.pump(.02)
        return True
n = len(seen); t = tell("open wikipedia and read me the whole history of ghana article by article one after the other", during=grab); d.pump(.6)
check("moving the mouse leaves browser work alone", busy())
d.key(0xff1b); t = time.time()
while busy() and time.time() - t < 3: d.pump(.02)
check("Esc stops it", not busy(), f"after {(time.time() - t) * 1000:.0f} ms"); d.shot(shots / "7-stopped.png")
got = []; h = threading.Thread(target=lambda: got.extend(c.act(*[{"do": "drag", "on": "300,500", "to": "700,500"}] * 30))); t = time.time(); h.start()
d.pump(.35);
for i in range(12): d.move(400 + 9 * i, 400); d.pump(.02)
h.join(20); check("moving the mouse while it drags doesn't stop it", sum(g["ok"] for g in got) == 30, f"{sum(g['ok'] for g in got)} of 30 in {time.time() - t:.1f} s")
c.close(); print("FAILED" if fails else "ALL PASSED", fails); sys.exit(bool(fails))
