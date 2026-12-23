"""The user's own pointer while Dive clicks, scrolls, points and drags: it never leaves its place or changes its picture, and keeps all of the user's
motion. Watched frame by frame, with the pointer in the picture. No model: DIVE_SHOW_POINTER=1 scripts/headless.sh python3 tests/pointer.py"""
import threading
from lib import *
assert os.environ.get("DIVE_SHOW_POINTER"), "set DIVE_SHOW_POINTER=1, or what stands in for the pointer is left out of the pictures"
sys.path.insert(0, str(REPO / "ui/tests"))
import desktop
from gi.repository import GLib
bad = 0; out = []
def check(name, ok, said=""):
    global bad; bad += not ok; print("ok  " if ok else "FAIL", name, "|", str(said)[:300], flush=True)
APP = '''
import gi; gi.require_version("Gtk", "4.0")
from gi.repository import Gtk
def say(*a): print(*a, flush=True)
def go(app):
    w = Gtk.ApplicationWindow(application=app, title="Under"); b = Gtk.Box(orientation=1); w.set_child(b)
    b.append(Gtk.Label(height_request=250)); t = Gtk.TextView(vexpand=True); b.append(t)
    c = Gtk.GestureClick(propagation_phase=1); c.connect("pressed", lambda g, n, x, y: say("press")); t.add_controller(c)
    s = Gtk.EventControllerScroll(flags=1); s.connect("scroll", lambda g, x, y: say("scroll", y)); t.add_controller(s)
    m = Gtk.EventControllerMotion(); m.connect("enter", lambda *_: say("enter")); m.connect("leave", lambda *_: say("leave")); t.add_controller(m)
    d = Gtk.GestureDrag(propagation_phase=1); d.connect("drag-end", lambda g, x, y: say("dragged", round(x))); t.add_controller(d)
    w.maximize(); w.present()
a = Gtk.Application(); a.connect("activate", go); a.run()
'''
p = subprocess.Popen(["/usr/bin/python3", "-u", "-c", APP], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
threading.Thread(target=lambda: [out.append(l.strip()) for l in p.stdout], daemon=True).start()
c = Core("--no-model", "--no-ui", "--no-voice"); time.sleep(1); c.act({"do": "window", "op": "raise", "on": "Under"})
# The user: a mouse of their own, and eyes that see the pointer too.
call = desktop.Desktop._call
def seeing(self, name, path, iface, method, args=None):
    if method == "RecordMonitor": args = GLib.Variant("(sa{sv})", (args.unpack()[0], {"cursor-mode": GLib.Variant("u", 1)}))
    return call(self, name, path, iface, method, args)
desktop.Desktop._call = seeing; user = desktop.Desktop(); user.pump(.5)
W, H = user.frame[1:3]; k = W / (1536 if os.environ.get("SCALE") else 1280); TEXT = (900, 520); at = lambda q: f"{q[0]:.0f},{q[1]:.0f}"
def push(dx): user._input("NotifyPointerMotionRelative", "(dd)", float(dx), 0.0)
TOP, LOW = int(120 * k), int(230 * k)   # an empty part of the window, which the user's pointer is in
def pointer(frame):
    """Where its picture begins, and the picture itself."""
    data = frame[3]; rows = [data[y * W * 4:(y + 1) * W * 4] for y in range(TOP, LOW)]; ground = rows[0][:4]; plain = ground * W; marked = [i for i, r in enumerate(rows) if r != plain]
    if not marked: return None
    cols = [x for x in range(W) if any(rows[i][x * 4:x * 4 + 4] != ground for i in marked)]
    return cols[0], marked[0], b"".join(rows[i][cols[0] * 4:cols[-1] * 4 + 4] for i in marked)
def during(do, move=0):
    """Does it while the user moves by so many pixels, or keeps still. What was seen of the pointer, and how far it got."""
    user.move(200 * k, 170 * k); user.pump(.1); push(4); user.pump(.5); start = pointer(user.frame); frames = []; user.watchers.append(frames.append); out.clear()
    t = threading.Thread(target=do); t.start(); sent = 0
    while t.is_alive() or sent < move:
        if sent < move: push(4); sent += 4
        user.pump(.008)
    user.pump(.6); user.watchers.clear(); seen = [pointer(f) for f in frames]; end = pointer(user.frame)
    return start, seen, end, sent
def act(*a):
    def go():
        for r in c.act(*a): times.append(r["ms"]); wrong.extend([r["r"]] if not r["ok"] else [])
    return go
times = []; wrong = []; click = {"do": "click", "on": at(TEXT)}
jobs = {"clicks": ([click] * 20, lambda: out.count("press") == 20), "the wheel": ([{"do": "scroll", "by": 1}] * 8, lambda: sum(float(l.split()[1]) for l in out if "scroll" in l) == 64),
        "a drag": ([{"do": "drag", "on": at(TEXT), "to": "700,520"}] * 3, lambda: out.count("dragged -200") == 3), "pointing": ([{"do": "hover", "on": at(TEXT)}], lambda: "enter" in out and "leave" not in out)}
c.act(click); user.pump(.3)
for name, (acts, came) in jobs.items():
    start, seen, end, _ = during(act(*acts)); odd = [q and q[:2] for q in seen if q != start]
    check(f"{name}: the user's pointer stays, with the same picture", start and not odd and end == start, f"{len(odd)} of {len(seen)} frames differ {odd[:4]}"); check(f"{name}: and it arrived", came() and not wrong, (wrong, out[:6]))
    if name == "pointing":
        push(4); user.pump(.5); q = pointer(user.frame); check("the user moves, and has it back at once", q and q[0] - start[0] in (round(4 * k), int(4 * k)) and "leave" in out, (start[:2], q and q[:2])); continue
    out.clear(); start, seen, end, sent = during(act(*acts), 600); xs = [q[0] for q in seen if q]; lost = seen.count(None); back = [b - a for a, b in zip(xs, xs[1:]) if b < a]
    check(f"{name}, while the user moves: nothing of their motion is lost", end and abs(end[0] - start[0] - sent * k) <= 1 and end[1] == start[1], f"moved {sent * k:.0f}, went {end and end[0] - start[0]}")
    check(f"{name}, while the user moves: it never jumps", not back and not lost and all(q[1:] == start[1:] for q in seen if q), f"{len(back)} steps back, gone in {lost} of {len(seen)} frames, another picture in {sum(q[2] != start[2] for q in seen if q)}")
    check(f"{name}, while the user moves: and it arrived", came() and not wrong, (wrong, out[:6]))
v = sorted(c.act(click)[0]["ms"] for _ in range(60)); print(f"click x60: p50 {pct(v, .5)} p95 {pct(v, .95)} ms")
c.close(); p.terminate(); print("FAILED" if bad else "ALL PASSED", bad); sys.exit(bool(bad))
