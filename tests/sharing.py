"""GNOME's "Stop Screen Sharing" button: not lit up for us, still there for others, and pressing it doesn't leave us with dead hands.
The user's hand on the mouse never makes us wait: we have a pointer of our own, as far as apps can tell. sharing.py        no AI needed"""
from lib import *
import threading
from PIL import Image
sys.path.insert(0, str(REPO / "ui/tests"))
from desktop import Desktop
page = pathlib.Path(os.environ["XDG_RUNTIME_DIR"], "s.html")
page.write_text("<title>n0</title><body style='margin:0;height:100vh;user-select:none' onmousedown=\"document.title='n'+(globalThis.n=(globalThis.n||0)+1)\"><h1>Page</h1>")
fails = 0; shots = REPO / "tests/shots"; shots.mkdir(exist_ok=True)
def check(n, good, *x): global fails; fails += not good; print("ok  " if good else "FAIL", n, *x, flush=True)
def lit(c, name):
    """Where the orange button is, if it is there."""
    p = shots / f"sharing-{name}.jpg"; c.ask({"t": "shot", "path": str(p)}); im = Image.open(p).convert("RGB").crop((900, 0, 1280, 32))
    at = [i % 380 for i, (r, g, b) in enumerate(im.getdata()) if r > 200 and 80 < g < 170 and b < 90]; return 900 + sum(at) // len(at) if len(at) > 60 else None
def hits(c): return int(c.look()["r"].split()[0].lstrip("n") or 0)
def start(): c = Core("--no-model", "--no-voice", url=page.as_uri()); time.sleep(2.5); return c
c = start(); check("our own session doesn't light up the top bar", lit(c, "ours") is None)
c.act({"do": "click", "on": "600,500"}); time.sleep(.3); check("a click lands", hits(c) == 1, hits(c))
d = Desktop(); d.pump(1); at = lit(c, "other"); check("somebody else's still does", at is not None, at)
if at: c.act({"do": "click", "on": f"{at},16"}); end = time.time() + 12; gone = False
while at and not gone and time.time() < end: time.sleep(.4); gone = lit(c, "pressed") is None
if at: check("pressing it ends theirs", gone)
c.act({"do": "click", "on": "600,500"}); time.sleep(.3); n = hits(c); check("and not ours", n >= 2, n)
d = Desktop(); d.pump(1); n = hits(c); got = []
h = threading.Thread(target=lambda: got.extend(c.act(*[{"do": "drag", "on": "300,500", "to": "700,500"}] * 30))); t = time.time(); h.start(); d.pump(.5)
for i in range(12): d.move(400 + 9 * i, 400); d.pump(.02)
h.join(30); took = time.time() - t; time.sleep(.5)
check("the user can use the mouse meanwhile: presses don't need it", sum(g["ok"] for g in got) == 30 and hits(c) - n >= 30 and took < 12, f"{sum(g['ok'] for g in got)} of 30 in {took:.1f} s, {hits(c) - n} reached the page")
def pause(hand):
    """The longest time between two moves of the pointer by a program, in ms."""
    out = []; h = threading.Thread(target=lambda: out.append(c.ask({"t": "go", "code": "let at = Date.now(), long = 0; for (let i = 0; i < 40; i++) { hover(`${300 + i * 5},500`); wait(20); const t = Date.now(); if (i) long = Math.max(long, t - at); at = t } log(`longest ${long} ms`)"})[0]["r"])); h.start(); d.pump(.5)
    for i in range(12 if hand else 0): d.move(400 + 9 * i, 400); d.pump(.02)
    h.join(30); return int(out[0].split("longest ")[1].split()[0])
pause(False); alone, both = pause(False), pause(True); check("nor does pointing at things wait for a hand on the mouse", max(alone, both) < 1200, f"longest pause {alone} ms, {both} ms with the hand")
c.close(); time.sleep(.5)
subprocess.run(["gsettings", "set", "org.gnome.shell", "enabled-extensions", "[]"]); time.sleep(1)
c = start(); at = lit(c, "without"); check("without the extension it is lit", at is not None, at)
if at: c.act({"do": "click", "on": f"{at},16"}); time.sleep(1)
n = hits(c); r = c.act({"do": "click", "on": "600,500"}); time.sleep(.5); check("after it was pressed, the next click still lands", hits(c) == n + 1, r)
c.act({"do": "click", "on": "600,600"}); time.sleep(.3); check("and the one after", hits(c) == n + 2); check("and the screen is still seen", lit(c, "after") is not None)
c.close(); print("FAILED" if fails else "ALL PASSED", fails); sys.exit(bool(fails))
