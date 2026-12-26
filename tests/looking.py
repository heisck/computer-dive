"""The picture of the screen that goes out with a request is made beforehand, but shows the last change all the same: while they speak, without a word, and after a long quiet,
when the capture has to begin again, which it does without a new process. And a program can look back at what the screen just showed. bench/fake-claude.py stands in for the model; no AI is used."""
import io, re
from lib import *
from PIL import Image
fake = pathlib.Path(os.environ["XDG_RUNTIME_DIR"], "fake"); fake.mkdir(); (fake / "claude").symlink_to(REPO / "bench/fake-claude.py"); bad = 0
(fake / "asks.json").write_text(json.dumps({"tell me the colour": "log(1)", "how did it come": "picture({past: 9})", "and the whole": "picture()"}))
c = Core("--no-ui", "--no-voice", url=FIXTURE, env={"FAKE_CLAUDE": str(fake), "PATH": f"{fake}:{os.environ['PATH']}", "DIVE_LEARN": "off"})
def check(ok, *what): global bad; bad += not ok; print("ok  " if ok else "FAIL", *what, flush=True)
def paint(rgb): c.ask({"t": "go", "code": f"page(() => {{ document.body.replaceChildren(); document.documentElement.style.background = 'rgb{rgb}'; return new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r))); }})"})
def shown(ask):
    (fake / "picture").unlink(missing_ok=True); (fake / "log").write_text(""); c.say(ask, limit=30); time.sleep(.2); return Image.open(io.BytesIO((fake / "picture").read_bytes())).convert("RGB"), [json.loads(l) for l in (fake / "log").read_text().splitlines()]
near = lambda a, b: all(abs(x - y) < 24 for x, y in zip(a, b)); middle = lambda p: p.getpixel((p.width // 2, p.height * 2 // 3))
def eyes(): return [int(p) for p in os.listdir("/proc") if p.isdigit() and os.path.exists(f"/proc/{p}/cmdline") and b"dive_eyes.py" in open(f"/proc/{p}/cmdline", "rb").read() and int(open(f"/proc/{p}/stat").read().rsplit(")", 1)[1].split()[1]) == c.p.pid]
colours = [(200, 30, 30), (30, 160, 40), (40, 60, 210), (230, 200, 20), (150, 40, 170), (20, 170, 190), (240, 240, 240), (20, 20, 20)]
v = c.connect("voice"); speaks = lambda: (v.write(json.dumps({"t": "vad", "speaking": True}) + "\n"), v.flush())
paint(colours[0]); end = time.time() + 20
while time.time() < end and not eyes(): time.sleep(.1)
first = eyes(); check(len(first) == 1, "the screen can be captured from the start", first); right = []
speaks(); time.sleep(1.2)
for x in colours[:3]: paint(x); speaks(); time.sleep(1.1)
p, _ = shown("how did it come"); w, h = p.width // 2, p.height // 2; seen = [p.getpixel((w // 2 + w * (n % 2), h * 2 // 3 + h * (n // 2))) for n in range(4)]; seen = seen[:3] if sum(seen[3]) < 10 else seen
steps = [x for n, x in enumerate(seen) if not n or not near(x, seen[n - 1])]  # a button that came up in the toolbar is a picture of its own
check(len(steps) > 2 and all(map(near, steps[-3:], colours)), "a program can look back at how the screen came to be", seen)
for k, x in enumerate(colours + colours[:4]):
    if k % 3: speaks()
    time.sleep([.02, .3, .9][k % 3]); paint(x); p, _ = shown("tell me the colour"); right.append(near(middle(p), x))
check(all(right), f"what goes out shows the last change, {sum(right)} of {len(right)} times")
wide = min(int(re.findall(r"^\d+$", c.ask({"t": "go", "code": "log(page(() => screen.width))"})[0]["r"], re.M)[0]), 1920)
p, _ = shown("and the whole"); check(p.width == wide and near(middle(p), colours[3]), "a whole one is as before", p.size)
threads = lambda: len(os.listdir(f"/proc/{first[0]}/task")); busy = threads(); time.sleep(33); check(eyes() == first and threads() < busy, f"after a while it rests, at the ready ({busy} threads, then {threads()})")
paint(colours[4]); p, _ = shown("how did it come"); check(near(p.getpixel((p.width // 2 if p.width < 1000 else p.width // 4, p.height // 3)), colours[4]) and eyes() == first, "then it shows what is there now, and nothing from before", p.size)
c.close(); time.sleep(.5); check(not any(os.path.exists(f"/proc/{p}") for p in first), "it ends with the rest"); print("FAILED" if bad else "ALL PASSED", bad); sys.exit(bool(bad))
