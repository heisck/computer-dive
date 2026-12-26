"""Where the words go, on a real (private) screen: over nothing, where the model wants them, out of the way of what comes up, and one after the
other so that each can be read. The screen is photographed before and after. place.py        no AI needed"""
from lib import *
import threading, io
from PIL import Image
page = pathlib.Path(os.environ["XDG_RUNTIME_DIR"], "place.html")
WORDS = " ".join(["The library opens at nine and closes late on Thursdays, except in the week before the festival."] * 120)
page.write_text(f"""<title>place</title><body style="margin:0;height:100vh;overflow:hidden;font:15px sans-serif;background:#fff">
<div id=t style="position:absolute;left:0;top:0;width:62%;height:100%;overflow:hidden">{WORDS}</div>
<button style="position:absolute;right:120px;bottom:90px">Save it</button>
""")
FILL = lambda left, width: f"page((l, w) => {{ const s = document.getElementById('t').style; s.left = l; s.width = w; }}, '{left}', '{width}')"
prefs = pathlib.Path(os.environ["XDG_CONFIG_HOME"], "computer-dive/ui.json"); prefs.parent.mkdir(parents=True, exist_ok=True); prefs.write_text('{"v": "top", "h": "right"}')
c = Core("--no-model", "--no-voice", url=page.as_uri()); print(c.ready); fails = 0; t0 = time.time()
ui = []; threading.Thread(target=lambda: [ui.append((time.time(), json.loads(l))) for l in c.ui], daemon=True).start()
shots = REPO / "tests/shots"; shots.mkdir(exist_ok=True)
def check(n, good, *x): global fails; fails += not good; print("ok  " if good else "FAIL", n, *x, flush=True)
def go(code): return c.ask({"t": "go", "code": code})[0]["r"]
def shot(name): p = shots / f"place-{name}.jpg"; c.ask({"t": "shot", "path": str(p)}); return Image.open(p).convert("L")
def said(): return [(at, m) for at, m in ui if m["t"] in ("say", "say_move")]
def busy(im, r):
    """How much of the area has something in it, by the contrast in blocks of 8 pixels."""
    x, y, w, h = map(int, r); im = im.crop((x, y, x + w, y + h)); n = b = 0
    for j in range(0, h - 7, 8):
        for i in range(0, w - 7, 8): lo, hi = im.crop((i, j, i + 8, j + 8)).getextrema(); n += 1; b += hi - lo > 40
    return b / max(1, n)
def changed(a, b):
    """The box around what is new on the screen, without the bead's corner and the bars of the desktop and the browser (its icons come late)."""
    from PIL import ImageChops
    d = ImageChops.difference(a, b).point(lambda v: 255 if v > 60 else 0); d.paste(0, (d.width - 140, 0, d.width, 130)); d.paste(0, (0, 0, d.width, 120)); return d.getbbox()
def until(true, most=20):
    end = time.time() + most
    while not true() and time.time() < end: time.sleep(.2)
def settled(name, but=None, gone=None):
    """The screen once it stands still: what is being written is all there (and differs from `but`), what was wiped is gone (as in `gone`).
    Waited for on the screen itself, as a busy computer takes its time."""
    end = time.time() + 25; last = shot(name)
    while time.time() < end:
        time.sleep(.7); now = shot(name)
        if changed(last, now) is None and (but is None or changed(but, now) is not None) and (gone is None or changed(gone, now) is None): break
        last = now
    return now
def wipe():
    """As the user says it: the work's own erase() leaves words they haven't read."""
    c.say("clear the screen"); settled("wiped", gone=clean)
def tell(name, code):
    wipe(); before = clean; n = len(said()); r = go(code); after = settled(name, but=before); m = [m for _, m in said()[n:]]
    box = changed(before, after); return before, box, m, r
time.sleep(4); go("wait(300)"); clean = settled("clean"); LONG = "The library opens at nine, closes late on Thursdays, and is shut all through the week before the festival."
b, box, m, r = tell("short", "say('Opens at nine.')"); check("a short answer covers nothing", box and busy(b, (box[0], box[1], box[2] - box[0], box[3] - box[1])) < .02, box, m)
wipe(); go(f"say({LONG!r})"); first = settled("first", but=clean); box = changed(clean, first); t = time.time(); go("say('And another.')"); t = time.time() - t; time.sleep(1.2); held = shot("held"); after = settled("read", but=first)
check("the next one waits on the screen until the first is read, not the work", t < 1 and changed(first, held) is None and changed(first, after) is not None, f"said in {t:.2f} s", changed(first, held))
check("a long one covers nothing", box and box[0] > 780 and box[3] - box[1] < 200, box)
wipe(); rooms = go("log(room())"); check("free areas are listed", '"w"' in rooms and any(x["x"] >= 780 and x["h"] > 300 for x in json.loads(rooms[rooms.index("["):rooms.index("]") + 1])), rooms[:300])
b, box, m, r = tell("corner", "say('Down here.', {at: 'bottom right'})"); check("at a corner", box and box[2] > 1200 and box[3] > 740 and busy(b, (box[0], box[1], box[2] - box[0], box[3] - box[1])) < .02, box, m)
b, box, m, r = tell("beside", "say('Press this.', {at: 'Save it'})"); check("beside a control, not on it", box and box[0] > 900 and box[1] > 560 and busy(b, (box[0], box[1], box[2] - box[0], box[3] - box[1])) < .02, box, m)
b, box, m, r = tell("over", "say('Not over the text.', {at: '200,400'})"); check("a place that is taken: the nearest free one", box and box[0] > 780 and abs(box[1] - 400) < 60, box, m)
before = shot("over-again"); n = len(said()); go(FILL("38%", "62%")); until(lambda: len(said()) > n); after = settled("came-up", but=before); m = [m for _, m in said()[n:]]
check("what comes up under it only gives it a bubble: the words stay", [x for x in m if "at" in x] == [] and [x.get("plain") for x in m] == [False] and box and before.crop(box).getextrema()[0] < 120 and after.crop(box).getextrema()[0] < 120, m)
c.say("clear the screen"); time.sleep(1); clean = settled("clean-moved")
b, box, m, r = tell("nowhere", "say('x', {at: 'no such thing'})"); check("an unknown place is said, and the words still come", "there is no" in r and bool(m), r[:200])
wipe(); go(FILL("0", "100%")); clean = settled("full-page", but=clean); b, box, m, r = tell("full", "say('Nowhere is free.')"); check("a full screen: shown all the same, in a bubble", bool(m) and m[-1].get("plain") is False, m)
wipe(); clean = settled("clean")
RED = "I am writing right across your whole screen in big red letters, over everything."
b, box, m, r = tell("across", f"say({RED!r}, {{color: '#ff2222', size: 'large', box: false, at: [60, 420, 1160, 120]}})"); check("a box is meant: there and that wide, without a bubble", bool(m) and m[-1]["at"] == [60, 420, 1160] and m[-1].get("bare") is True and m[-1]["size"] == 30 and box and box[2] - box[0] > 560 and box[3] - box[1] < 80, box, m)
b, box, m, r = tell("fill", f"say({{color: 'gold', size: 'fill', font: 'serif', box: false, at: [60, 420, 1160, 200]}}, {RED!r})"); check("letters as large as the box takes", bool(m) and m[-1]["size"] > 40 and box and box[3] - box[1] > 100 and box[3] < 630, box, m)
b, box, m, r = tell("lines", "say('Testing how my words appear\\non your screen while I type them.', {color: '#ff5555'})"); check("its own lines stay whole", bool(m) and m[-1]["at"][2] > 300 and box and box[3] - box[1] < 80, box, m)
wipe(); clean = settled("clean"); r = go("draw({k: 'text', text: 'Written in the corner', at: 'bottom right', size: 'large', font: 'serif'})"); box = changed(clean, settled("drawn-at", but=clean))
check("drawn text goes where `at` says, and stays on the screen", box and box[0] > 0.62 * clean.width and box[1] > 0.7 * clean.height and box[2] < clean.width, box, r[:200]); go("erase()")
r = go("draw([{k: 'text', text: 'Drawn in serif', x: 80, y: 560, size: 44, font: 'serif'}, {k: 'text', text: 'and in mono', x: 80, y: 630, size: 'large', font: 'mono', color: 'red'}, {k: 'text', text: 'and by hand', x: 520, y: 560, size: 44}])"); settled("fonts")
c.close(); print(f"{time.time() - t0:.0f} s", "FAILED" if fails else "ALL PASSED", fails); sys.exit(bool(fails))
