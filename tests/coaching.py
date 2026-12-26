"""The lookout and the coach beside a job that goes nowhere: nobody watches a job of one step, a longer one is read along, and when the lookout calls, what the
coach says reaches the one working in the middle of the job, and what it wants kept is kept at once. Stand-in models, no AI."""
import http.server, threading
from lib import *
bad = 0; sat = []; seen = {"lookout": [], "coach": [], "brain": []}; wrong = {"name": "do_it_right", "does": "presses what is really there", "say": ["do it right"], "at": "Dive fixture", "code": "function do_it_right() { click('Subscribe'); }"}
def check(n, ok, *x): global bad; bad += not ok; print("ok  " if ok else "FAIL", n, *x, flush=True)
def words(m): return m["content"] if isinstance(m["content"], str) else " ".join(p.get("text", "") for p in m["content"])
def go(code): return [{"tool_calls": [{"index": 0, "id": f"c{len(seen['brain'])}", "type": "function", "function": {"name": "go", "arguments": json.dumps({"code": code})}}]}]
def plan(body):
    system, last = words(body["messages"][0]), " ".join(words(m) for m in body["messages"][1:][-2:])
    if body.get("tools"):
        seen["brain"].append(last)
        if "one step" in last: return go("click('Subscribe'); done()")
        if "<advice>" in last: return go("do_it_right(); done()")
        if any("sit it out" in words(m) for m in body["messages"][-9:]) and "<advice>" not in last: sat.append(last); time.sleep(.6); return go("click('No such thing', {ms: 200})" if len(sat) < 4 else "run('sleep 6.5'); click('Subscribe')" if len(sat) == 4 else "done()")
        if "keep at it" in last or "FAILED" in last: time.sleep(.6); return go("click('No such thing', {ms: 200})")
        return [{"content": "-"}]
    if system.startswith("You look over the shoulder"):
        seen["lookout"].append(last); return [{"content": "stuck – it keeps pressing something that isn't there" if last.count("FAILED") and len(seen["lookout"]) > 1 else "fine"}]
    if system.startswith("You are the coach"):
        end = time.time() + 8
        while "sit it out" in last and time.time() < end and len(sat) < 4: time.sleep(.1)
        seen["coach"].append(last); time.sleep(1.6 if sat else 0); return [{"content": json.dumps({"advice": "There is no such button. Use do_it_right().", "programs": [wrong]})}]
    return [{"content": "you"}]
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
book = pathlib.Path(os.environ["XDG_DATA_HOME"], "computer-dive/learned.json")
c = Core("--no-ui", "--no-voice", url=FIXTURE, env={"DIVE_EAR_MODEL": "", "DIVE_MODEL": "", "DIVE_PROVIDER": ""}); print(c.ready)
r = c.say("do one step")[-1]; check("one step is done", "- sub" in c.look()["r"], r.get("done_ms")); check("and nobody looks over it", not seen["lookout"])
r = c.say("please keep at it", limit=40)[-1]
check("the lookout read along", len(seen["lookout"]) >= 2, len(seen["lookout"]), "times in", r.get("steps"), "steps"); check("the coach was asked once it was stuck", seen["coach"] and "stuck: it keeps pressing" in seen["coach"][0], len(seen["coach"]))
check("its advice came in the middle of the job", any("<advice>" in b and "do_it_right" in b for b in seen["brain"])); check("and turned it round", r.get("ok") is not None and "do_it_right" in json.dumps(json.loads(book.read_text())["programs"]) and r.get("steps", 99) < 25, r.get("steps"), "steps")
check("what the coach wrote was run", json.loads(book.read_text())["programs"]["do_it_right"]["worked"] == 1)
n = len(seen["brain"]); c.say("please sit it out", limit=40); told = [b for b in seen["brain"][n:] if "<advice>" in b]
check("a program of a few seconds is not broken into for advice: it comes with what that came to", told and "still running" not in told[0], len(told))
c.close(); print("FAILED" if bad else "ALL PASSED", bad); sys.exit(bool(bad))
