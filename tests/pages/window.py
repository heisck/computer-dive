"""A window with what apps are hard to use for: buttons with only a picture, sliders, a long list, a field that hides from readers."""
import sys, time
import gi
gi.require_version("Gtk", "4.0")
from gi.repository import Gtk, Gdk

def say(*a): print(*a, flush=True)
def build(app):
    w = Gtk.ApplicationWindow(application=app, title=sys.argv[1], default_width=700, default_height=560)
    b = Gtk.Box(orientation=1, spacing=6); w.set_child(b)
    top = Gtk.Box(spacing=6); b.append(top)
    icon = Gtk.Button(icon_name="edit-delete-symbolic", tooltip_text="Move to Trash"); icon.connect("clicked", lambda *_: say("trash")); top.append(icon)
    late = Gtk.Button(label="Start"); top.append(late); done = Gtk.Label(label=""); top.append(done)
    late.connect("clicked", lambda *_: (say("start"), __import__("gi.repository.GLib", fromlist=["GLib"]).timeout_add(700, lambda: done.set_label("Export finished"))))
    over = Gtk.Button(label="Hover here"); m = Gtk.EventControllerMotion(); m.connect("enter", lambda *_: say("hovered")); over.add_controller(m); top.append(over)
    for name, kind in (("Brightness", Gtk.Scale), ("Copies", Gtk.SpinButton)):
        s = kind.new_with_range(*((0,) if kind is Gtk.Scale else ()), 0, 100, 1); s.update_property([Gtk.AccessibleProperty.LABEL], [name]); s.connect("value-changed", lambda x, n=name: say(n, int(x.get_value()))); b.append(s)
    shy = Gtk.TextView(accessible_role=Gtk.AccessibleRole.PRESENTATION); shy.set_size_request(-1, 60); b.append(shy)
    shy.get_buffer().connect("changed", lambda t: say("shy", repr(t.get_property("text"))))
    clip = Gtk.Button(label="Show clipboard"); clip.connect("clicked", lambda *_: w.get_clipboard().read_text_async(None, lambda c, r: say("clip", repr(c.read_text_finish(r))))); top.append(clip)
    put = Gtk.Button(label="Copy mine"); put.connect("clicked", lambda *_: w.get_clipboard().set("the user's own words")); top.append(put)
    s = Gtk.ScrolledWindow(vexpand=True); l = Gtk.Box(orientation=1); s.set_child(l); b.append(s)
    for i in range(130): l.append(Gtk.CheckButton(label=f"Row {i + 1}"))
    w.present(); shy.grab_focus()
    # Known to the desktop, and drawn only this many seconds later.
    if len(sys.argv) > 2: w.get_display().sync(); time.sleep(float(sys.argv[2]))
app = Gtk.Application(application_id="dive.test." + sys.argv[1].replace(" ", "")); app.connect("activate", build); app.run([])
