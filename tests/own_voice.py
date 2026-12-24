"""Dive talks aloud beside its open microphone: does it hear itself, and does it hear the user over itself? own_voice.py [ai] [same] [headphones]
`same`: the user has the very voice Dive speaks with, as after cloning theirs. `headphones`: the microphone hears nothing of Dive.
Everything is real but the room: the silent output of headless.sh is carried to a private microphone, 40 ms late, and the user is
another voice said there. With the listening model and the speaking one. The listener that judges whom words are for is an AI: `own_voice.py ai`
uses your subscription (a dozen short questions). Without it every strange word is a request, so on a busy computer scraps of echo fail the first part."""
from lib import *
import glob, struct, threading
run = os.environ["XDG_RUNTIME_DIR"]; fails = 0; PY = os.environ.get("DIVE_SPEAK_PYTHON") or str(REPO / "stt/.venv/bin/python"); os.environ["DIVE_SPEAK_PYTHON"] = PY
def check(name, good, *more):
    global fails; fails += not good; print("ok  " if good else "FAIL", name, *more, flush=True)
def until(what, s=5):
    end = time.time() + s
    while time.time() < end:
        if v := what(): return v
        time.sleep(.01)
sh = lambda *a: subprocess.run(a, check=True, capture_output=True, text=True).stdout
user = {}
for n, words in {"other": "No, not that one. Open the second page instead.", "stop": "Stop.", "wait": "Hold on, what was the last thing you said?", "train": "Can I take a train there on Friday?"}.items():
    user[n] = f"{run}/{n}.wav"; sh(PY, str(REPO / "voice/dive_speak.py"), "--wav", user[n], "--voice", "amelia" if "same" in sys.argv else "oscar", words)
sh("pactl", "load-module", "module-null-sink", "sink_name=room"); sh("pactl", "set-default-source", "room.monitor")
if "headphones" not in sys.argv: sh("pactl", "load-module", "module-loopback", "source=quiet.monitor", "sink=room", "latency_msec=40", "source_dont_move=true", "sink_dont_move=true")
c = Core(*([] if "ai" in sys.argv else ["--no-model"]), "--no-ui", env={"DIVE_HOME": os.environ.get("DIVE_HOME") or str(REPO)})
log = until(lambda: glob.glob(os.environ["XDG_STATE_HOME"] + "/computer-dive/sessions/*.jsonl"))[0]
def heard(since=0): return [m["what"] for m in map(json.loads, open(log).read().splitlines()[since:]) if m["from"] == "voice"]
def lines(): return len(open(log).read().splitlines())
loud = []
def listen():
    p = subprocess.Popen(["parec", "--raw", "--rate=8000", "--channels=1", "--format=s16le", "--latency-msec=10", "--device=quiet.monitor", "--client-name=test"], stdout=subprocess.PIPE)
    while b := p.stdout.read(160):
        if max(map(abs, struct.unpack(f"<{len(b) // 2}h", b))) > 150: loud.append(time.time())
threading.Thread(target=listen, daemon=True).start()
def go(code):
    r = c.ask({"t": "go", "code": code})[0]["r"]; assert "FAILED" not in r, r
def answer(text): t = time.time(); go(f"say({json.dumps(text)})"); return t
def over(t, s=1.2): until(lambda: loud and loud[-1] > t and time.time() - loud[-1] > s, 40); return loud[-1]
def stopped(t):
    """When it fell silent after that: longer than between two sentences."""
    while time.time() < t + 25:
        x = [t] + [y for y in list(loud) if y > t]
        for a, b in zip(x, x[1:] + [time.time()]):
            if b - a > .8: return a
        time.sleep(.05)
    return t + 25
TEXTS = ["The meeting moved to Thursday at three, and Anna will join by phone. I put it in your calendar. She also asked for the notes from last week.",
         "I found four flights. The cheapest one leaves on Sunday morning, and the quickest one leaves on Monday evening. Both have a seat by the window.",
         "It is raining in Accra now, but the sky should clear before evening. Tomorrow will be dry and quite hot. You will not need a coat."]
assert until(lambda: any(m["t"] == "ready" for m in heard()), 60), "the listening part never got ready"
go('await speech("on")'); until(lambda: "computer-dive-speech" in sh("pactl", "list", "clients"), 1)
asked = lambda since: [m["what"] for m in map(json.loads, open(log).read().splitlines()[since:]) if m["from"] == "trace" and str(m["what"]).startswith("asked")]
load = lambda: open("/proc/loadavg").read().split()[0]
for i, text in enumerate(TEXTS):
    n = lines(); t = answer(text); e = over(t); v = heard(n); words = [m for m in v if m["t"] in ("partial", "clause") and m.get("text")]
    long = len(text.split()) / 2.4
    check(f"answer {i + 1} is said to its end and asks for nothing", e - t > .7 * long and not asked(n), f"load {load()}, asked {asked(n)}, {e - t:.1f} s; the recogniser took {len(words)} of its messages for speech: {[m['text'] for m in v if m['t'] == 'clause']}; filter settled: {[m['on'] for m in v if m['t'] == 'clear']}", f"waits {sum(m['t'] == 'vad' and m['speaking'] for m in v)}")
for i, n in enumerate(user):  # each time another text: the same one again would only count as another look at it
    t = answer(f"This is answer {i + 4}. " + TEXTS[1] + " " + TEXTS[0]); until(lambda: any(x > t for x in loud), 10); time.sleep(3); a = lines(); t = time.time()
    subprocess.Popen(["paplay", "--device=room", user[n]]); e = stopped(t); time.sleep(4); v = heard(a); began = next((m for m in v if m["t"] == "vad" and m["speaking"]), None)
    check(f"the user says {n!r} over it: it stops, and what they said is heard", e - t < 6 and asked(a), f"load {load()}, silent {e - t:.2f} s after they began; asked: {asked(a)}"); time.sleep(1)
if os.environ.get("KEEP"): shutil.copy(log, os.environ["KEEP"])
c.close(); print("FAILED" if fails else "ALL PASSED", fails); os._exit(bool(fails))
