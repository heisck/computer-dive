"""What is clicked or typed on a page the moment it has come arrives: Firefox drops all of it for a while. No model."""
from chain import *
import http.server, threading
class Pages(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def do_GET(self):
        kind = self.path.strip("/") or "start"; body = f"<title>{kind}</title><p>This is {kind}</p><p><a href=/next>Go on</a> <a href=/start>Go back</a></p><input aria-label=Name oninput='document.title=this.value'>".encode()
        self.send_response(200); self.send_header("Content-Type", "text/html"); self.send_header("Content-Length", str(len(body))); self.end_headers(); self.wfile.write(body)
srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Pages); threading.Thread(target=srv.serve_forever, daemon=True).start(); which = sys.argv[1] if sys.argv[1:] else "firefox"
Core("--no-model", "--no-ui", "--no-voice").close(); p = other(which, f"http://127.0.0.1:{srv.server_port}/start"); title("start"); time.sleep(2); c = Core("--no-model", "--no-ui", "--no-voice", env={"DIVE_WEB": ""}); lost = 0
name = "Firefox" if which == "firefox" else "Chrome"
for k in range(24):
    what, then, want = (("a click", "click('Go back')", "start"), ("typing", "type('Name', 'Ama')", "Ama"))[k % 2]
    r = c.ask({"t": "go", "code": f"window('raise', '{name}'); click('Go on'); wait('This is next'); {then}"}, limit=30)[0]["r"]; end = time.time() + 2
    while not (ok := any(w["title"].startswith(want) for w in windows())) and time.time() < end: time.sleep(.1)
    lost += not ok; print("ok  " if ok else "FAIL", what, "" if ok else r[:300].replace("\n", " / "), flush=True); c.ask({"t": "go", "code": "wait(400); click('Go back'); wait('This is start'); wait(400)"}, limit=30)
c.close(); p.terminate(); print("FAILED" if lost else "ALL PASSED", f"{lost} of 24 lost"); sys.exit(bool(lost))
