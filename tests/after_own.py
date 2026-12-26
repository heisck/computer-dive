"""A button pressed by its own action, which a list that may move up needs, is done before the one clicked after it: nothing is saved without what was
taken out just before. No model."""
from lib import *
APP = '''
import gi; gi.require_version("Gtk", "4.0")
from gi.repository import Gtk
def build(app):
    w = Gtk.ApplicationWindow(application=app, title="Order", default_width=420, default_height=400); b = Gtk.Box(orientation=1); w.set_child(b)
    for i in range(1, 5):
        r = Gtk.Button(label=f"Remove {i}", height_request=40); b.append(r); r.connect("clicked", lambda r, i=i: (print(i, flush=True), b.remove(r)))
    s = Gtk.Button(label="Save", height_request=70, halign=Gtk.Align.END, valign=Gtk.Align.END, vexpand=True); b.append(s); s.connect("clicked", lambda _: print("save", flush=True)); w.present()
a = Gtk.Application(application_id="dive.test.Order"); a.connect("activate", build); a.run([])
'''
bad = 0; c = Core("--no-model", "--no-ui", "--no-voice")
for n in range(6):
    p = subprocess.Popen(["/usr/bin/python3", "-c", APP], stdout=subprocess.PIPE, text=True, env={**os.environ, "GTK_A11Y": "atspi"}); time.sleep(2.5)
    r = c.ask({"t": "go", "code": "window('raise', 'Order'); wait(300); click('Remove 1'); click('Remove 2'); click('Save')"}, limit=60)[0]["r"]; time.sleep(.8); p.kill(); out = p.stdout.read().split(); ok = out == ["1", "2", "save"]
    bad += not ok; print("ok  " if ok else "FAIL", out, "" if ok else r[:300].replace("\n", " / "), flush=True); time.sleep(.3)
c.close(); print("FAILED" if bad else "ALL PASSED", bad); sys.exit(bool(bad))
