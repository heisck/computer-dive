#!/usr/bin/python3
"""The "app being controlled": a full-screen Wayland window that logs focus, clicks, keys. Half light and half dark, or
with --light, --dark or --busy all over, a white --page full of text, a --photo (--photo=FILE for one of your own) or a
--video: that picture and some bars, never still. --bare leaves out the title bar, so that it all lies right under the bead."""
import math
import os
import random
import sys

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Gdk", "4.0")
gi.require_version("GdkPixbuf", "2.0")
from gi.repository import Gdk, GdkPixbuf, Gio, GLib, Gtk  # noqa: E402

PHOTO = next((a.split("=", 1)[1] for a in sys.argv if a.startswith(("--photo=", "--video="))), "/usr/share/backgrounds/gnome/blendpills-l.jxl")
PICTURE = any(a.startswith(("--photo", "--video", "--page")) for a in sys.argv)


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


def page(_area, cr, width, height):
    """A page of text from edge to edge, as most of what lies under the bead is."""
    cr.set_source_rgb(1, 1, 1)
    cr.paint()
    cr.select_font_face("Sans")
    words = "Glass bends what lies behind it, most of all near its edge, so a straight line of text shows whether it does. ".split()
    pick = random.Random(3)
    for row in range(int(height / 19) + 1):
        heading = row % 9 == 0
        cr.set_font_size(17 if heading else 13)
        cr.set_source_rgb(*((0.1, 0.35, 0.85) if heading else (0.12, 0.13, 0.16)))
        cr.move_to(24, 16 + row * 19)
        cr.show_text(" ".join(pick.choice(words) for _ in range(80)))


class Picture:
    """A photo that covers the window; as a video it drifts, with bars crossing it, thirty times a second."""
    def __init__(self, area, moving):
        self.pixbuf, self.at, self.moving, self.scaled = GdkPixbuf.Pixbuf.new_from_file(PHOTO), 0.0, moving, None
        area.set_draw_func(self.draw)
        if moving:
            GLib.timeout_add(33, lambda: setattr(self, "at", self.at + 0.033) or area.queue_draw() or True)

    def draw(self, _area, cr, width, height):
        size = max(width / self.pixbuf.get_width(), height / self.pixbuf.get_height()) * (1.15 if self.moving else 1)
        w, h = math.ceil(self.pixbuf.get_width() * size), math.ceil(self.pixbuf.get_height() * size)
        if not self.scaled or self.scaled.get_width() != w:
            self.scaled = self.pixbuf.scale_simple(w, h, GdkPixbuf.InterpType.BILINEAR)
        x = (width - w) / 2 + (math.sin(self.at * 0.9) * (w - width) / 2 if self.moving else 0)
        Gdk.cairo_set_source_pixbuf(cr, self.scaled, x, 0 if not self.moving else (height - h) / 2)
        cr.paint()
        if self.moving:
            for i, colour in enumerate(((1, 1, 1), (0.05, 0.06, 0.1), (1, 0.8, 0.1))):
                cr.set_source_rgb(*colour)
                cr.rectangle((self.at * (90 + 40 * i) + i * 400) % (width + 60) - 60, 0, 18, height)
                cr.fill()


def activate(app):
    window = Gtk.ApplicationWindow(application=app, title="Backdrop")
    css = Gtk.CssProvider()
    css.load_from_string(".light{background:#fbfbfa;color:#3a3a3a}.dark{background:#1e2025;color:#c6c9d0}"
                         "label{font-size:14px} .light label{color:#555} .dark label{color:#aeb3bd}")
    Gtk.StyleContext.add_provider_for_display(Gdk.Display.get_default(), css, 800)
    if "--busy" in sys.argv:  # the worst case behind a light bead: saturated shapes and text everywhere
        window.set_child(Gtk.DrawingArea(hexpand=True, vexpand=True))
        window.get_child().set_draw_func(busy)
    if PICTURE:
        area = Gtk.DrawingArea(hexpand=True, vexpand=True)
        window.set_child(area)
        if "--page" in sys.argv:
            area.set_draw_func(page)
        else:
            window.picture = Picture(area, any(a.startswith("--video") for a in sys.argv))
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
    if "--busy" not in sys.argv and not PICTURE:
        window.set_child(columns)
    click = Gtk.GestureClick()
    click.set_propagation_phase(Gtk.PropagationPhase.CAPTURE)
    click.connect("pressed", lambda _g, _n, x, y: log("click", round(x), round(y)))
    window.add_controller(click)
    keys = Gtk.EventControllerKey()
    keys.connect("key-pressed", lambda _c, value, *_: log("key", hex(value)) or False)
    window.add_controller(keys)
    window.connect("notify::is-active", lambda *_: log("focus", int(window.is_active())))
    if "--bare" in sys.argv:
        window.set_decorated(False)
    if "--fullscreen" in sys.argv:
        window.fullscreen()
    else:
        window.maximize()
    window.present()


application = Gtk.Application(application_id="org.computerdive.Backdrop", flags=Gio.ApplicationFlags.HANDLES_COMMAND_LINE | Gio.ApplicationFlags.NON_UNIQUE)
application.connect("command-line", lambda app, _line: app.activate() or 0)
application.connect("activate", activate)
sys.exit(application.run([]))
