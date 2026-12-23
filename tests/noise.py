"""A long job while people talk and the recogniser makes words out of noise. noise.py <family|video|scraps> [model] [--audio]
The job must reach its end without being halted, without a word about noise or being interrupted, a question in between is answered, and what
is shown stays long enough to read. Then a real "stop" must still stop. Words arrive at speaking pace.
With --audio they are spoken into a simulated room with a cafeteria in it, and the real voice part listens: first make the clips with voice/tests/make_talk.py.
The session log is kept in tests/logs/."""
import re, shutil, threading
from lib import *
kind = sys.argv[1]; model = next((a for a in sys.argv[2:] if a[0] != "-"), "sonnet")
SAY = json.loads((REPO / "tests/talk.json").read_text()); TALK = SAY[kind]
AUDIO = "--audio" in sys.argv; CLIPS = pathlib.Path.home() / ".cache/computer-dive/talk"
if AUDIO:
    # A speaker nobody hears is the room, and what is said in it is the microphone's. The real voice part listens.
    sh = lambda *a: subprocess.run(a, check=True, capture_output=True, text=True).stdout
    sh("pactl", "load-module", "module-null-sink", "sink_name=room"); sh("pactl", "set-default-source", "room.monitor")
    noise = subprocess.Popen(["sh", "-c", f'while paplay --device=room "{CLIPS}/noise.wav"; do :; done'])
c = Core("--model", model, *([] if AUDIO else ["--no-voice"]), url=(REPO / "tests/pages/quiz.html").as_uri()); print(c.ready); fails = 0; t0 = time.time(); T = lambda: time.time() - t0
log, says = [], []; w = c.connect("ctl"); w.write('{"t":"watch"}\n'); w.flush()
def reader(f, to):
    for l in f: to.append((T(), json.loads(l)))
threading.Thread(target=reader, args=(w, log), daemon=True).start(); threading.Thread(target=reader, args=(c.ui, says), daemon=True).start()
v = c.connect("voice"); utt = 0; lock = threading.Lock(); quiet = threading.Event()
def speak(text, pace=.28):
    global utt
    if AUDIO:
        # The user may well talk over the others.
        utt += 1; name = next((k for k, x in SAY["user"].items() if x == text), None) or f"{kind}-{TALK.index(text)}"; a = T()
        sh("paplay", "--device=room", f"{CLIPS}/{name}.wav"); return a, T()
    with lock:
        utt += 1; words = []; a = T()
        for x in text.split(): time.sleep(pace); words.append(x); v.write(json.dumps({"t": "partial", "utt": utt, "text": " ".join(words)}) + "\n"); v.flush()
        v.write(json.dumps({"t": "clause", "utt": utt, "seq": 0, "text": text, "final": True}) + "\n"); v.flush(); return a, T()
def check(n, good, *x): global fails; fails += not good; print("ok  " if good else "FAIL", n, *x, flush=True)
def title(): return c.look()["r"].splitlines()[0]
def shown(a=0): return [(at, m) for at, m in says if at >= a and m["t"] == "say"]
def halts(a=0): return [round(at, 1) for at, m in log if at >= a and m["t"] == "halted"]
def background():
    i = 0
    while not quiet.is_set(): speak(TALK[i % len(TALK)]); i += 1; quiet.wait(.9)
if AUDIO:
    while not any(m["t"] == "level" for _, m in says): time.sleep(.2)  # the speech model loads
    time.sleep(1)
speak(SAY["user"]["play"]); a = T(); threading.Thread(target=background, daemon=True).start()
asked, end = None, time.time() + 105; best = ""
while time.time() < end:
    t = title(); best = t or best
    if "You won" in t: break
    if not asked and re.search(r"Round ([6-9]|1\d)", t): asked = speak(SAY["user"]["ask"])
    time.sleep(.7)
took = T() - a; check("the game is won in spite of the talk", "You won" in best, best[:60], f"{took:.0f} s, {utt} things said meanwhile"); check("never halted", not halts(), halts())
time.sleep(3); words = [m["text"] for _, m in shown()]; check("nothing about noise, being interrupted or going on", not re.search(r"noise|background|microphone|\bmic\b|mute|interrupt|say continue|tell me to|should I (go on|continue|keep)|ignor|talking to me", " ".join(words), re.I), words)
if asked: r = [(at, m["text"]) for at, m in shown(asked[0])]; check("the question is answered", bool(r) and bool(re.search(r"\d|round|six|seven|eight|nine|ten", r[0][1], re.I)), r[:1], f"{r[0][0] - asked[1]:.1f} s after it" if r else "")
unasked = [m["text"] for at, m in shown() if re.search(r"\d+ (of|out of|/) ?20|round|half ?way|so far|to go", m["text"], re.I) and not (asked and asked[0] <= at <= asked[0] + 15)]; check("nothing about how far it is unless asked", not unasked, unasked)
check("answers are short", all(len(x.split()) <= 15 for x in words), max((len(x.split()) for x in words), default=0), "words at most")
gone = [(shown()[i][1]["text"], shown()[i + 1][0] - shown()[i][0]) for i in range(len(shown()) - 1)]; check("each could be read", all(s >= min(15, 1 + .25 * len(x.split())) for x, s in gone), [(x[:30], round(s, 1)) for x, s in gone])
# And the real thing, with the talk still going on.
c.ask({"t": "go", "code": f"open('{(REPO / 'tests/pages/quiz.html').as_uri()}')"}); speak(SAY["user"]["again"]); until = time.time() + 25
while time.time() < until and not re.search(r"Round [3-9]", title()): time.sleep(.4)
b, e = speak(SAY["user"][f"stop-{kind}"]); time.sleep(6 if AUDIO else 4); h = halts(b); n = title(); time.sleep(3)
idle = not c.ask({"t": "busy"})[0]["busy"]; check("a real stop stops it", "Round" in n and title() == n and (bool(h) or idle), f"{h[0] - e:.1f} s after the last word" if h else "by the model itself" if idle else "", n[:40]); quiet.set()
logs = REPO / "tests/logs"; logs.mkdir(exist_ok=True)
for f in pathlib.Path(os.environ["XDG_STATE_HOME"], "computer-dive/sessions").glob("*.jsonl"): shutil.copy(f, logs / f"noise-{kind}{'-audio' if AUDIO else ''}.jsonl")
c.close(); AUDIO and noise.kill(); print("FAILED" if fails else "ALL PASSED", fails); sys.exit(bool(fails))
