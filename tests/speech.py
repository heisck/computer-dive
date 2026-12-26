"""Answers said aloud, in the core and with its speaking process, in sound: speech.py [real]
Nobody hears it: headless.sh has a silent output, which is recorded here. Without `real`, a tone stands in for the model."""
from lib import *
import stat, struct, threading, re
real = "real" in sys.argv; fails = 0; run = os.environ["XDG_RUNTIME_DIR"]
PY = os.environ.get("DIVE_SPEAK_PYTHON") or str(REPO / "stt/.venv/bin/python")
if not real:
    # The process itself, with 60 ms of tone for each letter in place of the model.
    fake = os.path.join(run, "fake_speak.py"); shim = os.path.join(run, "speak-python")
    open(fake, "w").write(f'''import sys, os; sys.path.insert(0, {str(REPO / "voice")!r})
import numpy as np, speak_models, dive_speak
class Tone:
    rate, about, own = 24000, "a tone", []
    def voices(self): return self.own + ["amelia", "oliver"]
    def stream(self, text, voice):
        for i in range(0, len(text) * 60, 100): yield (0.2 * np.sin(2 * np.pi * 440 * np.arange(2400) / 24000)).astype(np.float32), [(text, 0)] if i == 0 else []
    def know(self, name, folder, text): (folder / (name + ".mtv")).write_bytes(b"x"); self.own = [name]
    def unknow(self, name): self.own = []
speak_models.load = Tone; code = dive_speak.main(); os._exit(code)
''')
    open(shim, "w").write(f'#!/bin/sh\nexec "{PY}" "{fake}"\n'); os.chmod(shim, 0o700); os.environ["DIVE_SPEAK_PYTHON"] = shim
data = pathlib.Path(os.environ["XDG_DATA_HOME"], "computer-dive")
def check(name, good, *more):
    global fails; fails += not good; print("ok  " if good else "FAIL", name, *more, flush=True)
def until(what, s=5):
    end = time.time() + s
    while time.time() < end:
        if v := what(): return v
        time.sleep(.01)
class Heard:
    """When there was sound at the output, in steps of 10 ms."""
    def __init__(self):
        self.p = subprocess.Popen(["parec", "--raw", "--rate=8000", "--channels=1", "--format=s16le", "--latency-msec=10", "--device=quiet.monitor", "--client-name=test"], stdout=subprocess.PIPE); self.loud = []
        threading.Thread(target=self.read, daemon=True).start()
    def read(self):
        while b := self.p.stdout.read(160):
            v = struct.unpack(f"<{len(b) // 2}h", b)
            if max(map(abs, v)) > 150: self.loud.append(time.time())
    def after(self, t): return next((x for x in list(self.loud) if x >= t), None)
    def quiet(self, s=.5): return not self.loud or time.time() - self.loud[-1] > s
def goes_on(): t = time.time(); return until(lambda: h.after(t), 1.5)  # there are pauses in speech
def go(c, code):
    r = c.ask({"t": "go", "code": code})[0]["r"]; assert "FAILED" not in r, r; return r
speaking = lambda: subprocess.run(["pgrep", "-f", "python[0-9.]* .*_speak[.]py"], capture_output=True, text=True).stdout.split()
ours = lambda: "computer-dive-speech" in subprocess.run(["pactl", "list", "sink-inputs"], capture_output=True, text=True).stdout
h = Heard(); mine = lambda pids: [p for p in pids if run in open(f"/proc/{p}/environ").read()] if pids else []
def alive():
    out = []
    for p in speaking():
        try: out += mine([p])
        except OSError: pass
    return out
LONG = "Here is the first sentence of it. The second one goes on for a little longer than that. And a third one ends it."
c = Core("--no-model", "--no-ui", "--no-voice")
go(c, 'say("Nobody asked me to talk.")'); time.sleep(1)
check("it only writes until it is asked to talk", not h.loud and not alive())
r = go(c, 'log(await speech("on"))'); check("the model is told how to talk", "aloud" in r or "spoken" in r or "said" in r, r[:160].replace("\n", " "))
until(lambda: json.load(open(data / "speech.json"))["on"], 2); check("the wish is kept, for them alone", stat.S_IMODE(os.stat(data / "speech.json").st_mode) == 0o600)
time.sleep(4 if real else 1.5)
def answer(c, text=LONG): t = time.time(); go(c, f"say({json.dumps(text)})"); return t
t = answer(c); first = until(lambda: h.after(t), 8); check("an answer is heard", first, f"{(first - t) * 1000:.0f} ms after it was written" if first else "")
check("as a sound the echo filter looks at", ours())
time.sleep(1); t = time.time(); c.ui_send({"t": "stop"}); time.sleep(1); last = h.loud[-1]
check("stop is silence", last - t < .3 and h.quiet(), f"{(last - t) * 1000:.0f} ms")
c.close(); check("it ends with the core", until(lambda: not alive(), 3) is not None)

c = Core("--no-model", "--no-ui", "--no-voice"); ear = c.connect("voice"); told = []
threading.Thread(target=lambda: [told.append(json.loads(l)) for l in ear], daemon=True).start()
def hear(**m): ear.write(json.dumps(m) + "\n"); ear.flush()
hear(t="ready"); t = answer(c, LONG * 2); first = until(lambda: h.after(t), 12); check("it still talks after a restart, starting with its first answer", first, f"{(first - t) * 1000:.0f} ms, with starting up" if first else "")
check("the microphone's filter was on before that", until(lambda: {"t": "duck", "on": True} in told, 1))
time.sleep(2.5 if real else 0)  # what it hears must have been said
hear(t="vad", speaking=True); hear(t="partial", utt=1, text="Here is the first sentence", stable="", audio_ms=900); hear(t="clause", utt=1, seq=0, text="the first sentence of it", final=True, end_ms=1500, lag_ms=200); hear(t="vad", speaking=False)
time.sleep(.6); check("its own words coming back don't stop it", goes_on())
hear(t="partial", utt=2, text="what you are saying", stable="", audio_ms=600); time.sleep(.6); check("nor do words it can't be sure of yet", goes_on())
hear(t="vad", speaking=True); time.sleep(.5); check("a noise doesn't stop it either", goes_on())
hear(t="partial", utt=3, text="wait", stable="", audio_ms=200); time.sleep(.4); check("the first scrap of a word doesn't", goes_on())
hear(t="partial", utt=3, text="wait I meant the other one", stable="", audio_ms=700); time.sleep(.4); hear(t="vad", speaking=False); time.sleep(1.2)
check("they say something else: it is silent and stays so", h.quiet(1))
t = answer(c, "Next one. " + LONG); check("the next answer is heard", until(lambda: h.after(t), 5))
time.sleep(.5); hear(t="partial", utt=4, text="stop", stable="", audio_ms=200); time.sleep(.6); check("a single \"stop\" is enough", h.quiet(.3)); hear(t="clause", utt=4, seq=0, text="stop", final=True, end_ms=200, lag_ms=300)
go(c, 'await speech("off")'); time.sleep(.7); check("off is off at once", h.quiet(.3)); t = answer(c, "Not aloud."); time.sleep(1); check("and stays off", not h.after(t + .1))

# Their own voice, from a microphone that hears what is played to it.
def pactl(*a): return subprocess.run(["pactl", *a], capture_output=True, text=True, check=True).stdout.strip()
c.ui.close(); ui = c.connect("ui"); c.ui = ui; shown = []
threading.Thread(target=lambda: [shown.append(json.loads(l)) for l in ui], daemon=True).start()
state = lambda s: until(lambda: next((m for m in reversed(shown) if m["t"] == "clone"), {}).get("state") == s, 20)
def do(what): c.ui_send({"t": "clone", "do": what})
go(c, "clone()"); check("clone() opens the panel", state("ready")); n = len(shown); do("record")
check("what only plays on the computer isn't taken for a microphone", until(lambda: any("no microphone" in m.get("why", "").lower() for m in shown[n:]), 3))
pactl("load-module", "module-null-sink", "sink_name=room"); pactl("load-module", "module-remap-source", "master=room.monitor", "source_name=mic"); pactl("set-default-source", "mic"); until(lambda: pactl("get-default-source") == "mic")
clip = os.environ.get("DIVE_READ"); assert clip or not real, "DIVE_READ: a recording of the sentence, to clone"
if not clip:
    # Spoken: what cleans a reading takes a tone for noise.
    clip = os.path.join(run, "read.wav")
    subprocess.run([PY, str(REPO / "voice/dive_speak.py"), "--wav", clip, "--voice", "oscar", "The sky was clear this morning, so I walked along the river and thought about the days ahead."], check=True, capture_output=True)
do("record"); check("it records", state("recording"), shown[n:][-3:]); time.sleep(.3); check("and the microphone hears no requests meanwhile", {"t": "mic", "on": False} in told)
time.sleep(.5); do("close"); check("closing it while it records ends that", state("")); check("the microphone is back, and nothing is kept", until(lambda: told[-1] == {"t": "mic", "on": True}, 2) and not list((data / "voices").glob("*")))
go(c, "clone()"); state("ready"); do("record"); state("recording"); time.sleep(1); do("stop"); check("a second of nothing is refused", until(lambda: [m for m in shown if m["t"] == "clone"][-1].get("why"), 5), [m for m in shown if m["t"] == "clone"][-1]); do("record"); state("recording"); time.sleep(.3)
subprocess.run(["paplay", "--device=room", clip]); time.sleep(.3); do("stop"); check("the reading is good", state("recorded"), [m for m in shown if m["t"] == "clone"][-1].get("why")); check("with its loudness shown", max((m["v"] for m in shown if m["t"] == "clone_level"), default=0) > .2)
check("nothing is kept yet", not list((data / "voices").glob("*"))); check("the microphone is back", told[-1] == {"t": "mic", "on": True} or {"t": "mic", "on": True} in told)
t = time.time(); do("play"); check("they can hear it again", until(lambda: h.after(t + .05), 3)); do("stop"); state("recorded")
t = time.time(); do("use"); good = state("done"); check("it becomes a voice", good, f"{time.time() - t:.1f} s")
kept = {p.name: oct(stat.S_IMODE(p.stat().st_mode)) for p in (data / "voices").glob("*")}; check("kept for them alone", set(kept.values()) == {"0o600"} and stat.S_IMODE((data / "voices").stat().st_mode) == 0o700, kept)
check("and is the one from now on", json.load(open(data / "speech.json"))["voice"] == "mine")
do("close"); go(c, 'await speech("on")'); t = answer(c, "Okay, this is how I sound now."); check("it talks with it", until(lambda: h.after(t), 6)); r = go(c, "log(await voice())"); check("voice() tells which there are", "mine" in r and "amelia" in r, re.sub(r"\s+", " ", r)[:200])
go(c, "clone()"); state("ready"); do("delete"); check("deleting leaves nothing", until(lambda: not list((data / "voices").glob("*")), 3)); do("close")
c.close(); h.p.kill(); print("FAILED" if fails else "ALL PASSED", fails); sys.exit(bool(fails))
