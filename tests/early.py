"""Hearing in the real core, with a stand-in for the voice part and for the models: beginning on a sentence that is still being said, what was left out coming along later,
what the listener is told, and `talking` ending whatever happens. No AI needed.      scripts/headless.sh python3 tests/early.py"""
import http.server, re, threading
from lib import *
judged, told, KEY = [], [], "test-key-not-a-secret"

def verdict(now):
    """What the fake listener makes of the words heard so far."""
    if "neighbour" in now: return "room"
    if "blue ones" in now: return "more"
    return "go" if len(now.split()) > 3 else "you" if now.split()[0] in ("find", "sort", "write") else "more"

class Fake(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def do_GET(self): self.out("application/json", json.dumps({"data": [{"id": "fake-model"}]}))
    def out(self, kind, body): self.send_response(200); self.send_header("content-type", kind); self.end_headers(); self.wfile.write(body.encode())
    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["content-length"]))); last = [m["content"] for m in body["messages"] if m["role"] == "user" and isinstance(m["content"], str)][-1]
        if body.get("tools"): told.append((T(), last.split("\n\n<screen>")[0])); say = "Four of them." if "how many" in last else "-"
        else: judged.append((T(), last)); say = verdict(re.search(r'\nNow: "(.*)"$', last, re.S)[1])
        send = lambda v: f"data: {json.dumps(v)}\n\n"
        self.out("text/event-stream", send({"choices": [{"index": 0, "delta": {"content": say}, "finish_reason": None}]}) + send({"choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}]}) + send({"choices": [], "usage": {"prompt_tokens": 9, "completion_tokens": 1}}) + "data: [DONE]\n\n")

t0 = time.time(); T = lambda: round(time.time() - t0, 2)
server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Fake); threading.Thread(target=server.serve_forever, daemon=True).start()
cfg = pathlib.Path(os.environ["XDG_CONFIG_HOME"]) / "computer-dive"; cfg.mkdir(parents=True, exist_ok=True)
(cfg / "settings.json").write_text(json.dumps({"brain": {"provider": "openai", "url": f"http://127.0.0.1:{server.server_port}/v1", "key_env": "FAKE_KEY"}}))
c = Core("--no-ui", "--no-voice", url=FIXTURE, env={"FAKE_KEY": KEY}); print(c.ready); fails = 0
def check(n, good, *x): global fails; fails += not good; print("ok  " if good else "FAIL", n, *x, flush=True)
log = []; w = c.connect("ctl"); w.write('{"t":"watch"}\n'); w.flush()
threading.Thread(target=lambda: [log.append((T(), json.loads(l))) for l in w], daemon=True).start()

class Voice:
    """As voice/dive_voice.py: says the words one by one, and hands over what is certain when the core asks for it."""
    def __init__(self):
        self.s = socket.socket(socket.AF_UNIX); self.s.connect(c.dir + "/core.sock"); self.f = self.s.makefile("rw"); self.send(t="hello", role="voice", token=open(c.dir + "/token").read())
        self.utt = 0; self.words = []; self.sent = 0; self.cuts = 0; threading.Thread(target=self.listen, daemon=True).start()
    def send(self, **m): self.f.write(json.dumps(m) + "\n"); self.f.flush()
    def listen(self):
        for l in self.f:
            m = json.loads(l)
            if m["t"] == "cut" and m["utt"] == self.utt and len(self.words) - 1 - self.sent > 2: n = len(self.words) - 1; self.cuts += 1; self.clause(n, False, cut=True)
    def clause(self, n, final, **more): text = " ".join(self.words[self.sent:n]); self.sent = n; self.send(t="clause", utt=self.utt, text=text, final=final, **more)
    def say(self, text, pace=.25, end=True, all_sent=False):
        time.sleep(.6); self.utt += 1; self.words, self.sent = [], 0; a = T()  # what came before has been seen to
        for x in text.split(): time.sleep(pace); self.words.append(x); self.send(t="partial", utt=self.utt, text=" ".join(self.words))
        time.sleep(.15)
        if all_sent: self.sent = len(self.words)
        if end: self.clause(len(self.words), True)
        return a, T()
talking = lambda a=0: [(at, m["on"]) for at, m in log if m["t"] == "talking" and at >= a]
new = lambda a: [t for at, t in told if at >= a]
def until(f, s=6):
    end = time.time() + s
    while time.time() < end:
        if (r := f()): return r
        time.sleep(.02)
v = Voice(); time.sleep(.5)

a, e = v.say("find me a cheap flight to Kumasi that leaves on Friday morning before nine"); until(lambda: any("nine" in x for x in new(a))); got = [(at, t) for at, t in told if at >= a]
check("begins while the sentence is being said", got and got[0][0] < e - 1 and got[0][1].endswith("…"), got[:1], "said until", e)
check("the rest comes along, nothing twice", " ".join(t.split(") ")[-1].removesuffix(" …") for _, t in got) == " ".join(v.words), [t for _, t in got])
on = talking(a); check("`talking` from the first verdict to the end of the sentence", [x for _, x in on] == [True, False] and on[0][0] < e - 1 and on[1][0] >= e - .3, on)

a, e = v.say("the neighbour has a new car"); time.sleep(.8); check("talk between people goes nowhere", not new(a) and not talking(a), new(a), talking(a))
a, e = v.say("no the blue ones"); time.sleep(.8); check("nor does what nobody can tell yet", not new(a), new(a))
a, e = v.say("sort the shirts by colour please"); until(lambda: new(a)); time.sleep(.5); check("until it turns out to belong to something", any("perhaps meant for you" in t and "no the blue ones" in t for t in new(a)), new(a))
a, e = v.say("write how many there are"); until(lambda: any("how many" in t for t in new(a))); time.sleep(.6); check("and only once", not any("blue ones" in t for t in new(a)), new(a))

# Heard better at the end: that takes the place of what went before, and nothing of the other words is left.
def misheard(first, rest, whole, gap=0.0):
    time.sleep(.8); v.utt += 1; a = T(); v.send(t="partial", utt=v.utt, text=first); time.sleep(.2); v.send(t="clause", utt=v.utt, text=first, final=False); time.sleep(gap)
    v.send(t="clause", utt=v.utt, text=rest, final=True, whole=whole); return a
a = misheard("find me the wiki PDA page now", "about Kumasi", "find me the Wikipedia page about Kumasi", 1.2); until(lambda: any("Wikipedia" in t for t in new(a)), 4); time.sleep(.5)
check("a sentence heard better at its end reaches the model as that, once", sum("find me the Wikipedia page about Kumasi" in t for t in new(a)) == 1 and not any(t.startswith("about Kumasi") for t in new(a)), new(a))
a = misheard("the neighbour throws a", "", "sort the drawings by date please", .6); until(lambda: new(a), 4); time.sleep(.5)
check("also when its beginning seemed not meant for us", any("sort the drawings by date please" in t for t in new(a)) and not any("neighbour" in t.split("Heard shortly before")[0] for t in new(a)), new(a))
time.sleep(.6); v.utt += 1; a = T(); v.send(t="partial", utt=v.utt, text="write the second half begins", behind=True); v.send(t="clause", utt=v.utt, text="write the second half begins", final=True, behind=True); until(lambda: [1 for at, _ in judged if at >= a], 4); time.sleep(.3)
check("the listener is told that words were much quieter", any("much quieter" in j for at, j in judged if at >= a), [j[:200] for at, j in judged if at >= a][:1])
a, e = v.say("sort these by size please"); time.sleep(.5); check("and only of those", not any("much quieter" in j for at, j in judged if at >= a), len([1 for at, _ in judged if at >= a]))

a, e = v.say("now the second one"); last = judged[-1][1]; print("   the listener is told:", *last.splitlines(), sep="\n      ")
check("the listener is told what was said and shown, without verdicts", all(x in last for x in ('heard: "sort the shirts', 'heard: "the neighbour', 'it showed: "Four of them."', '\nNow: "now the second one"')) and "not to the assistant" not in last and last.count("second one") == 1)
sys.path.insert(0, str(REPO / "tests")); from hearing import message
now, lately = re.search(r'\nNow: "(.*)"$', last)[1], [(int(s), "showed" if k == "it showed" else "heard", t) for s, k, t in re.findall(r'^- (\d+) s ago, (it showed|heard): "(.*)"$', last, re.M)]
check("just as tests/hearing.py puts it", message(last.split("\n")[0][7:], lately, now) == last)

a, e = v.say("find the longest river in the world for me", all_sent=True); until(lambda: talking(a)[-1:] and not talking(a)[-1][1]); check("a sentence that ends in nothing new ends too", [x for _, x in talking(a)] == [True, False] and talking(a)[-1][0] - e < 1, talking(a), new(a)[-1:])
a, e = v.say("find the tallest tower in the world for me", end=False); r = until(lambda: talking(a)[-1:] and not talking(a)[-1][1], 8); check("one whose end never comes holds nothing up for long", r and talking(a)[-1][0] - e < 6, talking(a), "last word", e)
a, e = v.say("find the deepest lake in the world for me", end=False); on = bool(talking(a)) and talking(a)[-1][1]; b = T(); v.s.shutdown(socket.SHUT_RDWR); r = until(lambda: not talking(a)[-1][1], 3); check("nor does a voice part that is gone", on and r and talking(a)[-1][0] - b < 1, talking(a), "gone at", b)
print("   cuts asked for:", v.cuts); c.close(); print("FAILED" if fails else "ALL PASSED", fails); sys.exit(bool(fails))
