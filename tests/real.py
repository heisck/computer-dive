"""An evening as the user has it: their own Chrome with a drawing open in a tab, another program in front, and requests spoken aloud. Real sites, real model, real
ears. What is looked at is where the work happens and whether it can be seen.   real.py [draw] [name] [quiet]   (all by default)
First make the clips with voice/tests/make_real.py. Pictures go to tests/shots/real-*.png, the session log to tests/logs/. Uses the AI subscription."""
import re, shutil, threading
from chain import *
sys.path.insert(0, str(REPO / "ui/tests")); from desktop import Desktop
parts = [a for a in sys.argv[1:] if a[0] != "-"] or ["draw", "name", "quiet"]; CLIPS = pathlib.Path.home() / ".cache/computer-dive/real"
run = pathlib.Path(os.environ["XDG_RUNTIME_DIR"]); home = run.parent / "home"; shots = REPO / "tests/shots"; bad = 0; t0 = time.time(); T = lambda: time.time() - t0
def check(name, ok, *said): global bad; bad += not ok; print("ok  " if ok else "FAIL", name, "|", *(str(x)[:500].replace("\n", " / ") for x in said), flush=True)
sh = lambda *a: subprocess.run(a, check=True, capture_output=True, text=True).stdout
sh("pactl", "load-module", "module-null-sink", "sink_name=room"); sh("pactl", "set-default-source", "room.monitor")
# Their Chrome, as the desktop starts it.
prof = run / "profile"; prof.mkdir(); apps = pathlib.Path(os.environ["XDG_DATA_HOME"], "applications"); apps.mkdir(parents=True, exist_ok=True)
(run / "launch").write_text(f'#!/bin/sh\nexec {shutil.which("google-chrome")} --user-data-dir={prof} --no-first-run --no-default-browser-check --password-store=basic "$@"\n'); (run / "launch").chmod(0o700)
(apps / "google-chrome.desktop").write_text(f"[Desktop Entry]\nType=Application\nName=Google Chrome\nExec={run}/launch %u\nStartupWMClass=google-chrome\nMimeType=x-scheme-handler/http;x-scheme-handler/https;text/html;\n")
pathlib.Path(os.environ["XDG_CONFIG_HOME"], "mimeapps.list").write_text("[Default Applications]\nx-scheme-handler/http=google-chrome.desktop\nx-scheme-handler/https=google-chrome.desktop\ntext/html=google-chrome.desktop\n")
# What it has learned on this computer, also what was wrong.
data = pathlib.Path(os.environ["XDG_DATA_HOME"], "computer-dive"); data.mkdir(parents=True, exist_ok=True); known = pathlib.Path(os.environ["REAL_HOME"], ".local/share/computer-dive/learned.json")
if known.exists(): shutil.copy(known, data)
c = Core("--model", "sonnet", env={"DIVE_WEB": "", "HOME": os.environ["REAL_HOME"], "DIVE_LEARN": "off"}); print(c.ready); d = Desktop(); d.pump(1); d.hide_overview()
log, ui = [], []; w = c.connect("ctl"); w.write('{"t":"watch"}\n'); w.flush()
def reader(f, to):
    for l in f: to.append((T(), json.loads(l)))
for f, to in ((w, log), (c.ui, ui)): threading.Thread(target=reader, args=(f, to), daemon=True).start()
chrome = subprocess.Popen([run / "launch", "https://en.wikipedia.org/wiki/Accra"], env={**os.environ, "HOME": str(home)}, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
def soon(ok, secs=20):
    end = time.time() + secs
    while time.time() < end:
        if (r := ok()): return r
        time.sleep(.1)
def front(): return next((x for x in windows() if x["focused"]), {"title": "", "app": ""})
assert soon(lambda: "Accra" in front()["title"] or "Paint" in front()["title"], 40), windows()
soon(lambda: any(m["t"] == "level" for _, m in ui), 60)   # the speech model loads
# Their drawing has been open for a while: it is not still loading when they speak of it.
subprocess.run([run / "launch", "https://jspaint.app"], env={**os.environ, "HOME": str(home)}, capture_output=True, timeout=20); assert soon(lambda: "untitled - Paint" in front()["title"], 90), windows()
def other(title): return subprocess.Popen(["/usr/bin/python3", "-u", str(REPO / "tests/pages/odd.py"), title], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
def by_hand(part): sh("gdbus", "call", "--session", "--dest", "org.computerdive.Shell", "--object-path", "/org/computerdive/Shell", "--method", "org.computerdive.Shell.FocusWindow", str(next(x for x in windows() if part in x["title"])["id"]))
def busy(): return c.ask({"t": "busy"})[0]["busy"]
def free(secs): return soon(lambda: not busy(), secs)
def speak(name, volume=65536): sh("paplay", f"--volume={volume}", "--device=room", f"{CLIPS}/{name}.wav"); return T()
def kinds(t, *k): return [(at, m) for at, m in log if at >= t and m["t"] in k]
def heard(t): return " ".join(m.get("text", "") for at, m in log if at >= t and m["t"] in ("heard", "ignored", "clause"))
def begun(t, secs): return soon(lambda: next((at for at, m in ui if at > t and (m["t"] == "cursor" and m.get("act") != "idle")), None), secs)
def shot(n): d.shot(shots / f"real-{n}.png")
chromes = lambda: [x["title"] for x in windows() if "hrom" in x["app"]]
desk = other("Notes to self"); soon(lambda: "Notes" in front()["title"]); time.sleep(1); had = chromes(); print("before:", [x["title"] for x in windows()])
def tabs():
    r = c.look()["r"].split("\n")[0]; m = re.search(r"tab \d+ of (\d+)", r); return int(m[1]) if m else 0
def job(name, clip, secs):
    """Said, done to its end, with the user going to another window in the middle of it."""
    t = speak(clip); at = begun(t, 25); check(f"{name}: begins", bool(at), f"{at - t:.1f} s after the last word" if at else heard(t - 9)); behind = []; stop = threading.Event()
    def look():
        while not stop.is_set():
            f = front()
            if f["title"]: behind.append((T(), f["title"]))
            stop.wait(.25)
    threading.Thread(target=look, daemon=True).start()
    others = {w["title"] for w in windows() if "Paint" not in w["title"]} | {"Notes to self"}   # Paint may ask for a file in a window of its own
    soon(lambda: "Paint" in front()["title"], 20); time.sleep(4); shot(f"{name}-1"); back = None
    if busy():
        by_hand("Notes to self"); away = T(); back = soon(lambda: "Paint" in front()["title"] and T(), 45)
        if back: check(f"{name}: comes back to the front when the user has gone elsewhere", True, f"{back - away:.1f} s")
        elif busy(): check(f"{name}: comes back to the front when the user has gone elsewhere", False, front()["title"])
    done = free(secs); stop.set(); shot(f"{name}-2"); inf = [m["text"] for a, m in ui if a > t and m["t"] == "goal"]
    check(f"{name}: comes to an end", bool(done), f"{T() - t:.0f} s", inf)
    acts = [a for a, m in ui if a > t and m["t"] == "cursor" and m.get("act") not in (None, "idle")]; away = [(round(a - t, 1), w) for a in acts[1:] for w in [next((w for b, w in behind if b > a + .3), "Paint")] if w in others]
    check(f"{name}: every step is taken in the paint window, in front", len(acts) > 0 and not away, len(acts), "steps", away[:4]); stages = [a - t for a, m in ui if a > t and m["t"] == "cursor"]; print("    seen at", [round(s, 1) for s in stages][:40])
    check(f"{name}: no other browser window", len(chromes()) == len(had), chromes()); by_hand("Paint"); time.sleep(.5); shot(f"{name}-3"); n = tabs(); check(f"{name}: in the tab there is", n == 2, n, c.look()["r"].split("\n")[0])
if "draw" in parts:
    job("board", "board", 150); time.sleep(2); soon(lambda: not busy(), 5); by_hand("Notes to self"); time.sleep(2); job("alive", "alive", 150); by_hand("Notes to self")
if "name" in parts:
    t = speak("rule"); soon(lambda: kinds(t, "turn"), 30); free(30); soon(lambda: False, 32)
    t = speak("bare"); soon(lambda: False, 7); check("without the name it is left", "Kumasi" not in front()["title"], heard(t - 6))
    for clip in ("first", "middle", "last"):
        t = speak(clip); ok = soon(lambda: {"first": "Kumasi", "middle": "Tamale", "last": "Takoradi"}[clip] in front()["title"], 25); check(f"the name {clip}", bool(ok), f"{T() - t:.1f} s after the last word", heard(t - 9), front()["title"]); free(20); soon(lambda: False, 32)
    speak("everything"); time.sleep(6); free(20)
if "quiet" in parts:
    for db, clip, want in ((-12, "quiet1", "Volta"), (-20, "quiet2", "Cocoa"), (-26, "quiet3", "Gold")):
        t = speak(clip, int(65536 * 10 ** (db / 60))); ok = soon(lambda: want in front()["title"], 25); check(f"{-db} dB quieter", bool(ok), f"{T() - t:.1f} s after the last word", heard(t - 9), front()["title"]); free(20)
logs = REPO / "tests/logs"; logs.mkdir(exist_ok=True)
for f in pathlib.Path(os.environ["XDG_STATE_HOME"]).rglob("*.jsonl"): shutil.copy(f, logs / "real.jsonl")
desk.kill(); chrome.terminate(); c.close(); print("FAILED" if bad else "ALL PASSED", bad); sys.exit(bool(bad))
