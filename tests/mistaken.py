"""What must not be done by mistake: the button of a row that is gone, a field nobody named, the body of an `if` that isn't so, tabs that only have a number somewhere.
No model.     scripts/headless.sh python3 tests/mistaken.py"""
from chain import windows, Core
import http.server, os, re, subprocess, sys, threading, time
fails = 0
def check(name, good, *more):
    global fails; fails += not good; print("ok  " if good else "FAIL", name, *([] if good else more), flush=True)
APP = """
import gi; gi.require_version("Gtk", "4.0"); from gi.repository import Gtk
def run(app):
    w = Gtk.ApplicationWindow(application=app, title="Rows"); box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8); w.set_child(box); w.set_default_size(420, 500)
    f = Gtk.Entry(placeholder_text="Note", tooltip_text="Note"); f.connect("changed", lambda e: print("typed", e.get_text(), flush=True)); box.append(f)
    for n in ["Add to cart", "Add to list"]: b = Gtk.Button(label=n); b.connect("clicked", lambda b: print(b.get_label(), flush=True)); box.append(b)
    for n in ["one", "two", "three"]:
        r = Gtk.Box(spacing=8); r.append(Gtk.Label(label=f"Row {n}")); b = Gtk.Button(label="Delete"); r.append(b); box.append(r)
        b.connect("clicked", lambda b, r, n: (print("Delete", n, flush=True), box.remove(r)), r, n)
    w.present()
a = Gtk.Application(application_id="org.example.Rows"); a.connect("activate", run); a.run()
"""
c = Core("--no-model", "--no-ui", "--no-voice")
def go(code): return c.ask({"t": "go", "code": code}, limit=60)[0]["r"].split("</done>")[0]
app = subprocess.Popen(["/usr/bin/python3", "-c", APP], stdout=subprocess.PIPE, text=True); os.set_blocking(app.stdout.fileno(), False)
def out():
    time.sleep(.4)
    try: return os.read(app.stdout.fileno(), 65536).decode().split("\n")[:-1]
    except BlockingIOError: return []
end = time.time() + 30
while not any(w["focused"] and w["title"] == "Rows" for w in windows()) and time.time() < end: time.sleep(.1)
time.sleep(3.2)   # past the time in which a window is new
r = go("for (const n of ['cart', 'list', 'list', 'cart', 'cart', 'list']) click('Add to ' + n); wait(900)"); got = out()
check("buttons pressed at once count each time and in their order", got == ["Add to " + n for n in ("cart", "list", "list", "cart", "cart", "list")], got, r[:300])
r = go("const row = see('Delete')[1].id; click(row); wait(400); click(row)"); got = out()
check("the number of a button that went with its row presses no other row's", got == ["Delete two"] and "no longer there" in r, got, r[:300])
r = go("type('Add', 'milk')"); got = out(); check("where a name fits two buttons, the only field gets nothing", not got and "could be any of" in r, got, r[:300])
r = go("click('Add button')"); got = out(); check("nor is one of the two pressed for being a button", not got and "could be any of" in r, got, r[:300])
r = go("type('Remark', 'milk')"); got = out(); check("a name that fits nothing still means the only field", got[-1:] == ["typed milk"], got, r[:300])
r = go("const no = false;\nif (no)\nclick('Add to list')"); got = out(); check("the line below an `if` that isn't so is left out", not got and "FAILED" not in r, got, r[:300])
r = go("if (no)\n  click('Add to list');\nelse\n  click('Add to cart');\nlog('after')"); got = out(); check("and the one below `else` is done", got == ["Add to cart"] and "after" in r, got, r[:300])
r = go("function play(s, io, mem) { mem.n = (mem.n ?? 0) + 1; return io.stop('ran ' + mem.n) } log(reflex(play, {seconds: 2}))"); check("a reflex may be called play", "ran 1" in r, r[:300])
r = go("function frame(s, io, mem) { mem.n = (mem.n ?? 0) + 1; return io.stop('ran ' + mem.n) } log(reflex(frame, {seconds: 2}))"); check("or frame", "ran 1" in r, r[:300])
r = go("log(new TextDecoder().decode(new TextEncoder().encode('abcdef').subarray(2, 4)), new URL('https://a.b/c?123').href, new URL('https://a.b/c?x=1&y').search)"); check("a part of some bytes, and an address as it was given", "cd https://a.b/c?123 ?x=1&y" in r, r[:300])
app.kill()

class Page(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def do_GET(self):
        n = self.path.strip("/"); body = f"<!doctype html><title>Chapter 7, part {n}</title><p>Part {n}".encode() if n != "2048" else b"<!doctype html><title>2048 the game</title><p>Tiles"
        self.send_response(200); self.send_header("content-type", "text/html"); self.end_headers(); self.wfile.write(body)
s = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Page); threading.Thread(target=s.serve_forever, daemon=True).start(); at = f"http://127.0.0.1:{s.server_port}/"
r = go("".join(f"open('{at}{n}', {{new: true, own: true}}); wait('{'Tiles' if n == 2048 else f'Part {n}'}');" for n in (1, 2, 2048)))
r = go("tab('close', 7)"); check("a tab number that isn't there closes none of those that only have it in their name", "no tab matches" in r and "part 1" in r and "part 2" in r, r[:400])
r = go("tab('close', 2048)"); left = go("tab('close', 'zzz')"); check("but the one that goes by it is closed", "closed 1 tab" in r and "2048" not in left and "part 1" in left, r[:300], left[:300])
c.close(); print(f"{fails} failed"); sys.exit(1 if fails else 0)
