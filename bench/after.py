#!/usr/bin/env python3
"""From a statement of a program to its act having arrived in the app, for every kind of act, and how much of that is ours. No model.
OTHER=/path/to/old/dive SCALE=1.25 SIZE=1920x1080 scripts/headless.sh python3 bench/after.py ROUNDS [quiet|busy] [own|gtk|chrome|firefox] [ACT ...]
KEEP=folder: what was measured, for more than one run together. busy: as many loops as there are processors run beside it. All in ms since the statement asked for it, median/p95: place known, cursor there, the app has it, the next statement goes on."""
import sys, pathlib; bench = pathlib.Path(__file__).resolve().parent; sys.path.insert(0, str(bench.parent / "tests"))
rounds, args = int(sys.argv[1]), sys.argv[2:]; sys.argv = sys.argv[:1]
from chain import *
import lib, http.server, functools, threading
came = []; clock = time.monotonic() - time.time()
class Pages(http.server.SimpleHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def log_message(self, *a): pass
    def do_POST(self):
        what, at = self.rfile.read(int(self.headers["content-length"])).decode().split(); came.append((float(at) / 1e3 + clock, what)); self.send_response(204); self.end_headers()
srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), functools.partial(Pages, directory=REPO / "tests/pages")); threading.Thread(target=srv.serve_forever, daemon=True).start()
page = lambda name: f"http://127.0.0.1:{srv.server_port}/acts.html?{name}"
GTK = '''
import gi, sys, time; gi.require_version("Gtk", "4.0")
from gi.repository import Gtk
def tell(what): print(time.monotonic(), what, flush=True)
def on(w, c, **k):
    for s, what in k.items(): c.connect(s, lambda *_, what=what: tell(what) and None)
    c.set_propagation_phase(Gtk.PropagationPhase.CAPTURE); w.add_controller(c); return c
def build(app):
    w = Gtk.ApplicationWindow(application=app, title=sys.argv[1], default_width=900, default_height=640); w.connect("notify::is-active", lambda *_: w.is_active() and tell("focus"))
    b = Gtk.Box(orientation=1, spacing=16, margin_top=20, margin_start=20, margin_end=20); w.set_child(b); on(w, Gtk.EventControllerKey(), key_pressed="keydown")
    for kind, names in ((Gtk.Button, ("Left", "Right")), (Gtk.Entry, ("First", "Second"))):
        r = Gtk.CenterBox(); b.append(r)
        for n, put in zip(names, (r.set_start_widget, r.set_end_widget)):
            x = kind(); put(x); x.update_property([Gtk.AccessibleProperty.LABEL], [n]) if kind is Gtk.Entry else x.set_label(n)
            if kind is Gtk.Entry: x.connect("changed", lambda *_: tell("input"))
            else: x.connect("clicked", lambda *_: tell("clicked")); g = on(x, Gtk.GestureClick(button=0), pressed="pointerdown"); g.connect("pressed", lambda _g, n, *_: n == 2 and tell("dblclick"))
    pad = Gtk.DrawingArea(content_height=200, hexpand=True); b.append(pad); on(pad, Gtk.GestureClick(), pressed="pointerdown"); on(pad, Gtk.GestureDrag(), drag_end="pointerup")
    s = Gtk.ScrolledWindow(vexpand=True); s.set_child(Gtk.Label(label="Words that are there\\n" + "\\n".join(f"line {i}" for i in range(400)))); b.append(s); s.get_vadjustment().connect("value-changed", lambda *_: tell("scroll"))
    w.maximize() if sys.argv[1] == "acts page" else None; w.present()
a = Gtk.Application(application_id=sys.argv[2]); a.connect("activate", build); a.run([])
'''
# What the app says of it, or "" for what is over when it is there; the program for the k-th time.
odd = lambda k, a, b: b if k % 2 else a
ACTS = {"click name": ("pointerdown clicked", lambda k: f"click('{odd(k, 'Left', 'Right')}')"), "click id": ("pointerdown clicked", lambda k: f"click(ids[{k % 2}])"), "click place": ("pointerdown", lambda k: f"click({odd(k, 'pad[0]', 'pad[1]')})"),
        "several places": ("pointerdown", lambda k: "click([pad[0], pad[1]])"), "double click": ("dblclick", lambda k: f"click('{odd(k, 'Left', 'Right')}', {{double: true}})"),
        "type": ("input", lambda k: f"type('{odd(k, 'First', 'Second')}', 'word {k % 10}')"), "type on": ("input", lambda k: f"type('{k % 10} more')"), "paste": ("input", lambda k: f"paste('gr\u00fcn {k}', '{odd(k, 'First', 'Second')}')"), "key": ("keydown", lambda k: "key('Escape')"),
        "scroll": ("scroll", lambda k: f"scroll({odd(k, 1, -1)})"), "drag": ("pointerup", lambda k: f"drag({odd(k, 'pad[0], pad[1]', 'pad[1], pad[0]')})"), "hover": ("", lambda k: f"hover('{odd(k, 'Left', 'Right')}')"),
        "window": ("focus", lambda k: f"window('raise', '{odd(k, 'acts other', 'acts page')}')"), "open": ("focus", lambda k: f"open('{odd(k, 'acts other', 'acts page')}')"), "tab": ("focus", lambda k: f"tab('{odd(k, 'acts third', 'acts page')}')"),
        "say": ("say", lambda k: f"say('This is what there is to say, number {k}.')"), "see": ("", lambda k: "see()"), "read": ("", lambda k: "read('words')"), "run": ("", lambda k: "run('true')"), "wait": ("", lambda k: "wait('Words that are there')")}
loads = [a for a in args if a in ("quiet", "busy")] or ["quiet", "busy"]; where = [a for a in args if a in ("own", "gtk", "chrome", "firefox")] or ["own", "gtk", "chrome"]
named = " ".join(a for a in args if a not in loads + where); acts = [a for a in ACTS if a in named] or list(ACTS)
run = pathlib.Path(os.environ["XDG_RUNTIME_DIR"]); bins = {"old": pathlib.Path(os.environ.get("OTHER", "/")), "new": lib.BIN}; bins = {k: v for k, v in bins.items() if v.is_file() and k in os.environ.get("ONLY", "old new")}
rows, lost = {}, {}
def apps(kind):
    def gtk(name, i):
        p = subprocess.Popen(["/usr/bin/python3", "-c", GTK, name, f"dive.acts.a{i}"], env={**os.environ, "GTK_A11Y": "atspi"}, stdout=subprocess.PIPE, text=True)
        def hear():
            for l in p.stdout: at, what = l.split(); came.append((float(at), what))
        threading.Thread(target=hear, daemon=True).start(); title(name); return p
    first = [gtk("acts page", 1)] if kind == "gtk" else [other("chrome-read" if kind == "chrome" else kind, page("page"))] if kind != "own" else []
    if first: title("acts page")
    return first + [gtk("acts other", 2)]
def one(kind, which, load):
    lib.BIN = bins[which]; err = open(run / "marks", "w+"); keep = os.dup(2); os.dup2(err.fileno(), 2)
    try: c = Core("--no-model", "--no-voice", env={"DIVE_WEB": "own" if kind == "own" else "", "DIVE_LEARN": "off", "DIVE_DEBUG": "1"})
    finally: os.dup2(keep, 2); os.close(keep)
    def hear():
        try:
            for l in c.ui: json.loads(l).get("t") == "say" and came.append((time.monotonic(), "say"))
        except (OSError, ValueError): pass
    threading.Thread(target=hear, daemon=True).start(); go = lambda s: c.ask({"t": "go", "code": s})[0]["r"]
    time.sleep(2)
    if kind == "own": go(f"open('{page('page')}')")
    if kind != "gtk": go(f"open('{page('third')}', {{new: true}}); tab('acts page')")
    time.sleep(.5); go("window('raise', 'acts page'); window('maximize', 'acts page')"); time.sleep(1)
    w = title("acts page"); x, y = w["x"] + 120, w["y"] + w["h"] * .42; print("#", go(f"var pad = ['{x:.0f},{y:.0f}', '{x + 420:.0f},{y + 10:.0f}'], ids = ['Left', 'Right'].map((n) => see(n)[0].id); ids")[:90].replace("\n", " "), flush=True)
    burn = [subprocess.Popen(["sh", "-c", "while :; do :; done"]) for _ in range(os.cpu_count() if load == "busy" else 0)]
    try:
        for name in acts:
            if name == "tab" and kind == "gtk" or name == "hover" and kind == "firefox": continue
            sign, code = ACTS[name]; (run / "marks").open("r+").truncate(0); came.clear()
            ready = {"key": "click('First'); ", "type on": "click('First'); ", "scroll": "click(pad[0]); ", "double click": ""}.get(name, "")
            # Far enough from each other not to be a run, which the cursor doesn't hold up.
            r = go(ready + "for (const f of [" + ", ".join(f"() => {code(k)}" for k in range(rounds)) + "]) { sleep(320); f(); }" + (" window('raise', 'acts page')" if name in ("window", "open") else " tab('acts page')" if name == "tab" else "")); time.sleep(.25)
            if "FAILED" in r: print(f"FAIL {load} {kind} {which} {name}:", r[r.index("FAILED"):][:300], flush=True)
            err.flush(); marks = [(int(t) / 1e6, m) for t, m in re.findall(r"^mark (\d+) (asked|served|found|there)$", (run / "marks").read_text(errors="replace"), re.M)]
            calls, now = [], None
            for t, m in marks:
                if m == "asked": now = {"asked": t}; calls.append(now)
                elif now: now.setdefault(m, t) if m != "served" else now.update(served=t)
            calls = calls[1 if ready else 0:][1::2][:rounds]; got = {k: [] for k in ("found", "there", "came", "served")}; miss = rounds - len(calls)
            for i, s in enumerate(calls):
                until = calls[i + 1]["asked"] if i + 1 < len(calls) else 1e18; at = [t for t, m in came if m in sign.split() and s["asked"] <= t < until]; miss += bool(sign) and not at
                for k in ("found", "there", "served"): k in s and got[k].append((s[k] - s["asked"]) * 1e3)
                if at: got["came"].append((min(at) - s["asked"]) * 1e3)
            rows.setdefault((load, kind, name, which), {k: [] for k in got}); [rows[load, kind, name, which][k].extend(v) for k, v in got.items()]; lost[load, kind, name, which] = miss
            print(f"{load:5} {kind:7} {name:14} {which}: " + "  ".join(f"{h} {pct(v, .5):5.1f}/{pct(v, .95):5.1f}" for h, v in (("place", got["found"]), ("cursor", got["there"]), ("app", got["came"]), ("on", got["served"])) if v) + (f"  LOST {miss} of {rounds}" if miss else ""), flush=True)
    finally: [b.kill() for b in burn]; c.close(); err.close()
Core("--no-model", "--no-ui", "--no-voice").close()  # what is started from here on can be read
for kind in where:
    ps = apps(kind)
    for load in loads:
        for which in bins: one(kind, which, load)
    [p.terminate() for p in ps]; time.sleep(.5)
if d := os.environ.get("KEEP"): pathlib.Path(d, f"{time.time():.0f}.json").write_text(json.dumps([[*k, v, lost[k]] for k, v in rows.items()]))
bad = [k for k, v in lost.items() if v and k[3] == "new"]; print("ALL PASSED" if not bad else f"FAILED {bad}"); sys.exit(bool(bad))
