"""The desktop's video service stands still, or is started anew, as when its owner restarts the sound: Dive goes on without pictures instead of waiting for
them at every step, and has them again by itself. No model: scripts/headless.sh python3 tests/unseeing.py"""
import signal, threading
from lib import *
assert os.environ.get("DIVE_HEADLESS"), "only in scripts/headless.sh: it stops the video service"
bad = 0
def check(name, ok, said=""):
    global bad; bad += not ok; print("ok  " if ok else "FAIL", name, "|", str(said)[:300].replace("\n", " / "), flush=True)
def pids(name): return [int(p.name) for p in pathlib.Path("/proc").iterdir() if p.name.isdigit() and (p / "comm").exists() and (p / "comm").read_text().strip() == name and f"XDG_RUNTIME_DIR={os.environ['XDG_RUNTIME_DIR']}\0".encode() in env(p)]
def env(p):
    try: return (p / "environ").read_bytes()
    except OSError: return b""
def soon(ok, secs):
    end = time.time() + secs
    while not ok() and time.time() < end: time.sleep(.2)
    return ok()
def windows():
    r = subprocess.run("gdbus call --session --dest org.computerdive.Shell --object-path /org/computerdive/Shell --method org.computerdive.Shell.GetWindows", shell=True, capture_output=True, text=True).stdout
    import ast; return json.loads(ast.literal_eval(r)[0])
subprocess.Popen(["/usr/bin/python3", str(REPO / "tests/pages/odd.py"), "Notes to self"], stdout=subprocess.DEVNULL)
assert soon(lambda: any("Notes" in w["title"] for w in windows()), 20), windows()
def go(c, code):
    t = time.time(); r = c.ask({"t": "go", "code": code})[0]; return r, time.time() - t
still = pids("wireplumber"); assert still, "no video service here"
for p in still: os.kill(p, signal.SIGSTOP)
c = Core("--no-model", "--no-ui", "--no-voice"); time.sleep(4)
took = [go(c, "open('Notes to self')") for _ in range(4)]
check("it stands still from the start: every step goes on", all("FAILED" not in str(r) for r, _ in took) and max(t for _, t in took) < 4, [round(t, 2) for _, t in took])
r, t = go(c, "picture()"); check("a picture that is asked for doesn't hold it up", t < 5, (round(t, 2), str(r)[:200]))
for p in still: os.kill(p, signal.SIGCONT)
time.sleep(12); r, t = go(c, "picture()"); check("it goes again: pictures are back by themselves", t < 3 and "no picture" not in str(r) and "can't be captured" not in str(r), (round(t, 2), sorted(r), str(r)[:160]))
c.close(); print(f"FAILED {bad}" if bad else "ALL PASSED"); sys.exit(bool(bad))
