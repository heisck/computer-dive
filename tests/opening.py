"""Apps open as from the dock: in front, with no "is ready" message, and nothing but the bead shows when it starts. No AI."""
from lib import *
bad = 0
def check(n, ok, *x): global bad; bad += not ok; print("ok  " if ok else "FAIL", n, *x, flush=True)
HERE = str(REPO).replace(' ', chr(92) * 2 + ' ')   # as an Exec line wants a path with a space in it
apps = pathlib.Path(os.environ["XDG_DATA_HOME"], "applications"); apps.mkdir(parents=True, exist_ok=True)
(apps / "zebra.desktop").write_text(f"[Desktop Entry]\nType=Application\nName=Zebra Notes\nExec=/usr/bin/python3 -u {str(REPO / 'tests/pages/window.py').replace(' ', chr(92) * 2 + ' ')} Zebra\n")
(apps / "dive.test.unreadable.desktop").write_text(f"[Desktop Entry]\nType=Application\nName=Unreadable Notes\nStartupWMClass=dive.test.unreadable\nExec=env GTK_A11Y=none /usr/bin/python3 {HERE}/tests/pages/unreadable.py\n")
import gi; gi.require_version("Atspi", "2.0")
from gi.repository import Atspi, GLib
def walk(n):
    try: name = n.get_name() or ""; return [name] * ("is ready" in name) + [x for i in range(n.get_child_count()) if (k := n.get_child_at_index(i)) for x in walk(k)]
    except GLib.Error: return []
def messages():
    """GNOME's "… is ready" is no notification on D-Bus, so it is read off the shell itself: the banner, and later its line in the message list."""
    while GLib.MainContext.default().iteration(False): pass
    d = Atspi.get_desktop(0); return [x for i in range(d.get_child_count()) if (a := d.get_child_at_index(i)) and a.get_name() == "gnome-shell" for x in (a.clear_cache() or walk(a))]
def until(f, s=8):
    end = time.time() + s
    while not (r := f()) and time.time() < end: time.sleep(.05)
    return r
def focused(title): return until(lambda: any(w["title"] == title and w["focused"] for w in windows()))
def shell(m, *a): return subprocess.run(["gdbus", "call", "--session", "-d", "org.computerdive.Shell", "-o", "/org/computerdive/Shell", "-m", "org.computerdive.Shell." + m, *a], capture_output=True, text=True).stdout
def windows(): return json.loads(eval(shell("GetWindows"))[0])
c = Core("--no-model", "--no-ui", "--no-voice", env={"DIVE_WEB": ""}); print(c.ready); time.sleep(4)
check("no window of any kind when it starts", windows() == [], windows())
other = subprocess.Popen(["/usr/bin/python3", "-u", str(REPO / "tests/pages/window.py"), "Other"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL); check("another app is in front to begin with", until(lambda: focused("Other"), 30))
for n in range(2):
    r = c.act({"do": "open", "on": "zebra notes"})[0]; f = [w["title"] for w in windows() if w["focused"]]; check(["it opens in front", "and comes back to the front"][n], r["ok"] and f == ["Zebra"] and r["r"].endswith('"dive.test.Zebra"'), r["r"], r["ms"], "ms", f)
    if not n: r = c.act({"do": "window", "op": "raise", "on": "Other"})
check("no message about it", not messages(), messages())
# And that one would have been seen: a window behind another that asks for attention by itself gets just that message.
go = os.path.join(os.environ["XDG_RUNTIME_DIR"], "push")
pushy = subprocess.Popen(["/usr/bin/python3", "-c", """import os, sys, gi; gi.require_version('Gtk', '4.0'); from gi.repository import Gtk, GLib
def build(app):
    w = Gtk.ApplicationWindow(application=app, title='Pushy', default_width=900, default_height=600); w.present()
    GLib.timeout_add(100, lambda: not (os.path.exists(sys.argv[1]) and (w.present() or True)))
app = Gtk.Application(application_id='dive.test.Pushy', flags=32); app.connect('activate', build); app.run([])""", go], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
focused("Pushy"); c.act({"do": "window", "op": "raise", "on": "Other"}); open(go, "w").close()
check("and one would have been seen", until(messages), messages())
pushy.terminate()
# A window that says nothing of itself is waited for once, not every time it is opened again.
c.act({"do": "open", "on": "unreadable notes"}); took = []
for _ in range(4):
    c.act({"do": "window", "op": "raise", "on": "Other"}); time.sleep(.3); r = c.act({"do": "open", "on": "unreadable notes"})[0]; took.append(r["ms"])
    if not (r["ok"] and [w["title"] for w in windows() if w["focused"]] == ["unreadable notes"]): check("it is in front", False, r)
check("an app that gives no text comes to the front in no time once that is known", sorted(took[1:])[1] < 200, took, "ms")
# A file goes to its app: that is done once its window is there, however long the app takes to start.
(apps / "notes.desktop").write_text(f"[Desktop Entry]\nType=Application\nName=Notes Reader\nExec=/usr/bin/python3 {HERE}/tests/pages/odd.py %f late=3.5\n")
(apps / "quiet.desktop").write_text("[Desktop Entry]\nType=Application\nName=Quiet Reader\nExec=true %f\n")
pathlib.Path(os.environ["XDG_CONFIG_HOME"], "mimeapps.list").write_text("[Default Applications]\ntext/markdown=notes.desktop\ntext/csv=quiet.desktop\n")
note = pathlib.Path(os.environ["XDG_RUNTIME_DIR"], "plan.md"); note.write_text("# plan\n")
r = c.ask({"t": "go", "code": f"open('{note}')"})[0]; f = [w["title"] for w in windows() if w["focused"]]
check("a file is open once its app shows it", f == [str(note)] and r["ms"] >= 3500, f, r["ms"], "ms", r["r"][:200])
r = c.act({"do": "open", "on": str(note)})[0]; check("and one already shown is there at once", r["ok"] and r["ms"] < 700, r["ms"], "ms", r["r"])
until(lambda: [w["title"] for w in windows()].count(str(note)) == 2, 30)  # the second start above brings a window of its own, late
# An app that takes a file into a window it has behind, and says nothing: that window is brought forward, not waited out.
table = pathlib.Path(os.environ["XDG_RUNTIME_DIR"], "plan.csv"); table.write_text("a,b\n")
holds = subprocess.Popen(["/usr/bin/python3", "-u", str(REPO / "tests/pages/odd.py"), str(table)], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL); until(lambda: focused(str(table)), 30)
c.act({"do": "window", "op": "raise", "on": "Other"}); focused("Other")
r = c.act({"do": "open", "on": str(table)})[0]; f = [w["title"] for w in windows() if w["focused"]]
check("a window that already holds the file is brought forward", r["ok"] and f == [str(table)] and r["ms"] < 6000, f, r["ms"], "ms")
holds.terminate()
other.terminate(); c.close(); print("FAILED" if bad else "ALL PASSED", bad); sys.exit(bool(bad))
