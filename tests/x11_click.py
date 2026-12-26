"""Clicks into an X11 app while the user moves the mouse: such an app looks where the pointer is only when it gets to the click, and must find it there.
No model: scripts/headless.sh python3 tests/x11_click.py"""
import http.server, threading
from lib import *
sys.path.insert(0, str(REPO / "ui/tests"))
import desktop
from gi.repository import GLib
hits = []
class Page(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def do_GET(self):
        if "," in self.path: hits.append(tuple(float(x) for x in self.path[1:].split(",")))
        self.send_response(200); self.send_header("Content-Type", "text/html"); self.end_headers()
        self.wfile.write(b"<title>clicks</title><body style='margin:0;height:100vh'><script>onmousedown=e=>fetch('/'+e.screenX+','+e.screenY)</script>")
srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Page); threading.Thread(target=srv.serve_forever, daemon=True).start()
c = Core("--no-model", "--no-ui", "--no-voice"); c.act({"do": "open", "on": f"http://127.0.0.1:{srv.server_port}/"}); time.sleep(1)   # our own browser, an X11 app
user = desktop.Desktop()
def shell(method, *a): return user.bus.call_sync("org.computerdive.Shell", "/org/computerdive/Shell", "org.computerdive.Shell", method, GLib.Variant("(ts)", a) if a else None, None, 0, 5000, None).unpack()[0]
wins = lambda: {"clicks" in w["title"]: w["id"] for w in json.loads(shell("GetWindows"))}
# The user is over another app's window, which gets their motion.
other = subprocess.Popen(["/usr/bin/python3", str(REPO / "tests/pages/odd.py"), "Notes to self"], stdout=subprocess.DEVNULL); end = time.time() + 15
while False not in wins() and time.time() < end: user.pump(.2)
# Until it is out of the way: a window that was only just made may be put elsewhere once more, and over the page it would rightly get the clicks.
apart = lambda: all(w["w"] and w["x"] >= 520 if "clicks" in w["title"] else 0 < w["w"] <= 560 - w["x"] for w in json.loads(shell("GetWindows")))
end = time.time() + 15; calm = 0
while calm < 3 and time.time() < end:
    calm = calm + 1 if apart() else 0
    if not calm: shell("WindowAction", wins()[False], "move:0,40,500,600"); shell("WindowAction", wins()[True], "move:560,40,700,700")
    user.pump(.4)
assert apart(), shell("GetWindows")
user.move(200, 200); user.pump(.5); print(c.act({"do": "window", "op": "raise", "on": "clicks"})[0]["r"], c.act({"do": "click", "on": "900,500"})[0]["r"], flush=True); user.pump(.5); hits.clear()
N = 80; done = []; off = []
def clicks():
    for _ in range(N):
        a = len(hits); r = c.act({"do": "click", "on": "900,500"})[0]; end = time.time() + 1.5
        while len(hits) == a and time.time() < end: time.sleep(.005)
        done.append((r["ok"], len(hits) - a)); off.append(r["ms"]); time.sleep(.03)
t = threading.Thread(target=clicks); t.start(); n = 0
while t.is_alive(): user._input("NotifyPointerMotionRelative", "(dd)", 3. if n // 20 % 2 else -3., 0.); user.pump(.008); n += 1
lost = sum(ok and not h for ok, h in done); far = [h for h in hits if abs(h[0] - 900) > 12 or abs(h[1] - 500) > 12]
good = lost <= N // 40 and not far and all(ok for ok, _ in done)
print("ok  " if good else "FAIL", f"{N} clicks while the user moves: {lost} lost, {len(far)} elsewhere, {sum(h > 1 for _, h in done)} twice | p50 {pct(off, .5):.0f} p95 {pct(off, .95):.0f} ms", flush=True)
c.close(); print("ALL PASSED" if good else "FAILED 1"); os._exit(not good)
