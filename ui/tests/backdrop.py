#!/usr/bin/python3
"""The "app being controlled": a full-screen Wayland window that logs focus, clicks, keys. Half light and half dark, or
with --light, --dark or --busy all over."""
import random
import sys

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Gdk", "4.0")
from gi.repository import Gdk, Gio, Gtk  # noqa: E402


def log(*parts):
    print(*parts, flush=True)


def busy(_area, cr, width, height):
    pick = random.Random(7)
    cr.set_source_rgb(0.93, 0.9, 0.86)
    cr.paint()
    for _ in range(900):
        cr.set_source_rgb(pick.random(), pick.random(), pick.random())
        cr.rectangle(pick.uniform(-40, width), pick.uniform(-20, height), pick.uniform(8, 130), pick.uniform(4, 60))
        cr.fill()
    cr.select_font_face("Sans")
    for row in range(int(height / 26)):
        cr.set_font_size(16)
        cr.set_source_rgb(*((0, 0, 0) if row % 2 else (1, 1, 1)))
        cr.move_to(pick.uniform(0, 60), 18 + row * 26)
        cr.show_text("Breaking news · 48% off today · Watch now · Subscribe · Share · Comment " * 3)


def activate(app):
    window = Gtk.ApplicationWindow(application=app, title="Backdrop")
    css = Gtk.CssProvider()
    css.load_from_string(".light{background:#fbfbfa;color:#3a3a3a}.dark{background:#1e2025;color:#c6c9d0}"
                         "label{font-size:14px} .light label{color:#555} .dark label{color:#aeb3bd}")
    Gtk.StyleContext.add_provider_for_display(Gdk.Display.get_default(), css, 800)
    if "--busy" in sys.argv:  # the worst case behind a light bead: saturated shapes and text everywhere
        window.set_child(Gtk.DrawingArea(hexpand=True, vexpand=True))
        window.get_child().set_draw_func(busy)
    columns = Gtk.Box(homogeneous=True)
    for side, text in (("light", "Settings · Appearance · Subscribe · Videos · Playlists · Search"),
                       ("dark", "$ cargo test --release    running 48 tests    test result: ok")):
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=14, hexpand=True, vexpand=True)
        box.add_css_class(side)
        for row in range(24):
            box.append(Gtk.Label(label=text, xalign=0, margin_start=24, ellipsize=3))
        if "--light" in sys.argv or "--dark" in sys.argv:
            box.remove_css_class(side)
            box.add_css_class("dark" if "--dark" in sys.argv else "light")
        columns.append(box)
    if "--busy" not in sys.argv:
        window.set_child(columns)
    click = Gtk.GestureClick()
    click.set_propagation_phase(Gtk.PropagationPhase.CAPTURE)
    click.connect("pressed", lambda _g, _n, x, y: log("click", round(x), round(y)))
    window.add_controller(click)
    keys = Gtk.EventControllerKey()
    keys.connect("key-pressed", lambda _c, value, *_: log("key", hex(value)) or False)
    window.add_controller(keys)
    window.connect("notify::is-active", lambda *_: log("focus", int(window.is_active())))
    if "--fullscreen" in sys.argv:
        window.fullscreen()
    else:
        window.maximize()
    window.present()


application = Gtk.Application(application_id="org.computerdive.Backdrop", flags=Gio.ApplicationFlags.HANDLES_COMMAND_LINE | Gio.ApplicationFlags.NON_UNIQUE)
application.connect("command-line", lambda app, _line: app.activate() or 0)
application.connect("activate", activate)
sys.exit(application.run([]))
