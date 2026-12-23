"""Recorded speech played at real speed into the voice part, through the core, to the screen. voice.py <model|none> clip..."""
import threading, wave
from lib import *
model, clips = sys.argv[1], sys.argv[2:]
c = Core(*(["--no-model"] if model == "none" else ["--model", model]), "--no-ui", "--no-voice", url=FIXTURE); print(c.ready)
t0 = time.perf_counter(); T = lambda: round((time.perf_counter() - t0) * 1000)
def watch():
    last = None
    for l in c.ui:
        m = json.loads(l)
        if m["t"] in ("level",): continue
        s = {"transcript": lambda: ("CLAUSE " if m.get("final") is not False else "…") + m["text"], "state": lambda: f'state {m["mode"]} {m.get("task") or ""}', "say": lambda: "SAY " + m["text"], "cursor": lambda: f'cursor {m.get("act")} {m.get("x")},{m.get("y")}', "vad": lambda: f'voice {"on" if m["speaking"] else "off"}', "predict": lambda: f'predict {m.get("label")}' if m.get("box") else None}.get(m["t"], lambda: m["t"] + " " + str(m)[:120])()
        if s and s != last and not (s.startswith("…") and "-v" not in sys.argv): print(f"   {T():6} {s[:150]}", flush=True)
        last = s
threading.Thread(target=watch, daemon=True).start()
def events():
    w = c.connect("ctl"); w.write('{"t":"watch"}\n'); w.flush()
    for l in w:
        m = json.loads(l); k = m.pop("t")
        if k == "heard" and "-v" not in sys.argv: continue
        print(f"   {T():6} [{k}] " + (f'"{m["text"]}"' if k in ("halted", "ignored") else f'{m.get("as","")} "{m.get("text") or m.get("ask")}" first {m.get("first_act_ms")} done {m.get("done_ms")} {m.get("reply") or m.get("did") or ""}')[:230], flush=True)
        for a in m.get("acts") or []: print("            ", json.dumps(a, ensure_ascii=False)[:230], flush=True)
threading.Thread(target=events, daemon=True).start()
env = {**os.environ, "DIVE_SOCK": c.dir + "/core.sock", "DIVE_TOKEN": open(c.dir + "/token").read()}
# One recording with the clips in a row, so the speech model loads once. gap=<seconds> between clips.
gap = float(next((x[4:] for x in clips if x.startswith("gap=")), 1.2 if model == "none" else 7)); names = [x for x in clips if not x.startswith(("-", "gap="))]
joined = os.path.join(os.environ["XDG_RUNTIME_DIR"], "joined.wav")
with wave.open(joined, "wb") as o:
    for n in names:
        with wave.open(str(REPO / f"voice/tests/clips/{n}.wav")) as w:
            if n == names[0]: o.setparams(w.getparams())
            o.writeframes(w.readframes(w.getnframes())); o.writeframes(bytes(int(w.getframerate() * gap) * w.getsampwidth() * w.getnchannels()))
print("clips:", names, flush=True)
p = subprocess.run([REPO / "stt/.venv/bin/python", REPO / "voice/dive_voice.py", "--wav", joined], env=env, capture_output=True, text=True, timeout=100)
if p.returncode: print(p.stderr[-600:])
busy = lambda: c.ask({"t": "busy"})[0]["busy"]; end = time.time() + 12
while busy() and time.time() < end: time.sleep(.05)
print("  page:", c.look()["r"].splitlines()[0][:120]); working = busy(); c.close()
if p.returncode or working: print("FAIL", f"the voice part ended with {p.returncode}" if p.returncode else "still at work after 12 s"); sys.exit(1)
