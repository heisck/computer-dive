"""The settings window: one switch for the usual models, and without it provider, model and thinking for each of the four jobs. What else stands in the file stays. No AI."""
from lib import *
bad = 0; f = pathlib.Path(os.environ["XDG_CONFIG_HOME"], "computer-dive/settings.json"); f.parent.mkdir(parents=True, exist_ok=True)
def check(ok, *what): global bad; bad += not ok; print("ok  " if ok else "FAIL", *what, flush=True)
now = lambda: json.loads(f.read_text())
def until(what, s=5):
    end = time.time() + s
    while time.time() < end and not what(): time.sleep(.05)
    return what()
f.write_text(json.dumps({"browser": {"profile": "Default"}})); c = Core("--no-model", "--no-ui", "--no-voice")
go = lambda code: c.ask({"t": "go", "code": code}, limit=40)[0]["r"]
subprocess.run(["gnome-extensions", "prefs", os.environ["DIVE_UUID"]], check=True)
r = go("wait('Default', 15000); wait(500)"); shown = lambda r: [w for w in ("Main model", "Listener", "Lookout", "Coach") if w in r]
if os.environ.get("OUT"): go("window('maximize')")
check("Default" in r and not shown(r), "only the switch to begin with", r[-700:] if shown(r) else "")
r = go("click('Default'); wait(600); read()"); check(len(shown(r)) == 4, "off, the four jobs show", shown(r)); check(not any(w in r for w in ("STT", "TTS", "(auto)", "efresh")), "and nothing about voices, (auto) or refreshing")
if os.environ.get("OUT"): r = go("screenshot()"); print(r[:300]); [shutil.copy(p, os.environ["OUT"]) for p in pathlib.Path(os.environ["XDG_PICTURES_DIR"]).rglob("*.jpg")]
check(now() == {"browser": {"profile": "Default"}}, "nothing chosen, nothing written", now())
r = go("type(see('Provider')[0].id, 'ChatGPT'); wait(500)"); check(until(lambda: now().get("brain") == {"provider": "codex"}), "a provider is kept", now(), "" if "brain" in now() else r[:900])
r = go("type(see('Thinking')[0].id, 'High'); wait(500)"); check(until(lambda: now().get("brain") == {"provider": "codex", "effort": "high"}), "and how much it thinks", now())
go("click('Default'); wait(500)"); check(until(lambda: now() == {"browser": {"profile": "Default"}}), "back to the usual ones, the rest of the file stays", now())
c.close(); print("FAILED" if bad else "ALL PASSED", bad); sys.exit(bool(bad))
