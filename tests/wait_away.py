"""The user goes to a window of their own while words are waited for: they are still found in the window the work is in, when they come up there, and not taken from the user's. No model."""
import http.server, threading
from chain import *
class Late(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def do_GET(self): b = b"<title>Work</title><p>It begins</p><script>setTimeout(() => { document.title = 'Work done'; document.body.append('Harbour street') }, 5000)</script>"; self.send_response(200); self.send_header("Content-Type", "text/html"); self.send_header("Content-Length", str(len(b))); self.end_headers(); self.wfile.write(b)
srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Late); threading.Thread(target=srv.serve_forever, daemon=True).start(); u = f"http://127.0.0.1:{srv.server_port}/"; bad = 0
Core("--no-model", "--no-ui", "--no-voice").close(); q = subprocess.Popen(["/usr/bin/python3", "-u", REPO / "tests/pages/odd.py", "Notes to self"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL); mine = title("Notes to self")["id"]
p = other(sys.argv[1] if sys.argv[1:] else "firefox", u); title("Work"); c = Core("--no-model", "--no-ui", "--no-voice", env={"DIVE_WEB": ""}); time.sleep(1)
went = []
def away(): time.sleep(1.5); subprocess.run(["gdbus", "call", "--session", "--dest", "org.computerdive.Shell", "--object-path", "/org/computerdive/Shell", "--method", "org.computerdive.Shell.FocusWindow", str(mine)], capture_output=True); time.sleep(1); went[:] = [w["title"] for w in windows() if w["focused"]]
for q_, want in (("Harbour street", True), ("Harbour street", True), ("Notes to self", False)):
    c.ask({"t": "go", "code": "window('raise', 'Work'); wait(300); key('F5'); wait(700)"}); threading.Thread(target=away).start(); r = c.ask({"t": "go", "code": f"wait('{q_}', {{ms: 9000}})"}, limit=30)[0]["r"]
    ok = (f'"{q_}" is there' in r) == want and "Notes to self" in went; bad += not ok; print("ok  " if ok else "FAIL", q_, "| meanwhile in front:", went, "|", "" if ok else r[:300].replace("\n", " / "), flush=True)
c.close(); p.terminate(); q.kill(); print("FAILED" if bad else "ALL PASSED", bad); sys.exit(bool(bad))
