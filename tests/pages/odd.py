"""A window with one field, that says what is typed into it: odd.py TITLE [late=SECONDS] [stubborn: won't close] [child: with a dialog over it] [slow: a button "Think", and one "Carry on" that comes a second after it] [blank=SECONDS: not drawn for so long] [to=ID: a button "Hand over", with which that window comes to the front]"""
import sys, time
import gi
gi.require_version("Gtk", "4.0")
from gi.repository import Gio, GLib, Gtk
title, how = sys.argv[1], sys.argv[2:]
time.sleep(float(next((h[5:] for h in how if h.startswith("late=")), 0)))
def build(app):
    w = Gtk.ApplicationWindow(application=app, title=title, default_width=520, default_height=300)
    e = Gtk.Entry(placeholder_text="Write here"); e.connect("changed", lambda e: print("typed", repr(e.get_text()), flush=True)); w.set_child(e)
    if "slow" in how:
        x = Gtk.Box(); b = Gtk.Button(label="Think"); w.set_child(x); x.append(e); x.append(b); late = []
        def think(_):
            while late: x.remove(late.pop())
            GLib.timeout_add(1000, lambda: (late.append(Gtk.Button(label="Carry on")), x.append(late[-1])) and False)
        b.connect("clicked", think)
        if to := next((h[3:] for h in how if h.startswith("to=")), ""):
            h = Gtk.Button(label="Hand over"); x.append(h); h.connect("clicked", lambda _: Gio.bus_get_sync(Gio.BusType.SESSION).call_sync(
                "org.computerdive.Shell", "/org/computerdive/Shell", "org.computerdive.Shell", "FocusWindow", GLib.Variant("(t)", (int(to),)), None, 0, 2000))
    if blank := next((float(h[6:]) for h in how if h.startswith("blank=")), 0):
        d = Gtk.DrawingArea(content_height=20); x = Gtk.Box(orientation=1); w.set_child(x); x.append(e); x.append(d); left = [blank]; d.set_draw_func(lambda *_: left and time.sleep(left.pop()))
    w.present(); e.grab_focus()
    if "child" in how: Gtk.Window(transient_for=w, modal=True, title=title + " asks", default_width=300, default_height=120, resizable=False).present()
app = Gtk.Application(application_id="dive.test." + title.split(" (")[0].replace(" ", ""), flags=32); app.connect("activate", build); app.run([])
