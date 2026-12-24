"""A page whose content comes in slowly, by a script of its own, as on a poor line: what is on its way is waited for, what isn't there on a page that has loaded is said soon. No model.   slow_line.py [own | chrome-read | firefox]"""
import http.server, threading
from chain import *
fails = 0
class Drip(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        slow = "slow" in self.path; self.send_response(200); self.send_header("Content-Type", "text/javascript" if "late" in self.path else "text/html"); self.end_headers()
        fill = "document.body.insertAdjacentHTML('beforeend', `<button onclick=\"document.title='Shop paid'\">Pay now</button>`)"
        try:
            if "late" in self.path: time.sleep(6.5); self.wfile.write(fill.encode()); return
            self.wfile.write(f"<!doctype html><title>Shop {'slow' if slow else 'quick'}</title><body><h1>Shop</h1><p>Coming in</p><script {'async src=late.js' if slow else ''}>{'' if slow else fill}</script></body>".encode())
        except OSError: pass
    def log_message(self, *a): pass
web = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Drip); threading.Thread(target=web.serve_forever, daemon=True).start(); at = f"http://127.0.0.1:{web.server_port}/"
def check(ok, *what): global fails; fails += not ok; print("ok  " if ok else "FAIL", *what, flush=True)
c = Core("--no-model", "--no-ui", "--no-voice"); own = which == "own"; p = None if own else other(which, at + "quick")
if own: opened = "open({!r}, {{own: true}})"
else: title("Shop"); time.sleep(3); opened = "open({!r})"
def go(s): t = time.time(); r = c.ask({"t": "go", "code": s})[0]["r"]; return r, time.time() - t
for _ in range(2):
    r, s = go(opened.format(at + "slow") + "; click('Pay now')"); check("Shop paid" in r, f"what is still on its way is waited for: {s:.1f} s |", r[:260].replace("\n", " / "))
r, s = go(opened.format(at + "quick") + "; click('Refund everything')"); check("FAILED" in r and s < 7, f"what isn't on a page that has loaded is said soon: {s:.1f} s |", r[:260].replace("\n", " / "))
if p: p.terminate()
c.close(); print("FAILED" if fails else "ALL PASSED", fails); os._exit(bool(fails))
