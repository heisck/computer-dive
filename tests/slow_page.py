"""What is waited for on a page that takes longer than usual to come: it isn't given up while the browser is still loading, and is in good time once all is there. No model."""
from chain import *
import http.server, threading
class Slow(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def log_message(self, *a): pass
    def chunk(self, t): t = t.encode(); self.wfile.write(b"%x\r\n%s\r\n" % (len(t), t)); self.wfile.flush()
    def do_GET(self):
        kind = self.path.strip("/")
        if kind == "later": time.sleep(5.5)
        try:
            self.send_response(200); self.send_header("Content-Type", "text/html"); self.send_header("Transfer-Encoding", "chunked"); self.end_headers()
            self.chunk(f"<title>{kind or 'Start'}</title><p>This is {kind or 'the start'}</p>" + "".join(f"<p><a href=/{k}>Go {k}</a></p>" for k in ("parts", "later", "never")) + " " * 2000)
            if kind == "parts": time.sleep(5.5); self.chunk("<p>Harbour street</p><button onclick='document.title=\"pressed\"'>Quay</button>")
            if kind == "later": self.chunk("<p>Lime avenue</p>")
            self.chunk("")
        except OSError: pass
srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Slow); threading.Thread(target=srv.serve_forever, daemon=True).start(); u = f"http://127.0.0.1:{srv.server_port}/"; bad = 0
Core("--no-model", "--no-ui", "--no-voice").close(); p = other(sys.argv[1] if sys.argv[1:] else "chrome-read", u); title("Start"); time.sleep(2); c = Core("--no-model", "--no-ui", "--no-voice", env={"DIVE_WEB": ""})
def step(what, code, good, least, most):
    global bad; c.ask({"t": "go", "code": "window('raise', '" + ("Firefox" if "firefox" in sys.argv else "Chrome") + "')"}); t = time.time(); r = c.ask({"t": "go", "code": code}, limit=60)[0]["r"]; took = time.time() - t
    ok = good(r.split("</done>")[0]) and least < took < most; bad += not ok; print("ok  " if ok else "FAIL", f"{what}: {took:.1f} s", "" if ok else r[:300].replace("\n", " / "), flush=True); time.sleep(1.5)
step("words of a page that comes in parts", "click('Go parts'); wait('Harbour street')", lambda r: "is there" in r, 4.5, 8)
step("a button of it", "click('Go never'); wait('This is never'); click('Go parts'); click('Quay')", lambda r: "FAILED" not in r, 4.5, 8.5)
# Chrome doesn't say that it is waiting for a server.
if "firefox" in sys.argv: step("words of a page whose server takes its time", "click('Go later'); wait('Lime avenue')", lambda r: "is there" in r, 4.5, 8)
step("words that never come, on a page that is all there", "click('Go never'); wait('Zebra crossing')", lambda r: "did not appear" in r, 3.5, 6)
c.close(); p.terminate(); print("FAILED" if bad else "ALL PASSED", bad); sys.exit(bool(bad))
