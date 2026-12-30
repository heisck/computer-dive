"""Half a sentence that comes in while the model is at a job waits for its rest, so that it is woken once with all of it; a whole sentence and a stop don't wait, and
nothing is lost. A job that was said to be done isn't asked about again. Stand-in models, no AI.      scripts/headless.sh python3 tests/halves.py"""
import http.server, re, threading
from lib import *
assert os.environ.get("DIVE_HEADLESS"), "run this through scripts/headless.sh"      # before anything is changed
told = []; judged = []; t0 = time.time(); T = lambda: round(time.time() - t0, 2)
def words(m): return m["content"] if isinstance(m["content"], str) else " ".join(p.get("text", "") for p in m["content"])
n = 0
def go(code): global n; n += 1; return {"tool_calls": [{"index": 0, "id": f"c{n}", "type": "function", "function": {"name": "go", "arguments": json.dumps({"code": code})}}]}
class Fake(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def out(self, kind, body): self.send_response(200); self.send_header("content-type", kind); self.end_headers(); self.wfile.write(body.encode())
    def do_GET(self): self.out("application/json", json.dumps({"data": [{"id": "fake"}]}))
    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["content-length"])))
        if body.get("tools"):
            new = []   # what it has not been answered about yet
            for m in reversed(body["messages"]):
                if m["role"] == "assistant": break
                new.append(words(m).split("\n\n<screen>")[0])
            new = "\n".join(reversed(new)); told.append((T(), new))
            d = go("wait(12000)") if "count slowly" in new and "still running" not in new else go("wait(1500); click('Subscribe'); done(); picture()") if "tidy up" in new else {"content": "-"}
        else:
            now = re.search(r'\nNow: "(.*)"$', [words(m) for m in body["messages"] if m["role"] == "user"][-1], re.S)[1]
            judged.append(now); d = {"content": "stop" if now.startswith("stop") else "you" if now == "my brother has a" else "go"}
        send = lambda v: f"data: {json.dumps(v)}\n\n"
        try: self.out("text/event-stream", send({"choices": [{"index": 0, "delta": d, "finish_reason": None}]}) + send({"choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}]}) + "data: [DONE]\n\n")
        except (BrokenPipeError, ConnectionResetError): pass
web = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Fake); threading.Thread(target=web.serve_forever, daemon=True).start()
cfg = pathlib.Path(os.environ["XDG_CONFIG_HOME"], "computer-dive"); cfg.mkdir(parents=True, exist_ok=True); (cfg / "settings.json").write_text(json.dumps({"brain": {"provider": "openai", "url": f"http://127.0.0.1:{web.server_port}/v1", "model": "fake"}}))
c = Core("--no-ui", "--no-voice", url=FIXTURE, env={"DIVE_EAR_MODEL": "", "DIVE_MODEL": "", "DIVE_PROVIDER": "", "DIVE_LEARN": "off"}); print(c.ready); v = c.connect("voice"); utt = 0; bad = 0
log = []; w = c.connect("ctl"); w.write('{"t":"watch"}\n'); w.flush()
threading.Thread(target=lambda: [log.append((T(), json.loads(l))) for l in w], daemon=True).start()
def check(name, ok, *x): global bad; bad += not ok; print("ok  " if ok else "FAIL", name, *x, flush=True)
def send(**m): v.write(json.dumps({"utt": utt, **m}) + "\n"); v.flush()
def part(text, final): send(t="partial", text=text); send(t="clause", text=text, final=final)
def sentence(): global utt; time.sleep(.6); utt += 1; return T()
def since(a, w): return [(round(at - a, 2), t) for at, t in told if at >= a and w in t]
def soon(f, s=8):
    end = time.time() + s
    while time.time() < end and not f(): time.sleep(.02)
    return f()

def busy():
    """A job that goes on by itself, which the model has begun."""
    a = sentence(); part("count slowly while I talk to you", True); soon(lambda: since(a, "count slowly")); time.sleep(.8)

busy()
a = sentence(); part("and also open the", False); time.sleep(.5); send(t="partial", text="settings page for me"); time.sleep(.5); part("settings page for me", True); soon(lambda: since(a, "settings page")); time.sleep(.5)
got = since(a, "open the"); check("half a sentence comes with its rest, once", len(got) == 1 and "and also open the settings page for me" in got[0][1] and "…" not in got[0][1] and got[0][0] < 1.6, got)
a = sentence(); part("then look at the first", False); soon(lambda: since(a, "the first")); got = since(a, "the first"); check("one with a pause after it comes as it is", len(got) == 1 and "…" in got[0][1] and 1.3 < got[0][0] < 2.5, got)
a = sentence(); part("and after that I want", False)
for i in range(16): time.sleep(.4); send(t="partial", text="and after that I want " + "really " * (i + 1))
got = since(a, "after that I want"); check("one that goes on and on comes after a few seconds", len(got) == 1 and 3.5 < got[0][0] < 5, got)
a = sentence(); part("write how many there are", True); soon(lambda: since(a, "how many"), 3); got = since(a, "how many"); check("a whole sentence comes at once", got and got[0][0] < .6, got)
a = sentence(); part("and the second half of it", False); time.sleep(.3); send(t="clause", text="", final=True); soon(lambda: since(a, "second half"), 3); got = since(a, "second half")
check("half a sentence that turns out to be all of it comes at once, as a whole", len(got) == 1 and "…" not in got[0][1] and got[0][0] < .9, got)
a = sentence(); part("now find me the", False); time.sleep(.3); b = sentence(); part("stop that", True)
halted = lambda: [at for at, m in log if m.get("t") == "halted" and at >= b]; soon(halted, 3); check("a stop halts at once", halted() and halted()[0] - b < .6, [h - b for h in halted()])
time.sleep(.6); got = since(a, "now find me the"); check("and what was begun to be said is told along with what comes next, once", len(got) == 1 and "stop that" in got[0][1], got)
time.sleep(2); check("never by itself", len(since(a, "now find me the")) == 1)

busy(); a = sentence(); part("stop", True); time.sleep(1)
a = sentence(); part("tidy up the page", True); soon(lambda: since(a, "tidy up")); time.sleep(.4)
b = sentence(); part("and that is nice", True); time.sleep(4); over = [m for at, m in log if m.get("t") == "goes on" and at >= a]
check("the words reached the model", bool(since(b, "that is nice")), since(a, ""))
check("a job that was said to be done isn't asked about again", not over and not since(a, "What was heard is dealt with"), over)
time.sleep(2)
a = sentence(); part("my brother has a", False); time.sleep(1); check("half a remark with nothing to begin with doesn't wake it", not since(a, "my brother"), since(a, "")); part("laptop and I want it faster", True); soon(lambda: since(a, "my brother"))
got = since(a, "my brother"); check("it comes with its rest, once", len(got) == 1 and "my brother has a laptop and I want it faster" in got[0][1], got); time.sleep(1)
a = sentence(); part("my brother has a", False); time.sleep(.5); send(t="clause", text="", final=True); soon(lambda: since(a, "my brother"), 3); got = since(a, "my brother"); check("nor is it lost when nothing follows", len(got) == 1 and got[0][0] < 1.2, got); time.sleep(1)
a = sentence(); n = len(judged)
for t in ("find me a red mug", "find me a red mug um", "find me a red mug um uh"): send(t="partial", text=t); time.sleep(.5)
check("the same words with an um more aren't judged again", len(judged) - n == 1, judged[n:])
c.close(); print("FAILED" if bad else "ALL PASSED", bad); sys.exit(bool(bad))
