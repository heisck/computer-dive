#!/usr/bin/python3
"""Computer Dive's Linux window host: shows the pages in ui/web and bridges them to the core. From the bottom up: overlay.html
(ink and widgets, over the whole screen), answer.html (only as large as the answer), the cursor, and panel.html (the bead).

All windows are XWayland windows on purpose. GNOME Wayland gives a native window no way to stay on top or to choose its
position, while an override-redirect X window does both, above fullscreen apps too, without any extension, and can never
take focus. Such a window can't be typed in either, so the panel turns into an ordinary window while the user types.
With the Computer Dive Shell extension loaded, taking over with mouse or Esc works.

What moves all the time (the cursor, a click's rings, the bead at work) comes from the pages as finished pixels and is shown in
small windows of its own (Sprite): through a page's window, each frame costs a copy of all of it to the GPU and back.

The bead can be dragged to the top or bottom of the screen, left, centre or right; that and whether it makes its one sound,
at the start, and the colours the user wants are kept in $XDG_CONFIG_HOME/computer-dive/ui.json.

Env: DIVE_SOCK, DIVE_TOKEN (see docs/PROTOCOL.md). Options: --exit-with-core, --measure.
"""
import os
import sys
import time

STARTED = time.monotonic()
os.environ["GDK_BACKEND"] = "x11"
# Keeps our windows out of the accessibility tree, so the agent reads the user's apps and never itself.
os.environ["NO_AT_BRIDGE"] = "1"
os.environ["GTK_A11Y"] = "none"
# WebKit's GPU painting leaves a transparent window blank on software GL (VMs, missing drivers); CPU painting works on
# both. The non-DMA-BUF renderer fails the same way, so a workaround variable set for other apps is dropped here.
os.environ.setdefault("WEBKIT_SKIA_ENABLE_CPU_RENDERING", "1")
os.environ.pop("WEBKIT_DISABLE_DMABUF_RENDERER", None)
# Don't set GDK_GL=disable to save CPU: it leaves parts of the transparent windows unpainted (host_test.py catches it).

import base64
import ctypes
import json
import math
import re
import signal
import subprocess

import cairo
import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
gi.require_version("GdkX11", "3.0")
gi.require_version("WebKit2", "4.1")
from gi.repository import Gdk, GdkX11, Gio, GLib, Gtk, WebKit2  # noqa: E402

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from links import CoreLink, ShellLink, log  # noqa: E402

WEB = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "web")
SOUNDS = os.path.join(WEB, "..", "sounds")
PANEL_W, PANEL_H = 360, 132  # the bead, the text field and their margins; see panel.css
CLONE_H = 330  # with the panel for one's own voice (clone.css)
PREFS = os.path.join(os.environ.get("XDG_CONFIG_HOME") or os.path.expanduser("~/.config"), "computer-dive", "ui.json")
MIME = {".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".svg": "image/svg+xml"}
ROUTES = {"cursor": ("answer",), "predict": ("overlay",), "draw": ("overlay",), "erase": ("overlay", "answer"),
          "widget": ("overlay",), "widget_close": ("overlay",), "state": ("overlay", "answer", "panel"), "say": ("answer",),
          "say_delta": ("answer",), "say_move": ("answer",), "level": ("panel",), "goal": ("panel",), "clone": ("panel",), "clone_level": ("panel",), "vad": ("answer", "panel")}
# What each page is allowed to say to the core. The overlay hosts model-made widgets, so it may only report their events.
MAY_SEND = {"panel": {"text", "typing", "stop", "mic", "quit", "clone"}, "overlay": {"widget_event"}, "answer": {"note"}}
# Which sprites each page may show, for the same reason: the overlay none.
SPRITES = {"panel": {"bead"}, "answer": {"cursor", "ring", "streak"}}
# The names the Shell extension knows our windows by, to lay glass under them.
PANES = {"panel": "bead", "answer": "answer", "overlay": "overlay"}
TONES = {"clear", "light", "dark"}
# Runs in its own script world, top frame only: widget frames can't reach the native message handler.
RELAY = "document.addEventListener('dive-out', (e) => window.webkit.messageHandlers.dive.postMessage(String(e.detail)));"
# Tells bridge.js to speak through that relay.
BRIDGE = ("window.__DIVE_HOST__ = (text) => document.dispatchEvent(new CustomEvent('dive-out', { detail: text }));")


def nowhere():
    """The input region of a window that takes no clicks: one pixel on its left edge. After an entirely empty region
    GNOME can miss the next one, and from then on clicks fall through whatever we show."""
    return cairo.Region(cairo.RectangleInt(0, 211, 1, 1))


def see_through(window):
    """What a window gains when it grows is filled by the X server, with black unless told otherwise, until the page has drawn on it."""
    display = ctypes.CDLL("libgdk-3.so.0").gdk_x11_get_default_xdisplay
    display.restype = ctypes.c_void_p
    ctypes.CDLL("libX11.so.6").XSetWindowBackground(ctypes.c_void_p(display()), ctypes.c_ulong(window.get_window().get_xid()), ctypes.c_ulong(0))


def rounded(x, y, w, h):
    """The rows of a shape with round ends, as the bead and the text field have, for a region."""
    r, rows = min(w, h) / 2, []
    for row in range(h):
        off = max(r - row - 0.5, row + 0.5 - (h - r), 0)
        inset = round(r - max(0, r * r - off * off) ** 0.5)
        rows.append(cairo.RectangleInt(x + inset, y + row, max(0, w - 2 * inset), 1))
    return rows


class Page:
    def __init__(self, app, name, window, related=None):
        self.app, self.name, self.window, self.ready, self.queue, self.rects, self.controls = app, name, window, False, [], [], []
        self.region, self.sized = nowhere(), None      # where it takes clicks, and how large it was last
        window.connect("configure-event", self.resized)
        manager = WebKit2.UserContentManager()
        manager.register_script_message_handler_in_world("dive", "dive")
        manager.connect("script-message-received::dive", self.received)
        manager.add_script(WebKit2.UserScript.new_for_world(RELAY, WebKit2.UserContentInjectedFrames.TOP_FRAME,
                                                            WebKit2.UserScriptInjectionTime.START, "dive", None, None))
        manager.add_script(WebKit2.UserScript.new(BRIDGE, WebKit2.UserContentInjectedFrames.TOP_FRAME,
                                                  WebKit2.UserScriptInjectionTime.START, None, None))
        extra = {"related_view": related} if related else {"web_context": app.context}
        self.view = WebKit2.WebView(user_content_manager=manager, **extra)
        self.view.set_background_color(Gdk.RGBA(0, 0, 0, 0))
        settings = self.view.get_settings()
        # Leave the acceleration policy alone: with NEVER, a transparent view repaints only the damaged pixels and the
        # rest of the window goes blank (host_test.py checks for this).
        for key, value in {"enable-webgl": False, "enable-media-stream": False, "enable-dns-prefetching": False,
                           "enable-page-cache": False, "enable-developer-extras": False, "enable-html5-database": False,
                           "enable-html5-local-storage": False, "enable-smooth-scrolling": False,
                           "javascript-can-open-windows-automatically": False,
                           "enable-write-console-messages-to-stdout": bool(os.environ.get("DIVE_UI_DEBUG"))}.items():
            settings.set_property(key, value)
        self.view.connect("decide-policy", self.decide)
        self.view.connect("context-menu", lambda *_: True)
        self.view.connect("web-process-terminated", self.crashed)
        window.add(self.view)
        self.view.load_uri(f"dive://app/{name}.html")

    def decide(self, _view, decision, kind):
        if kind == WebKit2.PolicyDecisionType.RESPONSE:
            return False
        uri = decision.get_navigation_action().get_request().get_uri()
        if uri.startswith("dive://app/") or uri in ("about:srcdoc", "about:blank"):
            return False
        decision.ignore()
        return True

    def crashed(self, view, reason):
        log(self.name, "web process ended:", reason.value_nick, "- reloading")
        self.ready = False
        for name in SPRITES.get(self.name, ()):  # nothing else would take down what it was showing
            self.app.sprites[name].hide()
        view.reload()

    def received(self, _manager, result):
        try:
            message = json.loads(result.get_js_value().to_string())
            self.app.from_page(self, message)
        except (ValueError, TypeError, KeyError, AttributeError) as error:
            log("bad page message:", error)

    def post(self, messages):
        if not self.ready:
            self.queue = (self.queue + messages)[-500:]
            return
        script = f"dive.recv({json.dumps(messages, separators=(',', ':'))})"
        self.view.evaluate_javascript(script, -1, None, None, None, None, None)

    def set_shape(self, rects, scale, holes=()):
        self.rects = rects

        def area(x, y, w, h):
            return cairo.RectangleInt(int(x * scale), int(y * scale), int(w * scale) + 1, int(h * scale) + 1)

        region = cairo.Region()
        for rect in rects:
            region.union(area(*rect))
        for rect in holes:
            region.subtract(area(*rect))
        self.region = nowhere() if region.is_empty() else region
        self.shape()

    def shape(self):
        if not self.app.passing:
            self.window.input_shape_combine_region(self.region)

    def resized(self, _window, event):
        # The desktop cuts that area to the window as it is when it hears of it: told before the window has grown, what is new of
        # it lets every click through.
        if (event.width, event.height) != self.sized:
            self.sized = (event.width, event.height)
            self.shape()


class Sprite:
    """Finished pixels in a small window that takes no clicks. It stays mapped, empty, so the next picture shows at once."""

    def __init__(self, window, top=False):
        self.window, self.top, self.picture, self.at, self.size, self.shown = window, top, None, None, (1, 1), False
        window.resize(1, 1)
        window.realize()
        self.gdk = window.get_window()
        self.gdk.input_shape_combine_region(cairo.Region(), 0, 0)
        window.connect("draw", lambda _window, context: self.paint(context) or True)
        window.show()

    def show(self, x, y, width, height, pixels):
        """`x`, `y` in GDK's pixels, `width` and `height` in the screen's own, of which GDK may count two or more as one."""
        factor = self.window.get_scale_factor()
        self.picture = cairo.ImageSurface.create_for_data(bytearray(pixels), cairo.FORMAT_ARGB32, width, height, width * 4)
        self.picture.set_device_scale(factor, factor)
        size = (-(-width // factor), -(-height // factor))
        if size != self.size:
            self.size = size
            self.window.set_size_request(*size)
            self.window.resize(*size)
            self.gdk.move_resize(x, y, *size)
        elif (x, y) != self.at:
            self.gdk.move(x, y)
        self.at = (x, y)
        if self.top and not self.shown:
            self.gdk.raise_()  # the panel comes to the top whenever it changes its kind of window
        self.shown = True
        # Straight onto the window: GTK's own way makes and frees a buffer for every frame.
        self.paint(Gdk.cairo_create(self.gdk))

    def paint(self, context):
        context.set_operator(cairo.OPERATOR_SOURCE)
        if self.picture:
            context.set_source_surface(self.picture, 0, 0)
        else:
            context.set_source_rgba(0, 0, 0, 0)
        context.paint()
        context.get_target().flush()  # without it nothing arrives when this isn't one of GTK's own draws

    def hide(self):
        if self.shown:
            self.picture, self.shown = None, False
            self.paint(Gdk.cairo_create(self.gdk))


def colours(asked):
    """Those of `asked` that can be used: a part of ours, and its colour as #rrggbb."""
    return {part: asked[part] for part in ("orb", "liquid", "cursor") if re.fullmatch("#[0-9a-f]{6}", str(asked.get(part)))}


class Streak(Sprite):
    """What the cursor leaves behind when it is fast: one ribbon along the way it took, faded at its sides and towards its end.
    Its window is as large as the flight, from its beginning to its end, so it is drawn in short pieces: nearly all of it is empty."""
    PIECE = 6  # points of the way

    def __init__(self, window):
        super().__init__(window)
        self.sheet = cairo.ImageSurface(cairo.FORMAT_ARGB32, 1, 1)  # what the window shows; drawn here, it takes the X server no work
        self.drawn, self.touched = [], []  # the boxes that the ribbon is in, and those to be sent
        see_through(window)

    def follow(self, box, color, way, scale):
        """`box` and `way` ([x, y, half its width, how much of it shows], oldest first) in desktop coordinates."""
        left, top = round(box[0] * scale), round(box[1] * scale)
        size = tuple(max(1, min(round(v * scale), 10000)) for v in box[2:4])
        if (left, top) != self.at or size != self.size:
            self.at, self.size, self.drawn = (left, top), size, []
            self.sheet = cairo.ImageSurface(cairo.FORMAT_ARGB32, *size)
            self.window.set_size_request(*size)
            self.window.resize(*size)
            self.gdk.move_resize(left, top, *size)
        self.shown = True
        points, sides = [], []
        for x, y, half, much in way:
            x, y = x * scale - left, y * scale - top
            if not points or math.hypot(x - points[-1][0], y - points[-1][1]) >= 1:
                points.append((x, y, half * scale, much))
        for i, (x, y, half, _much) in enumerate(points):
            before, after = points[max(0, i - 1)], points[min(len(points) - 1, i + 1)]
            dx, dy = after[0] - before[0], after[1] - before[1]
            far = math.hypot(dx, dy) or 1
            sides.append((x - dy / far * half, y + dx / far * half, x + dy / far * half, y - dx / far * half))
        self.lay([self.piece(points, sides, color, i, min(i + self.PIECE, len(points) - 1)) for i in range(0, len(points) - 1, self.PIECE)])

    def lay(self, pieces):
        context = cairo.Context(self.sheet)
        context.set_operator(cairo.OPERATOR_CLEAR)
        for box in self.drawn:
            context.rectangle(*box)
        context.fill()
        # Every pixel belongs to one piece only: where two both drew, a dot would show.
        context.set_operator(cairo.OPERATOR_SOURCE)
        context.set_antialias(cairo.ANTIALIAS_NONE)
        for ribbon, edge, _box in pieces:
            context.set_source(ribbon)
            for point in edge:
                context.line_to(*point)
            context.fill()
        new = [box for *_, box in pieces]
        self.touched, self.drawn = [box for box in self.drawn if box not in new] + new, new
        self.paint(Gdk.cairo_create(self.gdk))

    @staticmethod
    def piece(points, sides, color, start, end):
        """The ribbon from one point to another, the outline of that, and the box it is in."""
        ribbon = cairo.MeshPattern()
        for i in range(max(0, start - 1), min(end + 1, len(points) - 1)):  # a little of its neighbours, so there is no seam
            for side in (0, 2):
                ribbon.begin_patch()
                ribbon.move_to(*points[i][:2])
                for corner in (points[i + 1][:2], sides[i + 1][side:side + 2], sides[i][side:side + 2]):
                    ribbon.line_to(*corner)
                for corner, much in enumerate((points[i][3], points[i + 1][3], 0, 0)):
                    ribbon.set_corner_color_rgba(corner, *color, much)
                ribbon.end_patch()
        edge = [side[:2] for side in sides[start:end + 1]] + [side[2:] for side in reversed(sides[start:end + 1])]
        x, y = (math.floor(min(p[i] for p in edge)) for i in (0, 1))
        return ribbon, edge, (x, y, math.ceil(max(p[0] for p in edge)) - x, math.ceil(max(p[1] for p in edge)) - y)

    def paint(self, context):
        context.set_operator(cairo.OPERATOR_SOURCE)
        context.set_source_surface(self.sheet, 0, 0)
        for box in self.touched:  # one by one: together they would be sent as one that holds them all
            context.rectangle(*box)
            context.fill()
        context.get_target().flush()

    def hide(self):
        if self.shown:
            self.shown = False
            self.lay([])
            self.sheet = cairo.ImageSurface(cairo.FORMAT_ARGB32, 1, 1)
            # Nothing of it is left for GNOME to lay over the screen.
            self.at, self.size = None, (1, 1)
            self.window.set_size_request(1, 1)
            self.window.resize(1, 1)
            self.gdk.resize(1, 1)


def load_prefs():
    prefs = {"v": "top", "h": "center", "hello": True, "colors": {}}
    try:
        with open(PREFS) as file:
            saved = json.load(file)
        # Before the bead there was a pill in the right corner, remembered along with "minimised"; the bead starts afresh.
        if "minimised" not in saved:
            prefs.update({k: saved[k] for k, ok in (("v", ("top", "bottom")), ("h", ("left", "center", "right")),
                                                    ("hello", (True, False))) if saved.get(k) in ok})
            prefs["colors"] = colours(saved.get("colors") or {})
    except FileNotFoundError:
        pass
    except (OSError, ValueError, AttributeError, TypeError) as error:
        log("could not read", PREFS, "-", error)
    return prefs


def save_prefs(prefs):
    try:
        os.makedirs(os.path.dirname(PREFS), exist_ok=True)
        with open(PREFS + ".new", "w") as file:
            json.dump(prefs, file)
        os.replace(PREFS + ".new", PREFS)
    except OSError as error:
        log("could not save", PREFS, "-", error)


class App:
    def __init__(self, exit_with_core, measure):
        self.exit_with_core, self.measure = exit_with_core, measure
        self.mode, self.scale, self.previous_focus = "idle", 1.0, None
        self.core = self.shell = None
        self.holes, self.panel_rects, self.tall = [], [], False
        self.prefs, self.grab, self.dark = load_prefs(), None, False
        self.typing, self.typing_since = False, 0.0
        self.glass = {}  # page -> (its width, the lenses it asked for)
        self.connected, self.passing, self.greeted = False, 0, False
        self.settings = None  # GNOME's own, for its dark preference and how large the user has their pointer

        GLib.set_prgname("computer-dive")
        Gdk.set_program_class("computer-dive")
        self.context = WebKit2.WebContext.new_ephemeral()
        self.context.register_uri_scheme("dive", self.serve)
        security = self.context.get_security_manager()
        security.register_uri_scheme_as_secure("dive")
        security.register_uri_scheme_as_cors_enabled("dive")
        self.context.set_cache_model(WebKit2.CacheModel.DOCUMENT_VIEWER)
        # Nothing here needs the network. A dead proxy is the backstop behind the widgets' CSP.
        proxy = WebKit2.NetworkProxySettings.new("http://127.0.0.1:9", None)
        self.context.set_network_proxy_settings(WebKit2.NetworkProxyMode.CUSTOM, proxy)

        self.density, self.desktop, self.answer_at, self.answer_holes = 1.0, (0, 0), None, []
        self.answer_place = None  # as the page asked for it, in desktop coordinates
        self.overlay_window = self.window(Gtk.WindowType.POPUP)
        self.answer_window = self.window(Gtk.WindowType.POPUP)
        self.panel_window = self.window(Gtk.WindowType.TOPLEVEL)
        panel = self.panel_window
        panel.set_decorated(False)
        panel.set_type_hint(Gdk.WindowTypeHint.UTILITY)
        panel.set_keep_above(True)
        panel.set_skip_taskbar_hint(True)
        panel.set_skip_pager_hint(True)
        panel.stick()
        panel.set_focus_on_map(False)
        panel.connect("focus-out-event", lambda *_: self.keyboard(False))
        self.place()

        panel.realize()
        panel.get_window().set_override_redirect(True)
        overlay = Page(self, "overlay", self.overlay_window)
        self.pages = {"overlay": overlay, "answer": Page(self, "answer", self.answer_window, related=overlay.view),
                      "panel": Page(self, "panel", self.panel_window, related=overlay.view)}
        # Each one shown lies on top of those before it.
        self.sprites = {}
        for name in ("overlay", "answer", "streak", "ring", "cursor", "panel", "bead"):
            if name in self.pages:
                self.pages[name].set_shape([], 1)
                self.pages[name].window.show_all()
                see_through(self.pages[name].window)
            elif name == "streak":
                self.sprites[name] = Streak(self.window(Gtk.WindowType.POPUP))
            else:
                self.sprites[name] = Sprite(self.window(Gtk.WindowType.POPUP), top=name == "bead")

        self.follow_theme()
        screen = Gdk.Screen.get_default()
        screen.connect("size-changed", lambda *_: self.place(update=True))
        screen.connect("monitors-changed", lambda *_: self.place(update=True))
        for name, pane in PANES.items():
            self.pages[name].window.set_title(f"Computer Dive {pane}")
        self.core = CoreLink(self.from_core, self.core_state)
        self.shell = ShellLink(self.shell_state, self.user_input)

    def window(self, kind):
        window = Gtk.Window(type=kind)
        window.set_title("Computer Dive")
        visual = window.get_screen().get_rgba_visual()
        if visual:
            window.set_visual(visual)
        window.set_app_paintable(True)
        window.set_accept_focus(False)
        window.connect("delete-event", lambda *_: True)
        return window

    def serve(self, request):
        name = request.get_path().lstrip("/")
        try:
            if "/" in name or name.startswith("."):
                raise OSError("outside the web folder")
            with open(os.path.join(WEB, name), "rb") as file:
                data = file.read()
        except OSError as error:
            request.finish_error(GLib.Error.new_literal(Gio.io_error_quark(), str(error), Gio.IOErrorEnum.NOT_FOUND))
            return
        stream = Gio.MemoryInputStream.new_from_bytes(GLib.Bytes.new(data))
        request.finish(stream, len(data), MIME.get(os.path.splitext(name)[1], "application/octet-stream"))

    # -- placement -----------------------------------------------------------------------------------------------------
    def logical_width(self):
        """The desktop's width in logical pixels, and the scale of the main monitor, from Mutter; X may be using physical ones
        (fractional scaling)."""
        try:
            bus = Gio.bus_get_sync(Gio.BusType.SESSION)
            state = bus.call_sync("org.gnome.Mutter.DisplayConfig", "/org/gnome/Mutter/DisplayConfig",
                                  "org.gnome.Mutter.DisplayConfig", "GetCurrentState", None, None,
                                  Gio.DBusCallFlags.NONE, 500, None).unpack()
            sizes = {}
            for spec, modes, _props in state[1]:
                current = next((m for m in modes if m[6].get("is-current")), None)
                if current:
                    sizes[spec[0]] = (current[1], current[2])
            right, main = 0, 1.0
            for x, _y, scale, transform, primary, monitors, _props in state[2]:
                width, height = sizes[monitors[0][0]]
                right = max(right, x + round((height if transform % 2 else width) / scale))
                main = scale if primary else main
            return right, main
        except (GLib.Error, KeyError, IndexError):
            return 0, 1.0

    def work_area(self):
        """The primary monitor's work area and the first row below the top bar, in X pixels."""
        display = Gdk.Screen.get_default().get_display()
        monitor = display.get_primary_monitor() or display.get_monitor(0)
        area = monitor.get_workarea()
        return area, max(area.y, monitor.get_geometry().y + int(32 * self.scale))  # XWayland may not report the top bar

    def place(self, update=False):
        screen = Gdk.Screen.get_default()
        width, height = screen.get_width(), screen.get_height()
        logical, monitor_scale = self.logical_width()
        self.scale = width / logical if logical and abs(width / logical - 1) > 0.02 else 1.0
        # How many of X's pixels one of the pages' takes, and how many of those GNOME then makes one of the screen's of.
        self.density = self.panel_window.get_scale_factor() * self.scale
        self.grain = max(1.0, self.density / monitor_scale)
        self.desktop = (round(width / self.scale), round(height / self.scale))
        # One pixel short of the screen: a window exactly monitor sized makes Mutter treat it as fullscreen and
        # hide the top bar.
        self.overlay_window.move(0, 0)
        self.overlay_window.resize(width, height - 1)
        self.overlay_window.set_size_request(width, height - 1)
        area, top = self.work_area()
        w, h = int(PANEL_W * self.scale), min(int((CLONE_H if self.tall else PANEL_H) * self.scale), area.y + area.height - top)
        self.panel_window.set_size_request(w, h)
        self.panel_window.resize(w, h)
        x = {"left": area.x, "center": area.x + (area.width - w) // 2, "right": area.x + area.width - w}[self.prefs["h"]]
        y = top if self.prefs["v"] == "top" else area.y + area.height - h
        self.panel_window.move(x, y)
        if update:
            for page in self.pages.values():
                page.view.set_zoom_level(self.scale)
                page.post([self.measures()])
            if self.answer_place:  # its page won't ask again: in desktop coordinates it has not moved
                self.answer_at = None
                self.place_answer(self.answer_place)
            # The bead's rectangles are the same in the page's own pixels, so it won't report them again.
            GLib.timeout_add(120, self.settled)
        elif self.scale != 1.0:
            GLib.idle_add(lambda: [p.view.set_zoom_level(self.scale) for p in self.pages.values()] and False)

    def measures(self):
        return {"t": "host", "screen": self.desktop, "density": self.density, "grain": self.grain,
                "pointer": self.settings.get_int("cursor-size") if self.settings else 24}

    def place_answer(self, at):
        """Where the answer stands, with some room around it, in desktop coordinates."""
        self.answer_place = at
        x, y, w, h = (round(float(v) * self.scale) for v in at)
        w, h = max(1, min(w, 10000)), max(1, min(h, 10000))
        window, old = self.answer_window, self.answer_at
        self.answer_at = (x, y, w, h)
        if not old or old[2:] != (w, h):
            window.set_size_request(w, h)
            window.resize(w, h)
        if not old or old[:2] != (x, y):
            window.move(x, y)
        self.cut_answer()

    def cut_answer(self):
        """Nothing model-made may show where the bead and the text field are, not even through the glass."""
        if not self.answer_at:
            return
        x, y, w, h = self.answer_at
        holes = [tuple(round(v * self.scale) for v in hole) for hole in self.holes]
        holes = [r for r in holes if r[0] < x + w and x < r[0] + r[2] and r[1] < y + h and y < r[1] + r[3]]
        if holes == self.answer_holes and not holes:
            return
        self.answer_holes, region = holes, None
        if holes:
            region = cairo.Region(cairo.RectangleInt(0, 0, w, h))
            for hole in holes:
                region.subtract(cairo.Region(rounded(hole[0] - x, hole[1] - y, hole[2], hole[3])))
        self.answer_window.get_window().shape_combine_region(region, 0, 0)

    def show_sprite(self, page, message):
        name = message["name"]
        if name not in SPRITES.get(page.name, ()):
            raise ValueError(f"{page.name} may not show {name}")
        sprite = self.sprites[name]
        if "px" not in message:
            sprite.hide()
            return
        width, height, pixels = int(message["w"]), int(message["h"]), base64.b64decode(message["px"])
        if not (0 < width <= 512 and 0 < height <= 512 and len(pixels) == width * height * 4):
            raise ValueError(f"{name}: {len(pixels)} bytes for {width}x{height}")
        x, y = float(message["x"]) * self.scale, float(message["y"]) * self.scale
        if page.name == "panel":
            _, left, top = page.window.get_window().get_origin()
            x, y = x + left, y + top
        sprite.show(round(x), round(y), width, height, pixels)

    def keep_clear(self):
        """The overlay must neither paint nor take clicks over the bead and the text field."""
        panel, overlay = self.pages["panel"], self.pages["overlay"]
        panel.set_shape(self.panel_rects, self.scale)
        _, x, y = panel.window.get_window().get_origin()
        _, ox, oy = overlay.window.get_window().get_origin()
        self.holes = [[r[0] + (x - ox) / self.scale, r[1] + (y - oy) / self.scale, r[2], r[3]] for r in self.panel_rects]
        overlay.set_shape(overlay.rects, self.scale, self.holes)
        self.cut_answer()
        holes = [[round(v) for v in hole] for hole in self.holes]
        overlay.post([{"t": "host", "keepout": holes, "avoid": holes[0] if holes else [0, 0, 0, 0]}])
        if self.panel_rects:
            bead = self.panel_rects[0]
            self.pages["answer"].post([{"t": "host", "bead": [round(x / self.scale + bead[0]), round(y / self.scale + bead[1]), bead[2], bead[3]]}])

    def settled(self):
        """The panel window has moved: refresh what depends on where it is."""
        self.keep_clear()
        self.report_bounds()
        return False

    def report_bounds(self):
        # So the core can refuse to click inside our own windows.
        controls = []
        for page in (p for p in self.pages.values() if p.controls):
            _, x, y = page.window.get_window().get_origin()
            controls += [{**c, "id": f"{page.name}:{c['id']}", "rect": [round(x / self.scale + c["rect"][0]), round(y / self.scale + c["rect"][1]), round(c["rect"][2]), round(c["rect"][3])]} for c in page.controls]
        self.core and self.core.send({"t": "ui_bounds", "rects": self.desktop_rects(), "bead": self.desktop_rects("panel"), "controls": controls})

    # -- dragging and theme --------------------------------------------------------------------------------------------
    def drag(self, message):
        window = self.panel_window
        phase = message.get("phase")
        if phase == "start":
            self.grab = (float(message["x"]) * self.scale, float(message["y"]) * self.scale)
        elif self.grab:
            _, x, y = Gdk.Screen.get_default().get_display().get_default_seat().get_pointer().get_position()
            window.move(round(x - self.grab[0]), round(y - self.grab[1]))
            if phase == "end":
                self.grab = None
                self.snap()

    def snap(self):
        """Where the bead was let go decides its place: top or bottom half; left, middle or right third."""
        if not self.panel_rects:
            return
        _, x, y = self.panel_window.get_window().get_origin()
        bead = self.panel_rects[0]
        cx, cy = x + (bead[0] + bead[2] / 2) * self.scale, y + (bead[1] + bead[3] / 2) * self.scale
        area, _top = self.work_area()
        across = (cx - area.x) / area.width
        self.move("top" if cy < area.y + area.height / 2 else "bottom",
                  "left" if across < 1 / 3 else "right" if across > 2 / 3 else "center")

    def move(self, v, h):
        self.prefs["v"], self.prefs["h"] = v, h
        save_prefs(self.prefs)
        # The page lays itself out for the new place (fading in) before the window jumps there.
        self.pages["panel"].post([{"t": "host", "anchor": {"v": self.prefs["v"], "h": self.prefs["h"], "settle": True}}])
        GLib.timeout_add(30, lambda: self.place() or False)
        GLib.timeout_add(120, self.settled)

    def follow_theme(self):
        """WebKitGTK doesn't follow GNOME's dark preference by itself, so the pages are told."""
        schema = Gio.SettingsSchemaSource.get_default().lookup("org.gnome.desktop.interface", True)
        if not (schema and schema.has_key("color-scheme")):
            return
        self.settings = Gio.Settings.new("org.gnome.desktop.interface")

        def changed(*_):
            self.dark = self.settings.get_string("color-scheme") == "prefer-dark"
            for page in self.pages.values():
                page.post([{"t": "host", "dark": self.dark}])

        self.settings.connect("changed::color-scheme", changed)
        self.settings.connect("changed::cursor-size", lambda *_: [page.post([self.measures()]) for page in self.pages.values()])
        changed()

    def let_through(self, ms):
        """The agent is about to click something that lies under one of our windows."""
        if self.passing:
            GLib.source_remove(self.passing)
        for page in self.pages.values():
            page.window.input_shape_combine_region(nowhere())

        def back():
            self.passing = 0
            for page in self.pages.values():
                page.window.input_shape_combine_region(page.region)
            return False
        self.passing = GLib.timeout_add(max(50, min(int(ms), 2000)), back)

    def desktop_rects(self, *only):
        rects = []
        for page in (p for p in self.pages.values() if not only or p.name in only):
            _, x, y = page.window.get_window().get_origin()
            rects += [[round(x / self.scale + r[0]), round(y / self.scale + r[1]), r[2], r[3]] for r in page.rects]
        return rects

    # -- core and pages ------------------------------------------------------------------------------------------------
    def from_core(self, messages):
        batches = {name: [] for name in self.pages}
        for message in messages:
            kind = message["t"]
            try:
                if kind == "state":
                    self.mode = message.get("mode", "idle")
                elif kind == "pass":
                    self.let_through(message.get("ms", 300))
                elif kind == "dock" and message.get("v") in ("top", "bottom") and message.get("h") in ("left", "center", "right"):
                    self.move(message["v"], message["h"])
                elif kind == "sounds":
                    self.prefs["hello"] = bool(message.get("on"))
                    save_prefs(self.prefs)
                elif kind == "colors":  # a part that isn't named stays as it is; an empty one goes back to its own colour
                    self.prefs["colors"] = colours({**self.prefs["colors"], **message})
                    save_prefs(self.prefs)
                    for name in ("panel", "answer"):
                        self.pages[name].post([{"t": "host", "colors": self.prefs["colors"]}])
            except (TypeError, ValueError, OverflowError) as error:  # raised from here, it would end the watch on the core's socket
                log("bad", kind, "message from the core:", error)
                continue
            for name in ROUTES.get(kind, ()):
                batches[name].append(message)
        for name, batch in batches.items():
            if batch:
                self.pages[name].post(batch)

    def hello(self):
        """The one sound there is, as the bead drops in at the start."""
        path = os.path.join(SOUNDS, "open.wav")
        if self.greeted or not self.prefs["hello"] or not os.path.exists(path):
            return
        self.greeted = True
        try:
            # The core knows this name, so our own sounds don't count as something playing on the computer.
            subprocess.Popen(["paplay", "--client-name=computer-dive", "--property=media.role=event", path],
                             stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        except OSError as error:
            log("no sound:", error)

    def core_state(self, connected):
        was, self.connected = self.connected, connected
        if connected:
            log("connected to core")
            if not was:
                self.hello()
        elif was:
            log("core connection closed")
            if self.exit_with_core:
                Gtk.main_quit()
                return
            self.mode = "idle"
        if not hasattr(self, "pages"):
            return
        self.pages["panel"].post([{"t": "host", "connected": connected}])
        if not connected:
            self.pages["overlay"].post([{"t": "erase"}, {"t": "predict", "box": None}, {"t": "state", "mode": "idle"}])
            self.pages["answer"].post([{"t": "erase"}, {"t": "state", "mode": "idle"}])

    def from_page(self, page, message):
        kind = message.get("t")
        if kind == "ready":
            page.ready = True
            _, x, y = page.window.get_window().get_origin()
            greeting = [{"t": "host", "origin": [round(x / self.scale), round(y / self.scale)], "measure": self.measure,
                         "connected": self.connected, "dark": self.dark, "colors": self.prefs["colors"],
                         "anchor": {"v": self.prefs["v"], "h": self.prefs["h"]}}, self.measures()]
            queued, page.queue = page.queue, []
            page.post(greeting + queued)
            if all(p.ready for p in self.pages.values()):
                print(f"ready {(time.monotonic() - STARTED) * 1000:.0f} ms", flush=True)
        elif kind == "sprite":
            self.show_sprite(page, message)
        elif kind == "streak" and page.name == "answer":
            streak, way = self.sprites["streak"], [[float(v) for v in point] for point in message.get("way", [])[:200]]
            if way:
                streak.follow([float(v) for v in message["at"]], [float(v) / 255 for v in message["color"]], way, self.scale)
            else:
                streak.hide()
        elif kind == "place" and page.name == "answer":
            self.place_answer(message["at"])
        elif kind == "glass":
            lenses = [[str(row[0])[:40], *(round(float(v), 1) for v in row[1:6]), row[6]] for row in message["lenses"][:24] if len(row) == 7 and row[6] in TONES]
            self.glass[page.name] = (float(message["width"]), lenses)
            self.lay_glass(page.name)
        elif kind == "pose" and page.name == "panel" and self.shell and message.get("pose") in ("rest", "hover", "press", "drag", "arrive", "leave"):
            self.shell.ask("GlassPose", GLib.Variant("(sd)", (message["pose"], 34.0 if self.prefs["v"] == "bottom" else -34.0)), reply="()")
        elif kind == "pen" and page.name == "overlay":
            self.pages["answer"].post([{"t": "pen", **{k: float(message[k]) for k in ("x", "y") if k in message}}])
        elif kind == "bounds":
            rects = [r for r in message.get("rects", []) if len(r) == 4][:32]
            page.controls = [c for c in message.get("controls", []) if len(c.get("rect", [])) == 4][:80]
            if page.name == "panel":
                self.panel_rects = rects
                self.keep_clear()
            else:
                page.set_shape(rects, self.scale, self.holes if page.name == "overlay" else ())
            self.report_bounds()
        elif kind == "core":
            inner = message.get("msg") or {}
            if inner.get("t") in MAY_SEND[page.name]:
                self.core.send(inner)
        elif kind == "drag" and page.name == "panel":
            self.drag(message)
        elif kind == "focus" and page.name == "panel":
            self.keyboard(bool(message.get("on")))
        elif kind == "tall" and page.name == "panel":
            self.tall = bool(message.get("on"))
            self.place(update=True)
        elif kind == "layout" and self.measure:
            _, x, y = page.window.get_window().get_origin()
            print("layout", json.dumps({k: [x + v[0] * self.scale, y + v[1] * self.scale] for k, v in message["at"].items()}), flush=True)
        elif kind == "stats":
            print("stats", json.dumps({"page": page.name, "frames": message.get("frames", [])[:600]}), flush=True)

    def keyboard(self, on):
        """The panel takes the keyboard only while the user types in it, then gives it back."""
        window = self.panel_window
        # Remapping the window can report a blur of its own right after typing starts.
        if on == self.typing or (not on and time.monotonic() - self.typing_since < 0.3):
            return
        self.typing = on
        if on:
            self.typing_since = time.monotonic()
            self.previous_focus = self.shell.focused_window() if self.shell else None
            self.remap(managed=True)
            gdk = window.get_window()
            gdk.focus(GdkX11.x11_get_server_time(gdk))
            self.pages["panel"].view.grab_focus()
        else:
            # Only give focus back if the user hasn't already moved on. Unmapping does it too, without the extension.
            if window.is_active() and self.shell and self.shell.present and self.previous_focus is not None:
                self.shell.focus_window(self.previous_focus)
            self.remap(managed=False)
        self.pages["panel"].post([{"t": "host", "typing": on}])

    def remap(self, managed):
        window = self.panel_window
        window.hide()
        window.get_window().set_override_redirect(not managed)
        window.set_accept_focus(managed)
        window.set_keep_above(True)
        window.show()
        self.place()

    # -- extension -----------------------------------------------------------------------------------------------------
    def shell_state(self, present):
        log("shell extension", "present" if present else "absent")
        if not present:
            for page in self.pages.values():
                page.post([{"t": "host", "glass": False}])
        for name in list(self.glass):
            self.lay_glass(name)
        if present:
            # Words and cards go on glass from the first one on, so their pages hear beforehand that there is such a thing.
            self.shell.ask("Glass", GLib.Variant("(sds)", ("answer", 1.0, "[]")),
                           lambda there: there and [self.pages[n].post([{"t": "host", "glass": True}]) for n in ("answer", "overlay")])

    def lay_glass(self, name, tries=10):
        """Has the compositor put glass under a page's window, and tells the page whether it did."""
        if not (self.shell and self.shell.present) or name not in self.glass:
            return False
        asked = self.glass[name]

        def done(there):
            if asked is not self.glass.get(name):
                return  # it has asked for something else since
            if there:
                self.pages[name].post([{"t": "host", "glass": True}])
            elif tries:  # its window may not have reached the compositor yet
                GLib.timeout_add(150, self.lay_glass, name, tries - 1)

        width, lenses = asked
        self.shell.ask("Glass", GLib.Variant("(sds)", (PANES[name], width, json.dumps(lenses))), done)
        return False

    def user_input(self, kind):
        # The core knows whether it holds the pointer, so it hears of every hand on the mouse; Esc only counts while it works.
        if kind == "mouse" or self.mode in ("acting", "thinking"):
            self.core.send({"t": "takeover", "by": kind})


def main():
    if not Gdk.Display.get_default():
        sys.exit("dive-ui: no X display (XWayland is required)")
    app = App("--exit-with-core" in sys.argv, "--measure" in sys.argv)
    for name in (signal.SIGINT, signal.SIGTERM):
        GLib.unix_signal_add(GLib.PRIORITY_HIGH, name, lambda: Gtk.main_quit() or False)
    Gtk.main()
    del app


if __name__ == "__main__":
    main()
