"""What can't be taken back waits until the sentence that asks for it is over, and until the model has heard how it ended; all else is done meanwhile. Stand-in models, no AI."""
import http.server, threading
from lib import *
bad = 0; n = 0
def check(n, ok, *x): global bad; bad += not ok; print("ok  " if ok else "FAIL", n, *x, flush=True)
def words(m): return m["content"] if isinstance(m["content"], str) else " ".join(p.get("text", "") for p in m["content"])
def go(code): global n; n += 1; return [{"tool_calls": [{"index": 0, "id": f"c{n}", "type": "function", "function": {"name": "go", "arguments": json.dumps({"code": code})}}]}]
def plan(body):
    if not body.get("tools"): return [{"content": "you"}]
    last = " ".join(words(m) for m in body["messages"][1:][-2:])
    if "only the other one" in last: time.sleep(.5); return go("cancel(); click('Close dialog'); done()")
    if "clear it out" in last and "still running" not in last: return go("click('Subscribe'); click('Delete'); done()")
    return [{"content": "-"}]
class Fake(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def do_GET(self): self.send_response(200); self.send_header("content-type", "application/json"); self.end_headers(); self.wfile.write(b'{"data": [{"id": "fake"}]}')
    def do_POST(self):
        d = plan(json.loads(self.rfile.read(int(self.headers["content-length"])))); self.send_response(200); self.send_header("content-type", "text/event-stream"); self.end_headers()
        try:
            for x in [*({"choices": [{"index": 0, "delta": x, "finish_reason": None}]} for x in d), {"choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}]}]: self.wfile.write(f"data: {json.dumps(x)}\n\n".encode())
            self.wfile.write(b"data: [DONE]\n\n")
        except (BrokenPipeError, ConnectionResetError): pass
web = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Fake); threading.Thread(target=web.serve_forever, daemon=True).start()
cfg = pathlib.Path(os.environ["XDG_CONFIG_HOME"], "computer-dive"); cfg.mkdir(parents=True, exist_ok=True); (cfg / "settings.json").write_text(json.dumps({"brain": {"provider": "openai", "url": f"http://127.0.0.1:{web.server_port}/v1", "model": "fake"}}))
c = Core("--no-ui", "--no-voice", url=FIXTURE, env={"DIVE_EAR_MODEL": "", "DIVE_MODEL": "", "DIVE_PROVIDER": ""}); print(c.ready); v = c.connect("voice"); utt = 0
def hear(text, final): v.write(json.dumps({"t": "partial", "utt": utt, "text": text}) + "\n"); v.write(json.dumps({"t": "clause", "utt": utt, "seq": 0 if not final else 1, "text": text, "final": final}) + "\n"); v.flush()
def keep_talking(s):
    end = time.time() + s; i = 0
    while time.time() < end: i += 1; v.write(json.dumps({"t": "partial", "utt": utt, "text": "and uh " + "well " * i}) + "\n"); v.flush(); time.sleep(.25)
every = set()
def out(): l = [l for l in c.look()["r"].splitlines() if l.startswith("- ")]; every.update(l); return l
def until(w, limit=6):
    end = time.time() + limit
    while time.time() < end and not any(w in l for l in out()): time.sleep(.05)
    return any(w in l for l in out())
print("  at first", out()); utt = 1; hear("okay so clear it out", False); check("what does no harm is done at once", until("- sub")); keep_talking(2); check("the rest waits while they talk", not any("delete" in l.lower() for l in out()), out())
hear("please", True); check("and is done when they have finished", until("- del"), out()); time.sleep(1)
c.act({"do": "click", "on": "Subscribe"}); out(); every.clear(); utt = 2; hear("now clear it out", False); until("- sub"); keep_talking(1); hear("no only the other one", True)
check("a change of mind at the end comes in time", until("- closed"), out()); time.sleep(1); out(); check("and the first thing is never done", "- deleted" not in every, every)
c.close(); print("FAILED" if bad else "ALL PASSED", bad); sys.exit(bool(bad))
