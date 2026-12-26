# A click by its place says what it was on, goes onto a small control that it only just misses and nowhere else, and a name that has changed
# its count is still found. No model runs. Run with: scripts/headless.sh python3 tests/places.py   (also at SCALE=1.25 SIZE=1920x1080)
import http.server, pathlib, subprocess, sys, threading, time
sys.path.insert(0, str(pathlib.Path(__file__).parent))
from chain import windows, Core

# A window with everything at a known place: it says what was pressed, and where each thing is.
APP = """import gi; gi.require_version("Gtk", "4.0"); from gi.repository import Gtk, GLib
def say(*a): print(*a, flush=True)
def run(app):
    w = Gtk.ApplicationWindow(application=app, title="Places"); w.set_default_size(640, 420); f = Gtk.Fixed(); w.set_child(f); made = {}
    def put(name, widget, x, y, wide, high):
        widget.set_size_request(wide, high); f.put(widget, x, y); made[name] = widget; return widget
    def button(name, x, y, wide=120, high=36, **k):
        b = Gtk.Button(**(k or {"label": name})); b.connect("clicked", lambda _: say("PRESSED", name)); return put(name, b, x, y, wide, high)
    button("Alpha", 20, 20)
    put("words", Gtk.Label(label="some words here"), 20, 90, 130, 24)
    button("Plus", 154, 86, 28, 28, label="+")
    button("Shut", 300, 20, 30, 30, label="x")
    d = put("paint", Gtk.DrawingArea(), 20, 150, 300, 200); d.set_draw_func(lambda a, cr, wi, hi: (cr.set_source_rgb(.8, .2, .2), cr.rectangle(0, 0, wi, hi), cr.fill()))
    g = Gtk.GestureClick(); g.connect("pressed", lambda g, n, x, y: say("PAINT")); d.add_controller(g)
    button("Zoom", 324, 160, 30, 30, label="z")
    button("Nameless", 450, 20, 40, 36, icon_name="list-add-symbolic")
    button("Inbox (3)", 400, 160, 120, 36); made["Inbox (3)"].connect("clicked", lambda b: b.set_label("Inbox (4)"))
    button("Play", 400, 220, 120, 36); made["Play"].connect("clicked", lambda b: b.set_label("Pause"))
    w.present()
    def where():
        for n, wd in made.items():
            ok, b = wd.compute_bounds(w); say("AT", n, round(b.origin.x), round(b.origin.y), round(b.size.width), round(b.size.height))
        say("READY"); return False
    GLib.timeout_add(700, where)
a = Gtk.Application(application_id="org.example.Places"); a.connect("activate", run); a.run()
"""
app = subprocess.Popen(["/usr/bin/python3", "-c", APP], stdout=subprocess.PIPE, text=True)
boxes = {}
for l in iter(app.stdout.readline, ""):
    if l.startswith("READY"):
        break
    w = l.split()
    boxes[" ".join(w[1:-4])] = [int(v) for v in w[-4:]]
heard, fails = [], 0
threading.Thread(target=lambda: heard.extend(l.split(None, 1)[-1].strip() for l in iter(app.stdout.readline, "")), daemon=True).start()
c = Core("--no-model", "--no-ui", "--no-voice")

def go(code):
    return c.ask({"t": "go", "code": code}, limit=60)[0]["r"].split("</done>")[0].replace("<done>", "").strip()

def check(ok, name, *what):
    global fails
    fails += not ok
    print("ok  " if ok else "FAIL", name, "" if ok else repr(what)[:400])

def click(name, code, pressed, told, untold=None):
    time.sleep(.3); heard.clear()
    r = go(code + "; wait(300)")
    got = list(heard)
    check(got == pressed and told in r and not (untold and untold in r), name, got, r[:300])

go("window('raise', 'Places'); see()")
w = next(w for w in windows() if w["title"] == "Places")
def at(name, dx=None, dy=None):
    """A place by a thing's own count, its middle unless told otherwise, on the screen."""
    x, y, wide, high = boxes[name]
    return f"{w['x'] + x + (wide // 2 if dx is None else dx)},{w['y'] + y + (high // 2 if dy is None else dy)}"
click("on a button: it is named", f"click('{at('Alpha')}')", ["Alpha"], 'on button "Alpha"')
click("between things: none was seen", f"click('{at('Alpha', 560, 300)}')", [], "no control was seen")
click("just beside a small control: onto it", f"click('{at('Shut', -4)}')", ["Shut"], 'on button "x"')
click("on words beside a small control: not moved", f"click('{at('Plus', -5)}')", [], 'on "some words here", which is no control')
click("on a drawing beside a small control: not moved", f"click('{at('paint', 299, 27)}')", ["PAINT"], "clicked", "button")
click("on a drawing: nothing is made of it", f"click('{at('paint')}')", ["PAINT"], "clicked", "control")
click("on one without a name", f"click('{at('Nameless')}')", ["Nameless"], "a button without a name (d")
click("one without a name has a number", 'click(see("button").find(b => !b.name).id)', ["Nameless"], "clicked button")
click("a count has changed: still the same control", 'click("Inbox (3)"); wait(400); click("Inbox (3)")', ["Inbox (3)", "Inbox (3)"], 'clicked button "Inbox (4)"')
click("another word: not the same control", 'click("Play"); wait(400); click("Play", {ms: 800})', ["Play"], 'no "Play"')
app.kill()

# The same in our own browser.
PAGE = b"""<title>places</title><style>body{margin:0;font:16px sans-serif} body>*{position:absolute}</style>
<button style="left:20px;top:20px;width:120px;height:36px" onclick="say('Alpha')">Alpha</button>
<button style="left:300px;top:20px;width:30px;height:30px" onclick="say('Shut')">x</button>
<span style="left:20px;top:90px;width:130px">some words here</span>
<button style="left:154px;top:86px;width:28px;height:28px" onclick="say('Plus')">+</button>
<canvas style="left:20px;top:150px;background:red" width=300 height=200 onclick="say('PAINT')"></canvas>
<button style="left:324px;top:160px;width:30px;height:30px" onclick="say('Zoom')">z</button>
<button style="left:400px;top:160px;width:120px;height:36px" onclick="say(this.textContent);this.textContent='Inbox (4)'">Inbox (3)</button>
<button style="left:400px;top:20px;width:80px;height:36px" onclick="say('under')">Under</button>
<div style="left:390px;top:10px;width:120px;height:60px;background:#0008;color:white">Please wait</div>
<script>const say=(x)=>{document.title+=" "+x}</script>"""
class P(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200); self.send_header("content-type", "text/html"); self.end_headers(); self.wfile.write(PAGE)
    def log_message(self, *a): pass
srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), P); threading.Thread(target=srv.serve_forever, daemon=True).start()
go(f"open('http://127.0.0.1:{srv.server_port}/', {{own: true}}); see()")
# Where the page's corner is on the screen.
import json
size = json.loads(go("log(page(() => [innerWidth, innerHeight]))").splitlines()[0])
w = next(w for w in windows() if w["focused"])
left, top = w["x"] + (w["w"] - size[0]) // 2, w["y"] + w["h"] - size[1]

def web(name, x, y, said, told, untold=None):
    go("page(() => { document.title = 'places' })")
    r = go(f"click('{left + x},{top + y}'); wait(300); log(page(() => document.title))")
    lines = r.splitlines()
    got = lines[1].removeprefix("places").strip() if len(lines) > 1 else ""
    check(got == said and told in r and not (untold and untold in r), "page: " + name, got, r[:300])

web("on a button: it is named", 80, 38, "Alpha", 'on button "Alpha"')
web("between things: none was seen", 560, 300, "", "no control was seen")
web("just beside a small control: onto it", 296, 35, "Shut", 'on button "x"')
web("on words beside a small control: not moved", 149, 100, "", 'on "some words here", which is no control')
web("on a canvas beside a small control: not moved", 319, 175, "PAINT", "clicked", "button")
web("covered: said so", 440, 38, "", 'on "Please wait", which lies over "Under"')
web("a count has changed: still the same control", 460, 178, "Inbox (3)", 'on button "Inbox (3)"')
go("page(() => { document.title = 'places' })")
r = go('click("Inbox (3)"); wait(300); log(page(() => document.title))')
check("Inbox (4)" in r, "page: found by the name it had", r[:300])
c.close(); srv.shutdown()
print(f"{fails} failed")
sys.exit(1 if fails else 0)
