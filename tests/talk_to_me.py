"""The whole of it by voice, as a user has it: "talk to me from now on", an answer with a number and a link, "stop talking", "I want to clone my voice",
reading the sentence out, and hearing it. Uses your subscription. Everything is real but the room (see own_voice.py) and the user, who is another voice."""
from lib import *
assert os.environ.get("DIVE_HEADLESS"), "run this through scripts/headless.sh"      # before anything is changed
# The recorder takes a microphone only, so the room is made to look like one.
import glob, re, struct, threading
run = os.environ["XDG_RUNTIME_DIR"]; fails = 0; PY = os.environ.get("DIVE_SPEAK_PYTHON") or str(REPO / "stt/.venv/bin/python"); os.environ["DIVE_SPEAK_PYTHON"] = PY
def check(name, good, *more):
    global fails; fails += not good; print("ok  " if good else "FAIL", name, *more, flush=True)
def until(what, s=5):
    end = time.time() + s
    while time.time() < end:
        if v := what(): return v
        time.sleep(.02)
sh = lambda *a: subprocess.run(a, check=True, capture_output=True, text=True).stdout
def voiced(n, words): sh(PY, str(REPO / "voice/dive_speak.py"), "--wav", f"{run}/{n}.wav", "--voice", "oscar", words); return f"{run}/{n}.wav"
READ = "The sky was clear this morning, so I walked along the river and thought about the days ahead."
says = {n: voiced(n, w) for n, w in {"on": "I'm not seeing you right now, so talk to me from now on.", "ask": "How many minutes are there in three hours?", "off": "Okay, please stop talking to me now, just write.",
        "again": "What is the capital of France?", "clone": "I want to clone my voice.", "read": READ, "same": "Okay, talk, let me hear if it sounds the same."}.items()}
sh("pactl", "load-module", "module-null-sink", "sink_name=room"); sh("pactl", "load-module", "module-remap-source", "master=room.monitor", "source_name=mic"); sh("pactl", "set-default-source", "mic")
sh("pactl", "load-module", "module-loopback", "source=quiet.monitor", "sink=room", "latency_msec=40", "source_dont_move=true", "sink_dont_move=true", "sink_input_properties=application.name=computer-dive")
c = Core("--no-ui", env={"DIVE_HOME": os.environ.get("DIVE_HOME") or str(REPO)}); c.ui.close(); ui = c.connect("ui"); c.ui = ui; shown = []
threading.Thread(target=lambda: [shown.append((time.time(), json.loads(l))) for l in ui], daemon=True).start()
log = until(lambda: glob.glob(os.environ["XDG_STATE_HOME"] + "/computer-dive/sessions/*.jsonl"))[0]
data = pathlib.Path(os.environ.get("XDG_DATA_HOME") or os.path.expanduser("~/.local/share")) / "computer-dive"
loud = []
def listen():
    p = subprocess.Popen(["parec", "--raw", "--rate=8000", "--channels=1", "--format=s16le", "--latency-msec=10", "--device=quiet.monitor", "--client-name=test"], stdout=subprocess.PIPE)
    while b := p.stdout.read(160):
        if max(map(abs, struct.unpack(f"<{len(b) // 2}h", b))) > 150: loud.append(time.time())
threading.Thread(target=listen, daemon=True).start()
# The room is no sound of the computer's: told that some is playing, the listener takes what is said for that. So it goes by the name that isn't counted.
def say(n): sh("paplay", "--client-name=computer-dive", "--device=room", says[n]); return time.time()
def written(t, s=40): return until(lambda: next(((a, m["text"]) for a, m in shown if a > t and m["t"] == "say" and m.get("text") and m.get("tone") != "warn"), None), s) or (0, "")
def spoken(t, s=20): return until(lambda: next((x for x in loud if x > t), None), s)
def silent(s=2): until(lambda: not loud or time.time() - loud[-1] > s, 60)
is_on = lambda: (data / "speech.json").exists() and json.load(open(data / "speech.json"))["on"]
state = lambda s, w=30: until(lambda: next((m for _, m in reversed(shown) if m["t"] == "clone"), {}).get("state") == s, w)
load = lambda: "load " + open("/proc/loadavg").read().split()[0]
assert until(lambda: '"t":"ready"' in open(log).read().replace(" ", ""), 60), "the listening part never got ready"; time.sleep(2)
check("it is silent to begin with", not is_on())
t = say("on"); check("asked to talk, it switches that on", until(is_on, 40), f"after {time.time() - t:.1f} s, {load()}"); a = written(t); s = spoken(t); check("and says so aloud", s and a[1], repr(a[1])); silent()
t = say("ask"); a = written(t); s = spoken(t); check("a question is answered on the screen and aloud", s and re.search("180|hundred", a[1]), repr(a[1]), f"written {a[0] - t:.1f} s, heard {(s or 0) - t:.1f} s after the question, {load()}"); silent()
t = say("off"); check("asked to stop talking, it switches that off", until(lambda: not is_on(), 40), f"after {time.time() - t:.1f} s, {load()}"); time.sleep(4); silent()
t = say("again"); a = written(t); time.sleep(3); check("and then it only writes", "Paris" in a[1] and not spoken(t, .1), repr(a[1]))
t = say("clone"); check("asked to clone their voice, it opens the panel", state("ready", 40), f"after {time.time() - t:.1f} s, {load()}"); time.sleep(3)
c.ui_send({"t": "clone", "do": "record"}); state("recording"); time.sleep(.3); say("read"); time.sleep(.4); c.ui_send({"t": "clone", "do": "stop"}); check("the reading is good", state("recorded"), [m.get("why") for _, m in shown if m["t"] == "clone"][-1])
t = time.time(); c.ui_send({"t": "clone", "do": "use"}); check("it becomes a voice", state("done"), f"{time.time() - t:.1f} s, {load()}"); time.sleep(1); c.ui_send({"t": "clone", "do": "close"}); time.sleep(1); silent()
t = say("same"); a = written(t); s = spoken(t); check("it talks with it", s and is_on() and json.load(open(data / "speech.json"))["voice"] == "mine", repr(a[1]), f"heard {(s or 0) - t:.1f} s after the question, {load()}"); silent()
if os.environ.get("KEEP"): shutil.copy(log, os.environ["KEEP"])
c.close(); print("FAILED" if fails else "ALL PASSED", fails); os._exit(bool(fails))
