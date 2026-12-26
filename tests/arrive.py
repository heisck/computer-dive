"""The cursor is where a click lands when it lands, seen on the pixels of the real windows. What the click does (a mark that
changes) and the cursor come through the same eyes, so it is what somebody watching sees:

  scripts/headless.sh python3 tests/arrive.py [clicks]        no AI needed; DIVE_BIN= another build, to compare
"""
from lib import *
import threading, random, sys
sys.path.insert(0, str(REPO / "ui/tests"))
import desktop

APP = r'''
import gi, time
gi.require_version("Gtk", "4.0")
from gi.repository import Gtk
def go(app):
    w = Gtk.ApplicationWindow(application=app, title="Under"); a = Gtk.DrawingArea(); w.set_child(a)
    n = [0]
    a.set_draw_func(lambda _a, c, w, h: (c.set_source_rgb(1, 1, 1), c.paint(), c.set_source_rgb(*[(1, 0, 0), (0, 0, 1)][n[0] % 2]), c.rectangle(w - 60, h - 60, 60, 60), c.fill()))
    q = Gtk.GestureClick(button=0); a.add_controller(q); q.connect("pressed", lambda *_: (n.__setitem__(0, n[0] + 1), a.queue_draw()))
    w.maximize(); w.present()
a = Gtk.Application(); a.connect("activate", go); a.run()
'''
N = int(sys.argv[1]) if len(sys.argv) > 1 else 110
p = subprocess.Popen(["/usr/bin/python3", "-u", "-c", APP], stderr=subprocess.DEVNULL, text=True)
c = Core("--no-model", "--no-voice"); time.sleep(3); c.act({"do": "window", "op": "raise", "on": "Under"})
d = desktop.Desktop(); d.hide_overview(); d.pump(2.5)
W = d.frame[1]; k = W / (1536 if os.environ.get("SCALE") else 1280)

def tip(frame, x, y):
    """Whether the topmost dark pixel near the place is at the place: the arrow's tip is."""
    data, x, y, r = frame[3], int(x * k), int(y * k), int(22 * k)
    for j in range(y - r, y + r):
        row = data[(j * W + x - r) * 4:(j * W + x + r) * 4]
        dark = [i for i in range(2 * r) if row[i * 4] + row[i * 4 + 1] + row[i * 4 + 2] < 240]
        if dark:
            return abs(j - y) <= 5 * k and min(abs(i - r) for i in dark) <= 6 * k
    return False

def body(frame, x, y):
    """Which pixels right under the place are dark."""
    data, x, y = frame[3], int(x * k), int(y * k)
    return [sum(data[(j * W + i) * 4:(j * W + i) * 4 + 3]) < 240 for j in range(y, y + int(16 * k)) for i in range(x - int(8 * k), x + int(12 * k))]

def there(frame, last, x, y):
    """The arrow is there: by its tip, or, where it came from above and its streak still stands over the tip, by its body as in the last picture."""
    if tip(frame, x, y): return True
    now, end = body(frame, x, y), body(last, x, y)
    return sum(end) > 40 and sum(a == b for a, b in zip(now, end)) > .9 * len(end)

def mark(frame):
    """Red or blue, in the corner: it changes when a click has landed."""
    _, w, h, data = frame
    i = ((h - 20) * w + w - 20) * 4
    return data[i] > data[i + 2]

random.seed(3); at, late, took = (600, 400), [], []
for n in range(N):
    at = next(q for q in iter(lambda: (random.randrange(120, 1150), random.randrange(150, 700)), None) if abs(q[0] - at[0]) + abs(q[1] - at[1]) > 160)
    frames, before = [], mark(d.frame)
    d.watchers.append(frames.append)
    t = threading.Thread(target=lambda: took.append(c.act({"do": "click", "on": f"{at[0]},{at[1]}"})[0]["ms"])); t.start()
    while t.is_alive():
        d.pump(.004)
    d.pump(.5); d.watchers.clear(); t.join()
    came = next((f[0] for f in frames if there(f, frames[-1], *at)), None)
    landed = next((f[0] for f in frames if mark(f) != before), None)
    if landed is not None and came is not None:
        late.append((came - landed) * 1000)
    elif n < 3:
        (REPO / "tests/logs").mkdir(exist_ok=True); d.shot(str(REPO / f"tests/logs/arrive-{n}.png"))
c.close(); p.terminate()
q = lambda v, f: sorted(v)[min(len(v) - 1, int(len(v) * f))] if v else float("nan")
good = sum(v <= 34 for v in late) / N
if os.environ.get("ALL"): print("late", [round(v) for v in late]); print("took", took)
print(f"{len(late)}/{N} seen to arrive; after the click p50 {q(late, .5):.0f} p90 {q(late, .9):.0f} p95 {q(late, .95):.0f} ms; within two frames {good:.0%}; a click took p50 {q(took, .5)} p95 {q(took, .95)} ms")
sys.exit(good < .9)
