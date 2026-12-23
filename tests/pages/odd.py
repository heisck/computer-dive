"""A window with one field, that says what is typed into it: odd.py TITLE [late=SECONDS] [stubborn: won't close] [child: with a dialog over it]"""
import sys, time
import gi
gi.require_version("Gtk", "4.0")
from gi.repository import Gtk
title, how = sys.argv[1], sys.argv[2:]
time.sleep(float(next((h[5:] for h in how if h.startswith("late=")), 0)))
def build(app):
    w = Gtk.ApplicationWindow(application=app, title=title, default_width=520, default_height=300)
    e = Gtk.Entry(placeholder_text="Write here"); e.connect("changed", lambda e: print("typed", repr(e.get_text()), flush=True)); w.set_child(e)
    if "stubborn" in how: w.connect("close-request", lambda *_: True)
    w.present(); e.grab_focus()
    if "child" in how: Gtk.Window(transient_for=w, modal=True, title=title + " asks", default_width=300, default_height=120, resizable=False).present()
app = Gtk.Application(application_id="dive.test." + title.split(" (")[0].replace(" ", ""), flags=32); app.connect("activate", build); app.run([])
