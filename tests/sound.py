"""A playing video raises the bar for speech and switches the shortcuts off: sound.py"""
from lib import *
import threading, wave
c = Core("--no-model", "--no-ui", url=FIXTURE, env={"DIVE_HOME": os.environ["XDG_RUNTIME_DIR"]}); fails = 0   # no voice program there: the test plays its part
v = c.connect("voice"); seen = []
def follow():
    for l in v:
        m = json.loads(l)
        if m["t"] == "duck": seen.append((m["on"], time.time()))
threading.Thread(target=follow, daemon=True).start()
tone = os.path.join(os.environ["XDG_RUNTIME_DIR"], "tone.wav")
with wave.open(tone, "wb") as w: w.setparams((1, 2, 16000, 0, "NONE", "")); w.writeframes(b"\0\x10\0\xf0" * 24000)
def until(n, limit=8):
    end = time.time() + limit
    while len(seen) < n and time.time() < end: time.sleep(.02)
until(1); t = time.time(); p = subprocess.Popen(["paplay", tone]); p.wait(); end = time.time(); until(3); time.sleep(.5)   # and nothing more follows
good = [s for s, _ in seen] == [False, True, False]; fails += not good
print("ok  " if good else "FAIL", [(s, round(1000 * (at - t))) for s, at in seen], "ms after the start; it ended at", round(1000 * (end - t)))
print(subprocess.run(["pactl", "list", "sinks", "short"], capture_output=True, text=True).stdout.strip())
c.close(); print("FAILED" if fails else "ALL PASSED", fails); sys.exit(bool(fails))
