"""A window that can't be read (run it with GTK_A11Y=none): a long list, which says how far it is scrolled and every key it gets."""
import gi
gi.require_version("Gtk", "4.0")
from gi.repository import Gtk, Gdk

def build(app):
    w = Gtk.ApplicationWindow(application=app, title="unreadable notes", default_width=700, default_height=560)
    keys = Gtk.EventControllerKey(propagation_phase=Gtk.PropagationPhase.CAPTURE)
    keys.connect("key-pressed", lambda _, v, *a: print("key", Gdk.keyval_name(v), flush=True)); w.add_controller(keys)
    s = Gtk.ScrolledWindow(); l = Gtk.Box(orientation=1); s.set_child(l); w.set_child(s)
    for i in range(300): l.append(Gtk.Label(label=f"Line {i + 1}"))
    s.get_vadjustment().connect("value-changed", lambda a: print("at", int(a.get_value()), flush=True))
    w.maximize(); w.present()
app = Gtk.Application(application_id="dive.test.unreadable", flags=32); app.connect("activate", build); app.run([])
