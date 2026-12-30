"""Words the AI writes between two steps of its work are never seen, not even for a moment; its answer at the end is, and so is the answer to a question they put to it meanwhile, which
gets its end at once instead of standing there without its last word. bench/fake-claude.py stands in for the model; no AI is used."""
import threading
from lib import *
fake = pathlib.Path(os.environ["XDG_RUNTIME_DIR"], "fake"); fake.mkdir(); (fake / "claude").symlink_to(REPO / "bench/fake-claude.py"); log = fake / "log"; log.write_text(""); bad = 0
END = "Both files are gone from the chat."; LONG = "Here is the whole list of what there is to know about it. " * 9
(fake / "asks.json").write_text(json.dumps({"how far": [{"say": "Halfway, two of the four are done."}, "log('on')", 1.5, {"say": END}], "whole list": ["log('one')", 1, {"say": LONG.strip()}],
    "the talkative job": ["log('one')", 1, {"say": "The menu is open, a Delete option is there."}, "log('two')", 1, {"say": "Both selected. Confirming now."}, "log('three')", 1, {"say": END}],
    "the long job": ["log('one')", 6, "log('two')"]}))
c = Core("--no-ui", "--no-voice", url=FIXTURE, env={"DIVE_LEARN": "off", "FAKE_CLAUDE": str(fake), "PATH": f"{fake}:{os.environ['PATH']}"}); v = c.connect("voice"); utt = 0; shown = []
threading.Thread(target=lambda: [shown.append((time.time(), json.loads(l))) for l in c.ui], daemon=True).start()
def check(ok, *what): global bad; bad += not ok; print("ok  " if ok else "FAIL", *what, flush=True)
def until(f, limit=15):
    end = time.time() + limit
    while time.time() < end and not f(): time.sleep(.02)
    return f()
def sentence(text):
    global utt; utt += 1
    for m in ({"t": "partial"}, {"t": "clause", "final": True}): v.write(json.dumps({"utt": utt, "text": text, **m}) + "\n")
    v.flush(); return time.time()
def told(t):
    """What came of the words since then: each text as it stood when it ended, was taken back, or was left."""
    out = []
    for at, m in shown:
        if at < t or m.get("t") not in ("say", "say_delta", "erase"): continue
        if m["t"] == "say_delta": out.append(["left", m["text"], at]) if m.get("start") else out[-1].__setitem__(1, out[-1][1] + m["text"]); out[-1][2] = at
        elif out and out[-1][0] == "left" and m["t"] == "say": out[-1][:] = ["said", m["text"], at - out[-1][2]]
        elif m["t"] == "say": out.append(["said", m["text"], 0])
        elif out and out[-1][0] == "left": out[-1][0] = "taken back"
    return out
steps = lambda: sum(m["sent"] == "step" for m in map(json.loads, log.read_text().splitlines()))
time.sleep(2)
for _ in range(3):
    t = sentence("please do the talkative job"); until(lambda: any(x[1] == END for x in told(t))); time.sleep(.3); got = told(t); check([x[:2] for x in got] == [["said", END]], "one message, at the end:", got); time.sleep(1)
    n = steps(); t = sentence("please do the long job"); until(lambda: steps() >= n + 2); time.sleep(.8); t = sentence("how far are you"); until(lambda: any(x[1] == END for x in told(t))); time.sleep(.3); got = told(t)
    check([x[:2] for x in got] == [["said", "Halfway, two of the four are done."], ["said", END]] and got[0][2] < .3, "a question on the way is answered, and that answer has its end:", got); time.sleep(1)
t = sentence("give me the whole list"); until(lambda: any(x[0] == "said" for x in told(t)), 20); first = next(at for at, m in shown if at >= t and m.get("t") == "say_delta"); done = next(at for at, m in shown if at >= first and m.get("t") == "say")
check(done - first > .5, f"a long answer is written as it comes, {done - first:.1f} s before it is whole")
print("ALL PASSED" if not bad else f"FAILED {bad}"); c.close(); sys.exit(bool(bad))
