"""A recorded snap in the middle of talk, through the real voice part and the core, to a button: snap.py
Nothing is played: the voice part reads the recording at real speed as it would the microphone. The snap and the clap are CC0, from
FSD50K: "Finger snap (recording)" by TKhelkar (freesound 387082) and "Room Clap" by pan14 (251931)."""
from lib import *
import wave
c = Core("--no-model", "--no-ui", "--no-voice", url=(REPO / "tests/counter.html").as_uri()); fails = 0
RATE = 16000; quiet = lambda s: bytes(int(RATE * s) * 2)
def clip(n):
    with wave.open(str(REPO / f"voice/tests/clips/{n}.wav")) as w: assert w.getframerate() == RATE and w.getnchannels() == 1; return w.readframes(w.getnframes())
parts = [("", quiet(2)), ("salt", clip("salt")), ("", quiet(1)), ("snap", clip("snap")), ("", quiet(1)), ("clap", clip("clap")), ("", quiet(1)), ("hello", clip("hello")), ("snap", clip("snap")), ("", quiet(1))]
path = os.path.join(os.environ["XDG_RUNTIME_DIR"], "snap.wav")
with wave.open(path, "wb") as w: w.setparams((1, 2, RATE, 0, "NONE", "")); w.writeframes(b"".join(p for _, p in parts))
r = c.ask({"t": "go", "code": 'when("finger snap", () => click("Plus"))'})[0]; assert "FAILED" not in r["r"], r["r"]
w = c.connect("ctl"); w.write('{"t":"watch"}\n'); w.flush(); seen = []
import threading; threading.Thread(target=lambda: [seen.append((time.time(), json.loads(l))) for l in w], daemon=True).start()
env = {**os.environ, "DIVE_SOCK": c.dir + "/core.sock", "DIVE_TOKEN": open(c.dir + "/token").read()}
p = subprocess.run([REPO / "stt/.venv/bin/python", REPO / "voice/dive_voice.py", "--wav", path], env=env, capture_output=True, text=True, timeout=100)
time.sleep(.5); heard = [m for _, m in seen if m["t"] == "sound"]; page = c.look()["r"]; count = next((l for l in page.splitlines() if l.startswith("- count")), page)
good = [m["sound"] for m in heard] == ["finger snap"] * 2 and count == "- count is 2"; fails += not good
print("ok  " if good else "FAIL", "two snaps, talk and a clap between them:", count, heard, p.stderr[-300:] if not good else "")
c.close(); print("FAILED" if fails else "ALL PASSED", fails); sys.exit(bool(fails))
