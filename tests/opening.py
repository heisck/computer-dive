"""Apps open as from the dock: in front, with no "is ready" message, and nothing but the bead shows when it starts. No AI."""
from lib import *
bad = 0
def check(n, ok, *x): global bad; bad += not ok; print("ok  " if ok else "FAIL", n, *x, flush=True)
apps = pathlib.Path(os.environ["XDG_DATA_HOME"], "applications"); apps.mkdir(parents=True, exist_ok=True)
(apps / "zebra.desktop").write_text(f"[Desktop Entry]\nType=Application\nName=Zebra Notes\nExec=/usr/bin/python3 -u {str(REPO / 'tests/pages/window.py').replace(' ', chr(92) * 2 + ' ')} Zebra\n")
said = subprocess.Popen(["dbus-monitor", "--session", "interface='org.freedesktop.Notifications'"], stdout=subprocess.PIPE, text=True); heard = []
import threading; threading.Thread(target=lambda: [heard.append(l) for l in said.stdout], daemon=True).start()
def shell(m, *a): return subprocess.run(["gdbus", "call", "--session", "-d", "org.computerdive.Shell", "-o", "/org/computerdive/Shell", "-m", "org.computerdive.Shell." + m, *a], capture_output=True, text=True).stdout
def windows(): return json.loads(eval(shell("GetWindows"))[0])
c = Core("--no-model", "--no-ui", "--no-voice", env={"DIVE_WEB": ""}); print(c.ready); time.sleep(4)
check("no window of any kind when it starts", windows() == [], windows())
other = subprocess.Popen(["/usr/bin/python3", "-u", str(REPO / "tests/pages/window.py"), "Other"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL); time.sleep(2)
for n in range(2):
    r = c.act({"do": "open", "on": "zebra notes"})[0]; f = [w["title"] for w in windows() if w["focused"]]; check(["it opens in front", "and comes back to the front"][n], r["ok"] and f == ["Zebra"], r["r"], r["ms"], "ms", f)
    if not n: r = c.act({"do": "window", "op": "raise", "on": "Other"})
check("no message about it", not any("is ready" in l for l in heard), [l for l in heard if "ready" in l])
said.terminate(); other.terminate(); c.close(); print("FAILED" if bad else "ALL PASSED", bad); sys.exit(bool(bad))
