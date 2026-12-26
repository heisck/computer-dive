"""One's own voice, from the press on Record to the voice that is learnt, with a sound file said into a private microphone: clone_panel.py
With the speaking model and its cleaner, without an AI. The reader is another voice of the model, with noise added."""
from lib import *
assert os.environ.get("DIVE_HEADLESS"), "run this through scripts/headless.sh"      # before anything is changed
import math
import array, random, threading, wave
run = os.environ["XDG_RUNTIME_DIR"]; fails = 0; PY = os.environ.get("DIVE_SPEAK_PYTHON") or str(REPO / "stt/.venv/bin/python"); os.environ["DIVE_SPEAK_PYTHON"] = PY
def check(name, good, *more):
    global fails; fails += not good; print("ok  " if good else "FAIL", name, *more, flush=True)
def until(what, s=5):
    end = time.time() + s
    while time.time() < end:
        if v := what(): return v
        time.sleep(.01)
sh = lambda *a: subprocess.run(a, check=True, capture_output=True, text=True).stdout
def read(p):
    with wave.open(str(p)) as w: return array.array("h", w.readframes(w.getnframes())), w.getframerate()
def rms(x): return (sum(v * v for v in x) / max(1, len(x))) ** .5
def floor(a, rate):
    """How loud the quietest twelfth is beside the loud parts, in dB."""
    n = rate // 50; f = sorted(rms(a[i:i + n]) + 1e-3 for i in range(0, len(a) - n + 1, n))
    return 20 * math.log10(f[len(f) * 8 // 100] / f[len(f) * 95 // 100])
sh(PY, str(REPO / "voice/dive_speak.py"), "--wav", f"{run}/read.wav", "--voice", "oscar", "The sky was clear this morning, so I walked along the river and thought about the days ahead.")
a, rate = read(f"{run}/read.wav"); loud = rms([v for v in a if abs(v) > 327])
def noisy(name, under_db):
    random.seed(1); sigma = loud * 10 ** (-under_db / 20)
    y = array.array("h", (max(-32767, min(32767, int(v + random.gauss(0, sigma)))) for v in a))
    with wave.open(f"{run}/{name}.wav", "wb") as w: w.setparams((1, 2, rate, 0, "NONE", "")); w.writeframes(y.tobytes())
    return f"{run}/{name}.wav", floor(y, rate)
some, much = noisy("some", 20), noisy("much", -3)
sh("pactl", "load-module", "module-null-sink", "sink_name=room"); sh("pactl", "load-module", "module-remap-source", "master=room.monitor", "source_name=mic"); sh("pactl", "set-default-source", "mic")
c = Core("--no-model", "--no-ui", env={"DIVE_HOME": os.environ.get("DIVE_HOME") or str(REPO)}); shown = []
threading.Thread(target=lambda: [shown.append((time.time(), json.loads(l))) for l in c.ui], daemon=True).start()
data = pathlib.Path(os.environ["XDG_DATA_HOME"]) / "computer-dive/voices"
panel = lambda: [m for _, m in shown if m["t"] == "clone"]
def press(do): c.ui_send({"t": "clone", "do": do}); return time.time()
def state(s, w=60): return until(lambda: panel() and panel()[-1]["state"] == s, w)
def read_aloud(clip):
    press("record"); state("recording"); time.sleep(.5); sh("paplay", "--device=room", clip); time.sleep(.3); return press("stop")
def answered(t): return until(lambda: next(((at - t, m) for at, m in shown if at > t and m["t"] == "clone"), None), 60)
load = lambda: "load " + open("/proc/loadavg").read().split()[0]
c.ask({"t": "go", "code": "clone()"}); check("a program opens the panel, as the model does when asked to", state("ready"))
t = read_aloud(some[0]); took, m = answered(t); check("a reading with some noise behind it is good", m["state"] == "recorded", m["why"], f"{took:.2f} s after the press, {load()}")
t = press("use"); check("it becomes their voice", state("done"), f"{time.time() - t:.1f} s")
check("kept: the recording, what was made of it, and that it was cleaned", sorted(p.name for p in data.iterdir()) == ["mine.clean", "mine.mtv", "mine.wav"], sorted(p.name for p in data.iterdir()))
kept = floor(*read(data / "mine.wav")); check("the noise is not in what was learnt", kept < some[1] - 15, f"quietest parts: {some[1]:.0f} dB as read, {kept:.0f} dB kept")
press("close"); state(""); press("open"); state("ready")
t = read_aloud(much[0]); took, m = answered(t); check("noise as loud as the voice is told in one line", m["state"] == "ready" and "too noisy" in m["why"], m["why"], f"{took:.2f} s")
read_aloud(some[0]); press("close"); state(""); n = len(panel()); time.sleep(8)
check("closed while the last of it is cleaned, it stays closed", [m["state"] for m in panel()[n - 1:]] == [""], [m["state"] for m in panel()[n - 1:]])
press("open"); state("ready"); press("delete"); check("deleted, nothing is left", until(lambda: not list(data.iterdir()), 10), list(data.iterdir()))
c.close(); print("FAILED" if fails else "ALL PASSED", fails); os._exit(bool(fails))
