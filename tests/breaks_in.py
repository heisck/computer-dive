"""What they say while the model thinks about its next step reaches it at once, and it goes on with its job; a remark doesn't disturb it, and the bead shows once a sentence that
it heard. An "um" behind something harmless holds nothing up, and doesn't make it be judged again. bench/fake-claude.py stands in for the model; no AI is used."""
import threading
from lib import *
fake = pathlib.Path(os.environ["XDG_RUNTIME_DIR"], "fake"); fake.mkdir(); (fake / "claude").symlink_to(REPO / "bench/fake-claude.py"); log = fake / "log"; log.write_text(""); bad = 0
(fake / "asks.json").write_text(json.dumps({"make it bigger": ["scroll(1)"], "the long job": ["log('one')", 6, "log('two')"]}))
c = Core("--no-ui", "--no-voice", url=FIXTURE, env={"DIVE_LEARN": "off", "FAKE_CLAUDE": str(fake), "PATH": f"{fake}:{os.environ['PATH']}"}); v = c.connect("voice"); utt = 0; seen = []; shown = []; back = []
def follow(f, into): threading.Thread(target=lambda: [into.append((time.time(), json.loads(l))) for l in f], daemon=True).start()
w = c.connect("ctl"); w.write('{"t":"watch"}\n'); w.flush(); follow(w, seen); follow(c.ui, shown); follow(v, back)
def check(ok, *what): global bad; bad += not ok; print("ok  " if ok else "FAIL", *what, flush=True)
def lines(kind): return [m for m in map(json.loads, log.read_text().splitlines()) if m["sent"] == kind]
def until(f, limit=8):
    end = time.time() + limit
    while time.time() < end and not f(): time.sleep(.02)
    return f()
def send(**m): v.write(json.dumps({"utt": utt, **m}) + "\n"); v.flush()
def sentence(text): global utt; utt += 1; send(t="partial", text=text); send(t="clause", text=text, final=True); return time.time()
def at_it(n):
    """It is thinking about its second step."""
    sentence("please do the long job"); until(lambda: len(lines("step")) >= n + 2); time.sleep(.8)
asked = lambda text: [a for a in lines("ask") if text in a["last"]]
time.sleep(2)
for i in range(3):
    n = len(lines("step")); k = len(asked("make it bigger")); at_it(n); t = sentence("and make it bigger"); until(lambda: len(asked("make it bigger")) > k); took = time.time() - t
    check(len(asked("make it bigger")) == k + 1 and took < 1.5, f"told while it thinks: {took * 1000:.0f} ms"); check(len(lines("broken")) == i + 1, "by cutting its thinking short"); check("long job" in asked("make it bigger")[-1]["last"], "and the job in hand isn't forgotten")
    nods = [x for x in shown if x[1].get("t") == "nod" and x[0] >= t - .1]; check(len(nods) == 1, "the bead showed once that it heard:", len(nods)); time.sleep(2)
utt += 1; n = len(back); send(t="partial", text="scroll down"); time.sleep(.3); early = [m for _, m in back[n:] if m.get("t") == "cut"]; send(t="partial", text="scroll down um"); until(lambda: any(m.get("t") == "cut" for _, m in back[n:]), 2)
check([m.get("sure") for _, m in back[n:] if m.get("t") == "cut"][:1] == [True] and not early, "an um behind something harmless ends the wait for more:", back[n:])
print("ALL PASSED" if not bad else f"FAILED {bad}"); c.close(); sys.exit(bool(bad))
