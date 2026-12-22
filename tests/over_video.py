"""Commands spoken over a talking video must be heard, and the video's words must not: over_video.py
A private speaker plays the "video", a simulated room carries it to a private microphone, and commands are said there too."""
from lib import *
import socket, threading
if not os.environ.get("DIVE_HEADLESS"): sys.exit("run it through scripts/headless.sh: it plays sound")
clips, rt = str(REPO / "voice/tests/clips"), os.environ["XDG_RUNTIME_DIR"]
VIDEO, SAID = ["folder", "gmail", "draw", "weather"], ["open", "tabs", "stop", "goback"]
sh = lambda *a: subprocess.run(a, check=True, capture_output=True, text=True).stdout
sh("pactl", "load-module", "module-null-sink", "sink_name=room"); sh("pactl", "set-default-source", "room.monitor")
sh("pactl", "load-module", "module-loopback", "source=quiet.monitor", "sink=room", "latency_msec=40", "source_dont_move=true", "sink_dont_move=true")
s = socket.socket(socket.AF_UNIX); s.bind(rt + "/v.sock"); s.listen(1)
p = subprocess.Popen([str(REPO / "stt/.venv/bin/python"), "-u", str(REPO / "voice/dive_voice.py")], env={**os.environ, "DIVE_SOCK": rt + "/v.sock", "DIVE_TOKEN": "x"}, stderr=subprocess.DEVNULL)
c, _ = s.accept(); f = c.makefile("rw"); got = []; ready = threading.Event()
def follow():
    for l in f:
        m = json.loads(l)
        if m["t"] in ("clause", "clear", "error"): got.append((time.time(), m)); print("   ", m.get("text", m), m.get("lag_ms", ""))
        if m["t"] == "ready": ready.set()
threading.Thread(target=follow, daemon=True).start(); assert ready.wait(40)
tell = lambda **m: (f.write(json.dumps(m) + "\n"), f.flush())
heard = lambda since: " ".join(m["text"] for t, m in got if t > since and m["t"] == "clause").lower()
stop = threading.Event()
def video():
    while not stop.is_set():
        for v in VIDEO:
            if not stop.is_set(): sh("paplay", "--device=quiet", f"{clips}/{v}.wav")
tell(t="hotwords", words=["YouTube"]); tell(t="mic", on=True); time.sleep(1); tell(t="duck", on=True); threading.Thread(target=video, daemon=True).start()
time.sleep(9); fails = 0
def check(ok, what): global fails; fails += not ok; print("ok  " if ok else "FAIL", what)
t = time.time(); time.sleep(8); left = heard(t); check(len(left.split()) <= 3, f"the video alone is not taken for the user: {left!r}")
t = time.time()
for n in SAID: sh("paplay", "--device=room", f"{clips}/{n}.wav")
time.sleep(1.5); said = heard(t)
for w in ("youtube", "close", "new one", "stop", "scroll", "back up"): check(w in said, f"heard over the video: {w}")
check(not any(w in said for w in ("spreadsheet", "sarah", "circle", "london")), "none of the video's words")
stop.set(); p.terminate(); print("FAILED" if fails else "ALL PASSED", fails); sys.exit(bool(fails))
