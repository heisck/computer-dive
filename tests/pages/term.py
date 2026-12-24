"""A terminal like the desktop's own (the same VTE inside), which also runs where there is no systemd: ptyxis doesn't in the private desktop.   term.py FOLDER"""
import os, sys, gi
gi.require_version("Gtk", "4.0"); gi.require_version("Vte", "3.91")
from gi.repository import Gio, GLib, Gtk, Vte
def up(app):
    w = Gtk.ApplicationWindow(application=app, title=f"Terminal: {os.path.basename(sys.argv[1])}", default_width=820, default_height=520); t = Vte.Terminal(); w.set_child(t); w.present(); t.grab_focus()
    t.spawn_async(Vte.PtyFlags.DEFAULT, sys.argv[1], ["/bin/bash", "--norc"], ["PS1=\\w $ ", "TERM=xterm-256color", *[f"{k}={v}" for k, v in os.environ.items() if k not in ("PS1", "TERM")]], GLib.SpawnFlags.DEFAULT, None, None, -1, None, None)
    t.connect("child-exited", lambda *_: w.close())
a = Gtk.Application(application_id="dive.test.Terminal", flags=Gio.ApplicationFlags.NON_UNIQUE); a.connect("activate", up); a.run([])
