"""A list that moves up a moment after one of its buttons was pressed, while the cursor is on its way to the next one: that one is pressed, not its neighbour. No model.

The order is only told: a button that moved is pressed by its own action, which GTK carries out later than a click that comes after it."""
import threading
from lib import *
APP = '''
import gi, sys; gi.require_version("Gtk", "4.0")
from gi.repository import GLib, Gtk
def build(app):
    w = Gtk.ApplicationWindow(application=app, title="Shifting", default_width=400, default_height=600); b = Gtk.Box(orientation=1); w.set_child(b)
    for i in range(1, 9):
        r = Gtk.Button(label=f"Leave {i}", height_request=50); b.append(r)
        def gone(r, i=i): print(i, flush=True); GLib.timeout_add(int(sys.argv[1]), lambda: b.remove(r) and False)
        r.connect("clicked", gone)
    w.present()
a = Gtk.Application(application_id="dive.test.Shifting"); a.connect("activate", build); a.run([])
'''
GO = "window('raise', 'Shifting'); wait(3200); for (const x of see('Leave').slice(0, 3)) click(x)"
wrong = swapped = 0; c = Core("--no-model", "--no-voice")
for late in (140, 150, 160, 180) * 3:
    p = subprocess.Popen(["/usr/bin/python3", "-c", APP, str(late)], stdout=subprocess.PIPE, text=True, env={**os.environ, "GTK_A11Y": "atspi"}); out = []
    threading.Thread(target=lambda: out.extend(l.strip() for l in p.stdout), daemon=True).start()
    for _ in range(10):  # on a busy computer the window takes its time
        time.sleep(1.5); r = c.ask({"t": "go", "code": GO}, limit=60)[0]["r"]
        if "window('raise'" not in r: break
    time.sleep(1); good = sorted(out) == ["1", "2", "3"]; wrong += not good; swapped += good and out != ["1", "2", "3"]
    print("ok  " if good else "FAIL", f"gone {late} ms after the press:", out, "" if good else r[:300].replace("\n", " "), flush=True); p.terminate(); p.wait(); time.sleep(.5)
c.close(); print("FAILED" if wrong else "ALL PASSED", f"{wrong} of 12 wrong, {swapped} in another order"); sys.exit(bool(wrong))
