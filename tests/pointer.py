"""The user's own pointer while Dive clicks, scrolls, points and drags: it never leaves its place or changes its picture, and keeps all of the user's
motion. Watched frame by frame, with the pointer in the picture. No model: DIVE_SHOW_POINTER=1 scripts/headless.sh python3 tests/pointer.py"""
import signal, threading
from lib import *
assert os.environ.get("DIVE_SHOW_POINTER"), "set DIVE_SHOW_POINTER=1, or what stands in for the pointer is left out of the pictures"
sys.path.insert(0, str(REPO / "ui/tests"))
import desktop
from gi.repository import GLib
bad = 0; out = []
def check(name, ok, said=""):
    global bad; bad += not ok; print("ok  " if ok else "FAIL", name, "|", str(said)[:300], flush=True)
APP = '''
import signal
import gi; gi.require_version("Gtk", "4.0")
from gi.repository import GLib, Gtk
slow = []   # told to be slow, after a press it leaves a picture of its own on the pointer for a while, as a busy app does
GLib.unix_signal_add(GLib.PRIORITY_HIGH, signal.SIGUSR1, lambda: (slow.clear() if slow else slow.append(1)) or True)
def say(*a): print(*a, flush=True)
def go(app):
    w = Gtk.ApplicationWindow(application=app, title="Under"); b = Gtk.Box(orientation=1); w.set_child(b)
    top = Gtk.Box(height_request=250); b.append(top)
    q = Gtk.GestureClick(button=0, propagation_phase=1); top.add_controller(q)
    q.connect("pressed", lambda g, n, x, y: say("user", n, g.get_current_button(), round(x), round(y))); q.connect("released", lambda g, n, x, y: say("user up", round(x), round(y)))
    z = Gtk.EventControllerScroll(flags=1); z.connect("scroll", lambda g, x, y: say("user scroll", y)); top.add_controller(z)
    f = Gtk.GestureDrag(); f.connect("drag-end", lambda g, x, y: say("user dragged", round(x))); top.add_controller(f); t = Gtk.TextView(vexpand=True); b.append(t)
    c = Gtk.GestureClick(propagation_phase=1); c.connect("pressed", lambda g, n, x, y: say("press") or slow and (top.set_cursor_from_name("crosshair"), GLib.timeout_add(200, lambda: top.set_cursor_from_name(None)))); t.add_controller(c)
    s = Gtk.EventControllerScroll(flags=1); s.connect("scroll", lambda g, x, y: say("scroll", y)); t.add_controller(s)
    t.get_buffer().set_text("some words of text to select " * 60); t.get_buffer().connect("mark-set", lambda b, i, k: b.get_has_selection() and say("selected"))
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
user.hide_overview(); end = time.time() + 15
while (user.move(200 * k, 170 * k), user.pump(.3), pointer(user.frame) or (0,))[2][0] < 100 and time.time() < end: c.act({"do": "window", "op": "raise", "on": "Under"})
if (pointer(user.frame) or (0,))[0] < 100: user.shot(REPO / "tests/logs/pointer-start.png"); sys.exit("the test's own window did not come up as it should; see tests/logs/pointer-start.png")
# While the user moves, what they do in the moment between our looking and our press is in it: one step of theirs, 4 pixels.
jobs = {"clicks": ([click] * 20, lambda: out.count("press") == 20), "the wheel": ([{"do": "scroll", "by": 1}] * 8, lambda: sum(float(l.split()[1]) for l in out if "scroll" in l) == 64),
        "a drag": ([{"do": "drag", "on": at(TEXT), "to": "700,520"}] * 3, lambda: sum(l.startswith("dragged") and abs(int(l.split()[1]) + 200) <= 4 for l in out) == 3), "pointing": ([{"do": "hover", "on": at(TEXT)}], lambda: "enter" in out and "leave" not in out)}
c.act(click); user.pump(.3)
p.send_signal(signal.SIGUSR1); user.pump(.3)
start, seen, end, _ = during(act(click), 400); odd = sum(q[2] != start[2] for q in seen if q)
check("an app that is slow to put the picture back: the user's pointer keeps theirs", start and seen and not odd and end and end[2] == start[2], f"another picture in {odd} of {len(seen)} frames")
p.send_signal(signal.SIGUSR1)
out.clear()
for name, (acts, came) in jobs.items():
    start, seen, end, _ = during(act(*acts)); odd = [q and q[:2] for q in seen if q != start]
    check(f"{name}: the user's pointer stays, with the same picture", start and not odd and end == start, f"{len(odd)} of {len(seen)} frames differ {odd[:4]}"); check(f"{name}: and it arrived", came() and not wrong, (wrong, [l for l in out if l not in ('enter', 'leave')][:12]))
    if name == "pointing":
        push(4); user.pump(.5); q = pointer(user.frame); check("the user moves, and has it back at once", q and q[0] - start[0] in (round(4 * k), int(4 * k)) and "leave" in out, (start[:2], q and q[:2])); continue
    out.clear(); start, seen, end, sent = during(act(*acts), 600); xs = [q[0] for q in seen if q]; lost = seen.count(None); back = [b - a for a, b in zip(xs, xs[1:]) if b < a]
    check(f"{name}, while the user moves: nothing of their motion is lost", end and abs(end[0] - start[0] - sent * k) <= 1 and end[1] == start[1], f"moved {sent * k:.0f}, went {end and end[0] - start[0]}")
    # One frame with the picture of what lies under Dive's click is left at times (1 in 100 clicks tried, the old build 1 in 12).
    check(f"{name}, while the user moves: it never jumps", not back and not lost and all(q[1] == start[1] for q in seen if q) and sum(q[2] != start[2] for q in seen if q) <= 1, f"{len(back)} steps back, gone in {lost} of {len(seen)} frames, another picture in {sum(q[2] != start[2] for q in seen if q)}")
    check(f"{name}, while the user moves: and it arrived", came() and not wrong, (wrong, [l for l in out if l not in ('enter', 'leave')][:12]))
# While Dive holds a hover, the user's hand does what it likes, without moving first.
def button(down, b=0x110): user._input("NotifyPointerButton", "(ib)", b, down)
def tap(b=0x110): button(True, b); user.pump(.03); button(False, b)
def home(): user.move(200 * k, 170 * k); push(4); user.pump(.4)
def mine(): return [l for l in out if l.startswith("user")]
def theirs(): return [l for l in out if not l.startswith("user") and l not in ("enter", "leave")]
def hovering(): return ([l for l in out if l in ("enter", "leave")] or [None])[-1] == "enter"
hover = {"do": "hover", "on": at(TEXT)}
home(); out.clear(); c.act(hover); user.pump(.2); tap(); user.pump(.15); own = mine()
check("a click of the user's lands at their pointer, once, while Dive points elsewhere", [l.split()[1] for l in own] == ["1", "up", "dragged"] and not theirs(), out)
user.pump(.3); check("and Dive goes on pointing after it", hovering(), out)
x, y = map(int, own[0].split()[3:5]) if own else (0, 0); check("at the very place", abs(x - 204) <= 2, own)
out.clear(); tap(); user.pump(.05); tap(); user.pump(.3); check("a double click", any(l.startswith("user 2") for l in mine()) and not theirs(), out)
out.clear(); tap(0x111); user.pump(.3); check("a right click", any(l.startswith("user 1 3") for l in mine()) and not theirs(), out)
# On a very busy computer GNOME makes one of the first step and the pointer's way back, and the press lands after that step: 190.
out.clear(); button(True); [(push(10), user.pump(.01)) for _ in range(20)]; button(False); user.pump(.3); check("a drag of the user's", any(f"user dragged {n}" in out for n in (200, 190, 160)), out); check("doesn't reach Dive's place", not theirs(), out)
out.clear(); user._input("NotifyPointerAxisDiscrete", "(ui)", 0, 3); user.pump(.3); check("the user's wheel", sum(float(l.split()[2]) for l in mine() if "scroll" in l) == 3 and not theirs(), out)
# A pointer that goes to places rather than by distances (tablet, remote desktop), and one pushed against the edge.
home(); c.act(hover); user.pump(.2); user.move(300 * k, 200 * k); user.pump(.4); out.clear(); tap(); user.pump(.2); check("a pointer that jumps", [l.split()[3] for l in mine() if l.startswith("user 1")] == ["300"], out)
out.clear(); c.act(click); user.pump(.2); check("and Dive's next click lands all the same", out.count("press") == 1, out)
user.move(60 * k, 170 * k); user.pump(.2); c.act(hover); user.pump(.2); [(push(-20), user.pump(.005)) for _ in range(15)]; [(push(10), user.pump(.005)) for _ in range(5)]; out.clear(); tap(); user.pump(.2)
check("pushed against the edge and 50 back", [l.split()[3] for l in mine() if l.startswith("user 1")] == ["50"], out)
v = sorted(c.act(click)[0]["ms"] for _ in range(60)); print(f"click x60: p50 {pct(v, .5)} p95 {pct(v, .95)} ms")
# Many clicks at any moment, while Dive clicks, points, turns the wheel and drags.
import random
for name, a in {"clicks": [click] * 150, "points": [hover, {"do": "hover", "on": "700,560"}] * 60, "turns the wheel": [{"do": "scroll", "by": .125}] * 100, "drags": [{"do": "drag", "on": at(TEXT), "to": "700,520"}] * 60}.items():
    home(); out.clear(); over = []; t = threading.Thread(target=lambda: [c.act(*a) for _ in iter(lambda: bool(over), True)]); t.start(); n = 50; user.pump(.2)
    for i in range(n): user.pump(random.uniform(.02, .12)); button(True); user.pump(random.uniform(*((.09, .14) if name == "drags" else (.02, .09)))); button(False)   # one that begins and ends within a drag, 60 ms or a little more, is lost: GNOME tells nobody of it
    over.append(1); t.join(); user.pump(.5); got = [l for l in mine() if l.split()[1].isdigit()]; right = [l for l in got if abs(int(l.split()[3]) - 204) <= 2]; ups = sum(l.startswith("user up") for l in out)
    check(f"{n} clicks of the user's while Dive {name}: all land at their pointer", len(right) == n == len(got) and ups == n, f"{len(right)} there, {len(got) - len(right)} elsewhere in the part, {ups} releases; Dive's place had {out.count('press')} presses, {out.count('dragged -200')} whole drags, {sum(l.startswith('dragged') for l in out)} in all")
    out.clear(); push(4); user.pump(.2); push(-4); user.pump(.2); tap(); user.pump(.2); check("and no button is left down", [l for l in out if l.startswith("user 1")] and "dragged" not in str(theirs()), out)
# A game goes on while the user works in another window. The page counts what comes to the right place and what doesn't.
page = pathlib.Path(os.environ["XDG_RUNTIME_DIR"], "game.html"); page.write_text("""<title>0 0 0</title><body style='margin:0;height:100vh'><script>let hit=0,miss=0,moves=0;const tell=()=>document.title=`${hit} ${miss} ${moves}`
onmousedown=e=>{Math.hypot(e.screenX-1000,e.screenY-500)<8?hit++:miss++;tell()};onmousemove=e=>{moves++;tell()}</script>""")
c.act({"do": "open", "on": page.as_uri()}); time.sleep(1)
def shell(method, *a):
    r = user.bus.call_sync("org.computerdive.Shell", "/org/computerdive/Shell", "org.computerdive.Shell", method, GLib.Variant("(ts)", a) if len(a) > 1 else GLib.Variant("(t)", a) if a else None, None, 0, 5000, None); return r.unpack()[0]
wins = lambda: {w["title"] == "Under": w for w in json.loads(shell("GetWindows"))}
def lay(under, x):   # twice: one that was maximized goes back to where it was first
    for _ in range(2): shell("WindowAction", wins()[under]["id"], f"move:{x},40,{int(W / k) // 2},700"); user.pump(.6)
lay(False, int(W / k) // 2); lay(True, 0); shell("FocusWindow", wins()[True]["id"]); user.pump(.4)
score = lambda: [int(x) for x in wins()[False]["title"].split()[:3]]
game = lambda: c.ask({"t": "reflex", "code": "let i=0;function frame(s,io){i++;if(i%8)io.move(900+i%8*20,400);else io.click(1000,500)}", "seconds": 5})
home(); out.clear(); a0 = score(); t = threading.Thread(target=game); t.start(); user.pump(.3); n = 0; end = time.time() + 4
while time.time() < end: [(push(3 if n % 2 else -3), user.pump(.008)) for _ in range(20)]; user.pump(random.uniform(.02, .1)); tap(); n += 1
# Its program runs on every frame, and a busy computer has fewer of them: every eighth is a click.
t.join(); user.pump(.4); got = [l for l in mine() if l.split()[1].isdigit()]; hit, miss, moves = (b - a for a, b in zip(a0, score()))
check("a game goes on while the user moves and clicks elsewhere", hit >= max(4, moves // 15) and moves > 40 and not miss, f"{hit} hits, {miss} misses, {moves} moves"); check("and all of their clicks are theirs", len(got) == n, f"{len(got)} of {n}")
c.close(); p.terminate(); print("FAILED" if bad else "ALL PASSED", bad); sys.exit(bool(bad))
