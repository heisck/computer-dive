"""The OpenAI-compatible provider against a small fake model server, with the real core and desktop. No AI account needed.
    scripts/headless.sh python3 tests/openai.py"""
import http.server, threading
from lib import *

asked, dropped, KEY = [], [], "test-key-not-a-secret"

def call(i, name, args, index=0):
    return [{"tool_calls": [{"index": index, "id": i, "type": "function", "function": {"name": name, "arguments": ""}}]}] + [
        {"tool_calls": [{"index": index, "function": {"arguments": args[n:n + 9]}}]} for n in range(0, len(args), 9)]

def plan(body):
    """What the fake model says next: (deltas, seconds between them)."""
    msgs = body["messages"]; last = msgs[-1]
    if not body.get("tools"):  # the listener
        return [{"content": "you"}], 0
    said = next((m["content"] for m in reversed(msgs) if m["role"] == "user" and isinstance(m["content"], str)), "")
    said = said.split("\n\n<screen>")[0]
    if last["role"] == "tool" or (last["role"] == "user" and (isinstance(last["content"], list) or "can't see" in last["content"])):
        return [{"content": "-"}], 0
    if "sam thing" in said:  # one call whose second half arrives late, so the first action must not wait for it
        args = json.dumps({"code": "type('Your name', 'sam');\nclick('Subscribe');\nlog('that is all of it, and some more to write')"})
        d = call("c1", "go", args); half = len(d) * 3 // 4
        return d[:half] + [None] + d[half:], 0
    if "two things" in said:
        return call("c2", "go", json.dumps({"code": "click('First card')"})) + call("c3", "go", json.dumps({"code": "see().length"}), 1), 0
    if "picture" in said:
        return call("c4", "go", '{"code": "picture()"}'), 0
    if "slowly" in said:
        return [{"content": "word "}] * 200, 0.1
    if "wait for more" in said:
        return [{"content": "o"}] + [{"content": ""}] * 15 + [{"content": "k"}], 0.1
    if "also this" in said:
        return [{"content": "got both"}], 0
    return [{"content": "-"}], 0

class Fake(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def reply(self, code, v):
        self.send_response(code); self.send_header("content-type", "application/json"); self.end_headers(); self.wfile.write(json.dumps(v).encode())
    def do_GET(self):
        self.reply(200, {"data": [{"id": "fake-model"}]})
    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["content-length"])))
        if self.headers.get("authorization") != f"Bearer {KEY}":
            return self.reply(401, {"error": {"message": "Incorrect API key " + self.headers.get("authorization", "")}})
        asked.append(body)
        if "blind" in body["model"] and any(isinstance(m.get("content"), list) for m in body["messages"]):
            return self.reply(400, {"error": {"message": "this model does not support image input"}})
        deltas, pause = plan(body)
        self.send_response(200); self.send_header("content-type", "text/event-stream"); self.end_headers()
        def send(v): self.wfile.write(f"data: {json.dumps(v)}\n\n".encode()); self.wfile.flush()
        try:
            for d in deltas:
                if d is None: time.sleep(1.5); continue
                send({"choices": [{"index": 0, "delta": d, "finish_reason": None}]}); time.sleep(pause)
            send({"choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}]})
            send({"choices": [], "usage": {"prompt_tokens": 1000, "completion_tokens": 5}})
            self.wfile.write(b"data: [DONE]\n\n")
        except (BrokenPipeError, ConnectionResetError):
            dropped.append(time.time())

server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Fake)
threading.Thread(target=server.serve_forever, daemon=True).start()
url = f"http://127.0.0.1:{server.server_port}/v1"
fails = 0
def check(n, good, *x):
    global fails; fails += not good; print("ok  " if good else "FAIL", n, *("" if good else x), flush=True)
def start(*more, key=KEY):
    cfg = pathlib.Path(os.environ["XDG_CONFIG_HOME"]) / "computer-dive"; cfg.mkdir(parents=True, exist_ok=True)
    (cfg / "settings.json").write_text(json.dumps({"brain": {"provider": "openai", "url": url, "key_env": "FAKE_KEY"}}))
    return Core(*more, "--no-ui", "--no-voice", url=FIXTURE, env={"FAKE_KEY": key})
def tools_of(body): return [t["function"]["name"] for t in body.get("tools", [])]
def page(): return c.look()["r"]
def to_brain(since=0): return [b for b in asked[since:] if b.get("tools")]

c = start()  # the server lists exactly one model, so none needs to be named
brain_asks = [b for b in asked if b.get("tools")]
check("the one model is picked, tools are sent", brain_asks and brain_asks[0]["model"] == "fake-model" and tools_of(brain_asks[0]) == ["go"], [b["model"] for b in asked])
r = c.say("now do the sam thing for me"); t = r[-1]
check("acts run while the call is still being written", "- sub" in page() and t.get("first_act_ms", 9e9) < 1200 < t.get("done_ms", 0), t)
check("the result goes back to the model", any(m["role"] == "tool" and "<screen>" in m["content"] for m in to_brain()[-1]["messages"]), to_brain()[-1]["messages"][-2:])
r = c.say("do two things"); t = r[-1]; results = [m["tool_call_id"] for m in to_brain()[-1]["messages"] if m["role"] == "tool"]
check("parallel calls are both answered, in order", results[-2:] == ["c2", "c3"] and "- card1" in page() and not t.get("error"), results, t)
r = c.say("show me a picture")
check("a picture goes to the model as an image", any(p.get("type") == "image_url" and p["image_url"]["url"].startswith("data:image/jpeg;base64,") for m in to_brain()[-1]["messages"] if isinstance(m.get("content"), list) for p in m["content"]), [m["role"] for m in to_brain()[-1]["messages"]])

f = c.connect("ctl"); f.write(json.dumps({"t": "text", "text": "wait for more"}) + "\n"); f.flush(); time.sleep(0.6); n = len(asked)
g = c.connect("ctl"); g.write(json.dumps({"t": "text", "text": "and also this"}) + "\n"); g.flush()
for l in f:
    v = json.loads(l)
    if v.get("t") == "end": break
    turn = v
later = [m["content"] for b in to_brain(n) for m in b["messages"] if m["role"] == "user" and isinstance(m["content"], str)]
check("something said mid-turn reaches the next step of the same turn", any("and also this" in x for x in later) and turn.get("reply") == "got both", turn, later[-2:])

f = c.connect("ctl"); f.write(json.dumps({"t": "text", "text": "talk slowly"}) + "\n"); f.flush(); time.sleep(1.2); n = time.time(); c.ask({"t": "stop"}); time.sleep(1)
check("stop closes the connection", bool(dropped) and dropped[-1] - n < 1, dropped)
r = c.say("say nothing"); check("and the next request is taken", not r[-1].get("error") and r[-1].get("reply") == "-", r)
check("the history keeps its roles in order", all(not (a["role"] == b["role"] == "assistant") for a, b in zip(to_brain()[-1]["messages"], to_brain()[-1]["messages"][1:])))
c.close()

c = start("--model", "blind-model"); r = c.say("show me a picture"); t = r[-1]
check("a server that refuses pictures is told without one", not t.get("error") and any(m.get("content") == "(this model can't see pictures)" for m in to_brain()[-1]["messages"]), t)
c.close()

c = start("--model", "fake-model", key="wrong-key-value"); said = []
threading.Thread(target=lambda: [said.append(json.loads(l)) for l in c.ui], daemon=True).start()
c.say("anything"); time.sleep(0.5); why = " ".join(m.get("text", "") for m in said if m.get("t") == "say")
check("a wrong key is said clearly and never shown", "401" in why and "check the key" in why and "wrong-key-value" not in why, why)
c.close(); server.shutdown()
print("FAILED" if fails else "ALL PASSED", fails); sys.exit(bool(fails))
