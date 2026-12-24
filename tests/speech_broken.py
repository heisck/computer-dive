"""Asked to talk when it can't: the reason comes back and it goes on writing. speech_broken.py
A model that isn't there, one that broke off, a program that dies, and one that dies in the middle of a word."""
from lib import *
run = os.environ["XDG_RUNTIME_DIR"]; fails = 0; PY = os.environ.get("DIVE_SPEAK_PYTHON") or str(REPO / "stt/.venv/bin/python")
data = pathlib.Path(os.environ["XDG_DATA_HOME"], "computer-dive"); kept = data / "speech.json"
def check(name, good, *more):
    global fails; fails += not good; print("ok  " if good else "FAIL", name, *more, flush=True)
def shim(name, code):
    p = pathlib.Path(run, name); p.write_text(f"#!/bin/sh\n{code}\n"); p.chmod(0o700); return str(p)
def begin(python, model="", on=False):
    data.mkdir(parents=True, exist_ok=True); kept.write_text(json.dumps({"on": on, "voice": ""}))
    c = Core("--no-model", "--no-ui", "--no-voice", env={"DIVE_SPEAK_PYTHON": python, "DIVE_SPEAK_MODEL": model}); c.shown = []; c.duck = []
    import threading
    ear = c.connect("voice"); ear.write('{"t":"ready"}\n'); ear.flush()
    threading.Thread(target=lambda: [c.duck.append(m["on"]) for m in map(json.loads, ear) if m["t"] == "duck"], daemon=True).start()
    threading.Thread(target=lambda: [c.shown.append(json.loads(l)) for l in c.ui], daemon=True).start(); return c
def until(what, s=10):
    end = time.time() + s
    while time.time() < end and not what(): time.sleep(.02)
    return bool(what())
def go(c, code): t = time.time(); r = c.ask({"t": "go", "code": code})[0]["r"]; return r, time.time() - t
part = pathlib.Path(run, "part"); part.mkdir()
for n in ("neutts-backbone-q8_0.gguf", "neutts-decoder-q8_0.gguf", "neutts-voice-encoder-q8_0.gguf"): (part / n).write_bytes(b"GGUF\3\0\0\0" + bytes(5000))
none = pathlib.Path(run, "none"); none.mkdir()
for name, python, model, says in [("the model isn't there", PY, str(none), "--fetch"), ("the model is damaged", PY, str(part), "loaded"), ("the program doesn't start", shim("dies", "exit 3"), "", "3"), ("there is no Python for it", "/nowhere/python", "", "No such file")]:
    c = begin(python, model); r, s = go(c, 'try { log(await speech("on")) } catch (e) { log("NO:", e.message ?? e) }')
    check(f"{name}: speech('on') says so", "NO:" in r and says in r, f"after {s:.1f} s:", " ".join(r.split())[:230]); check("  and it stays off", json.load(open(kept))["on"] is False)
    r, s = go(c, 'try { await clone(); log("opened") } catch (e) { log("NO:", e.message ?? e) }'); check("  the panel doesn't open", "NO:" in r)
    t = time.time(); go(c, 'say("Written all the same.")'); check("  answers are written", until(lambda: any(m["t"] == "say" and m["text"] == "Written all the same." for m in c.shown)), f"after {time.time() - t:.1f} s"); c.close()
    c = begin(python, model, on=True); go(c, 'say("First answer after a restart.")'); end = time.time() + 15
    while time.time() < end and not any("can't talk" in m.get("text", "") for m in c.shown): time.sleep(.05)
    said = [m["text"] for m in c.shown if m["t"] == "say"]; check("  switched on before a restart: it tells why it is silent, once", sum("can't talk" in t for t in said) == 1, said[-1:]); time.sleep(.3)
    check("  and the microphone is as it was", not c.duck or c.duck[-1] is False, c.duck); check("  switched off for good", json.load(open(kept))["on"] is False); c.close()
# Dies while it talks, once; the next answer is heard again.
fake = pathlib.Path(run, "fake_speak.py"); fake.write_text(f'''import sys, os, pathlib; sys.path.insert(0, {str(REPO / "voice")!r})
import numpy as np, speak_models, dive_speak
once = pathlib.Path({run!r}, "died")
class Tone:
    rate, about = 24000, "a tone"
    def voices(self): return ["amelia"]
    def unknow(self, name): pass
    def stream(self, text, voice):
        for i in range(8):
            if i == 3 and not once.exists(): once.touch(); os.kill(os.getpid(), 11)
            yield np.full(2400, .1, np.float32), [(text, 0)] if i == 0 else []
speak_models.load = Tone; code = dive_speak.main(); os._exit(code)
''')
c = begin(shim("fake", f'exec "{PY}" "{fake}"')); r, _ = go(c, 'log(await speech("on"))'); go(c, 'say("This one breaks off in the middle.")'); until(lambda: True in c.duck); check("it dies in the middle: the microphone is as it was", until(lambda: (pathlib.Path(run) / "died").exists() and c.duck[-1] is False), c.duck); n = len(c.duck)
go(c, 'say("And this one is heard.")'); check("the next answer is said again", until(lambda: True in c.duck[n:] and c.duck[-1] is False) and json.load(open(kept))["on"] is True, c.duck[n:]); c.close()
print("FAILED" if fails else "ALL PASSED", fails); sys.exit(bool(fails))
