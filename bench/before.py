#!/usr/bin/env python3
"""From a program's end, and from the words of a request, to the message being with the CLI: every step on the way, and whether what was sent is how the screen ended up. No model; fake-claude.py answers.
OTHER=/path/to/old/dive SCALE=1.25 SIZE=1920x1080 scripts/headless.sh python3 bench/before.py ROUNDS [quiet|busy] [CASE ...]
busy: as many loops as there are processors run beside it. Wrong: the picture sent differs from the screen 1.5 s later, but for what always moves, or the answer isn't in the text."""
import sys, pathlib; bench = pathlib.Path(__file__).resolve().parent; sys.path.insert(0, str(bench.parent / "tests"))
rounds, args = int(sys.argv[1]), sys.argv[2:]; sys.argv = sys.argv[:1]
from chain import *
import lib, http.server, functools, io, threading
from collections import defaultdict
from PIL import Image, ImageChops
loads = [a for a in args if a in ("quiet", "busy")] or ["quiet", "busy"]
class Pages(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *a): pass
    def do_GET(self):
        if self.path.startswith("/late"): time.sleep(.7 if self.path.startswith("/later") else .26); self.send_response(204); self.end_headers()
        else: super().do_GET()
srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), functools.partial(Pages, directory=REPO / "tests/pages")); threading.Thread(target=srv.serve_forever, daemon=True).start()
page = lambda kind: f"http://127.0.0.1:{srv.server_port}/after.html?{kind}"
# case: (browser, page, what moves anyway: left, top, right, bottom as parts of the screen)
SIDE = (.54, .1, 1, .62); CASES = {k: ("chrome-read", k, None) for k in ("at-once", "idle", "fade", "pieces", "asked", "waits")} | {"spinner": ("chrome-read", "spinner", (.9, .1, 1, .3)), "film": ("chrome-read", "film", SIDE), "game": ("chrome-read", "game", (0, 0, 1, 1)), "firefox": ("firefox", "at-once", None), "native": ("gtk", "", None)}
HOW = {"act": "click('Go'); picture()", "waited": "click('Go'); wait(1200); picture()", "text": "click('Go')"}
cases = [a for a in args if a in CASES] or list(CASES); hows = [a for a in args if a in HOW] or list(HOW)
run = pathlib.Path(os.environ["XDG_RUNTIME_DIR"]); fake = run / "fake"; fake.mkdir(); (fake / "claude").symlink_to(bench / "fake-claude.py"); log = fake / "log"
(fake / "asks.json").write_text(json.dumps({f"do it the {k} way": v for k, v in HOW.items()}))
bins = {"old": pathlib.Path(os.environ["OTHER"]), "new": lib.BIN}; bins = {k: v for k, v in bins.items() if k in os.environ.get("ONLY", "old new")}; got, wrong, total = defaultdict(list), defaultdict(list), defaultdict(int)
NATIVE = '''
import gi; gi.require_version("Gtk", "4.0")
from gi.repository import Gtk
n = 0
def go(*_):
    global n; n += 1; out.set_markup(f'<span size="40000" background="{"#fd8" if n % 2 else "#8df"}">answer number {n}</span>')
def build(app):
    global out
    w = Gtk.ApplicationWindow(application=app, title="after native", default_width=900, default_height=600); b = Gtk.Box(orientation=1, spacing=6); w.set_child(b)
    g = Gtk.Button(label="Go"); g.connect("clicked", go); b.append(g); out = Gtk.Label(label="nothing yet"); b.append(out)
    for i in range(12): b.append(Gtk.CheckButton(label=f"Order {1000 + i}"))
    w.present()
a = Gtk.Application(application_id="dive.test.after"); a.connect("activate", build); a.run([])
'''
def start(which):
    lib.BIN = bins[which]; err = open(run / "marks", "w+"); keep = os.dup(2); os.dup2(err.fileno(), 2)
    try: c = Core("--no-ui", "--no-voice", env={"DIVE_WEB": "", "DIVE_LEARN": "off", "DIVE_DEBUG": "1", "FAKE_CLAUDE": str(fake), "PATH": f"{fake}:{os.environ['PATH']}"})
    finally: os.dup2(keep, 2); os.close(keep)
    return c, err
def marks(err):
    err.flush(); return [(int(t) / 1e6, w) for t, w in re.findall(r"^mark (\d+) (.+)$", (run / "marks").read_text(errors="replace"), re.M)]
def same(a, b, moving):
    b = b.convert("RGB").resize(a.size, Image.BILINEAR); d = ImageChops.difference(a.convert("RGB"), b).convert("L").resize((a.width // 8, a.height // 8), Image.BOX)
    if moving: d.paste(0, tuple(int(x) for x in (moving[0] * d.width, moving[1] * d.height, moving[2] * d.width, moving[3] * d.height)))
    return sum(v > 14 for v in d.get_flattened_data()) / (d.width * d.height) < .002
STEPS = ["looks", "calm", "windows", "tree", "frame", "encoded", "seen", "result", "sent"]
def one(c, which, load, case, how, k, moving):
    f = c.connect("voice"); f.write(json.dumps({"t": "vad", "speaking": True}) + "\n"); f.flush(); time.sleep(1); f.close()  # it begins to be ready with the first words
    log.write_text(""); (run / "marks").open("r+").truncate(0); (fake / "picture").unlink(missing_ok=True); t = time.monotonic(); c.say(f"do it the {how} way", limit=40); at = [json.loads(l) for l in log.read_text().splitlines()]; m = marks(c.err)
    asked = next(l["at"] for l in at if l["sent"] == "ask"); got[load, case, which, "ask"].append((asked - t) * 1e3); told = [l for l in at if l["sent"] == "step"]
    first = {}; [first.setdefault(w, x) for x, w in m if x < asked]; got[load, case, which, "ask steps"].append({w: (x - t) * 1e3 for w, x in first.items()})
    over = next((x for x, w in m if w == "over" and x > asked), None)
    if len(told) < 2 or over is None: wrong[load, case, which, how].append("no result"); total[load, case, which, how] += 1; return
    got[load, case, which, how].append((told[1]["at"] - over) * 1e3); last = {w: (x - over) * 1e3 for x, w in m if x >= over}; got[load, case, which, how + " steps"].append(last)
    text = (fake / "last").read_text(); picture = Image.open(io.BytesIO((fake / "picture").read_bytes())) if told[1]["pictures"] > told[0]["pictures"] else None
    time.sleep(1.5); total[load, case, which, how] += 1; bad = []
    now = re.findall(r"answer number \d+[ \w]*|nothing yet", c.look()["r"])
    if not now or case != "idle" and not re.search(re.escape(now[-1]) + r"(?! ?\w)", text): bad.append("text")
    if picture and not (c.ask({"t": "shot", "path": str(run / "later.jpg")}) and same(picture, Image.open(run / "later.jpg"), moving)): bad.append("picture")
    if how != "text" and not picture: bad.append("none")
    if bad: wrong[load, case, which, how].append("+".join(bad))
    if bad and (d := os.environ.get("KEEP")): name = f"{d}/{load}-{case}-{which}-{how}-{k}"; pathlib.Path(name + ".txt").write_text(text + "\n\n" + (run / "marks").read_text(errors="replace")); picture and (picture.convert("RGB").save(name + "-sent.jpg"), Image.open(run / "later.jpg").save(name + "-later.jpg"))
    if os.environ.get("EACH"): print(load, case, which, how, round(got[load, case, which, how][-1]), bad, " ".join(f"{w} {v:.0f}" for w, v in sorted(last.items(), key=lambda x: x[1])), flush=True)
Core("--no-model", "--no-ui", "--no-voice").close()  # what is started from here on can be read
for case in cases:
    kind, what, moving = CASES[case]
    if kind == "gtk": p = subprocess.Popen(["/usr/bin/python3", "-c", NATIVE], env={**os.environ, "GTK_A11Y": "atspi"}); title("after native")
    else: p = other(kind, page(what)); title("after " + what)
    k = 0; time.sleep(3)
    for load in loads:
        burn = [subprocess.Popen(["sh", "-c", "while :; do :; done"]) for _ in range(os.cpu_count() if load == "busy" else 0)]
        try:
            for r in range(rounds):
                for which in list(bins) if r % 2 == 0 else list(bins)[::-1]:
                    c, c_err = start(which); c.err = c_err; time.sleep(1.5)
                    if r == 0: c.ask({"t": "go", "code": "window('maximize', 'after')"}); time.sleep(.6)
                    for how in hows * 2: k += 1; one(c, which, load, case, how, k, moving); time.sleep(.2)
                    c.close(); c_err.close()
        finally: [b.kill() for b in burn]
        for which in bins:
            q = lambda v: f"{pct(v, .5):4.0f} (p95 {pct(v, .95):4.0f})" if v else "-"
            print(f"{load:5} {case:8} {which}: words to CLI {q(got[load, case, which, 'ask'])} |", " | ".join(f"{h} {q(got[load, case, which, h])}, wrong {len(wrong[load, case, which, h])}/{total[load, case, which, h]} {' '.join(sorted(set(wrong[load, case, which, h])))}" for h in hows), flush=True)
    p.terminate(); time.sleep(.5)
print("\nmedian and p95 of the time since the program was over (or since the words) at which each step was done, all cases")
for load in loads:
    for which in bins:
        for h in ["ask", *hows]:
            all_ = [s for case in cases for s in got[load, case, which, h + " steps"]]; names = {w for s in all_ for w in s}
            print(f"{load:5} {which} {h:6}", "; ".join(f"{w} {pct(v, .5):.0f}/{pct(v, .95):.0f}" for w, v in sorted(((w, [s[w] for s in all_ if w in s]) for w in names), key=lambda x: pct(x[1], .5)) if len(v) > len(all_) // 8))
# As a check of the new one alone: ONLY=new … before.py 2 quiet pieces waits fade
bad = [k for k, v in wrong.items() if k[2] == "new" and v]; print("ALL PASSED" if not bad else f"FAILED {bad}"); sys.exit(bool(bad))
