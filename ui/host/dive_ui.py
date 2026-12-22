#!/usr/bin/python3
"""Computer Dive's Linux window host: shows ui/web/overlay.html and panel.html and bridges them to the core.

Both windows are XWayland windows on purpose. GNOME Wayland gives a native window no way to stay on top or to choose its
position, while an override-redirect X window does both, above fullscreen apps too, without any extension, and can never
take focus. Such a window can't be typed in either, so the panel turns into an ordinary window while the user types.
With the Computer Dive Shell extension loaded, taking over with mouse or Esc works.

The bead can be dragged to the top or bottom of the screen, left, centre or right; that and whether it makes sounds are
kept in $XDG_CONFIG_HOME/computer-dive/ui.json.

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

import json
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
PREFS = os.path.join(os.environ.get("XDG_CONFIG_HOME") or os.path.expanduser("~/.config"), "computer-dive", "ui.json")
MIME = {".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".svg": "image/svg+xml"}
ROUTES = {"cursor": ("overlay",), "predict": ("overlay",), "draw": ("overlay",), "erase": ("overlay",),
          "widget": ("overlay",), "widget_close": ("overlay",), "state": ("overlay", "panel"), "say": ("overlay",),
          "say_delta": ("overlay",), "level": ("panel",), "vad": ("panel",)}
# What each page is allowed to say to the core. The overlay hosts model-made widgets, so it may only report their events.
MAY_SEND = {"panel": {"text", "stop", "mic", "quit"}, "overlay": {"widget_event"}}
# Runs in its own script world, top frame only: widget frames can't reach the native message handler.
RELAY = "document.addEventListener('dive-out', (e) => window.webkit.messageHandlers.dive.postMessage(String(e.detail)));"
# Tells bridge.js to speak through that relay.
BRIDGE = ("window.__DIVE_HOST__ = (text) => document.dispatchEvent(new CustomEvent('dive-out', { detail: text }));")


def nowhere():
    """The input region of a window that takes no clicks: one pixel on its left edge. After an entirely empty region
    GNOME can miss the next one, and from then on clicks fall through whatever we show."""
    return cairo.Region(cairo.RectangleInt(0, 211, 1, 1))


class Page:
    def __init__(self, app, name, window, related=None):
        self.app, self.name, self.window, self.ready, self.queue, self.rects = app, name, window, False, [], []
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
        if not self.app.passing:
            self.window.input_shape_combine_region(self.region)


def load_prefs():
    prefs = {"v": "top", "h": "center", "sounds": True}
    try:
        with open(PREFS) as file:
            saved = json.load(file)
        # Before the bead there was a pill in the right corner, remembered along with "minimised"; the bead starts afresh.
        if "minimised" not in saved:
            prefs.update({k: saved[k] for k, ok in (("v", ("top", "bottom")), ("h", ("left", "center", "right")),
                                                    ("sounds", (True, False))) if saved.get(k) in ok})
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
        self.holes, self.panel_rects = [], []
        self.prefs, self.grab, self.dark = load_prefs(), None, False
        self.typing, self.typing_since = False, 0.0
        self.connected, self.passing = False, 0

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

        self.overlay_window = self.window(Gtk.WindowType.POPUP)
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
        self.pages = {"overlay": overlay, "panel": Page(self, "panel", self.panel_window, related=overlay.view)}
        for page in self.pages.values():
            page.set_shape([], 1)
            page.window.show_all()

        self.follow_theme()
        screen = Gdk.Screen.get_default()
        screen.connect("size-changed", lambda *_: self.place(update=True))
        screen.connect("monitors-changed", lambda *_: self.place(update=True))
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
        """The desktop's width in logical pixels, from Mutter; X may be using physical ones (fractional scaling)."""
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
            right = 0
            for x, _y, scale, transform, _primary, monitors, _props in state[2]:
                width, height = sizes[monitors[0][0]]
                right = max(right, x + round((height if transform % 2 else width) / scale))
            return right
        except (GLib.Error, KeyError, IndexError):
            return 0

    def work_area(self):
        """The primary monitor's work area and the first row below the top bar, in X pixels."""
        display = Gdk.Screen.get_default().get_display()
        monitor = display.get_primary_monitor() or display.get_monitor(0)
        area = monitor.get_workarea()
        return area, max(area.y, monitor.get_geometry().y + int(32 * self.scale))  # XWayland may not report the top bar

    def place(self, update=False):
        screen = Gdk.Screen.get_default()
        width, height = screen.get_width(), screen.get_height()
        logical = self.logical_width()
        self.scale = width / logical if logical and abs(width / logical - 1) > 0.02 else 1.0
        # One pixel short of the screen: a window exactly monitor sized makes Mutter treat it as fullscreen and
        # hide the top bar.
        self.overlay_window.move(0, 0)
        self.overlay_window.resize(width, height - 1)
        self.overlay_window.set_size_request(width, height - 1)
        area, top = self.work_area()
        w, h = int(PANEL_W * self.scale), min(int(PANEL_H * self.scale), area.y + area.height - top)
        self.panel_window.set_size_request(w, h)
        self.panel_window.resize(w, h)
        x = {"left": area.x, "center": area.x + (area.width - w) // 2, "right": area.x + area.width - w}[self.prefs["h"]]
        y = top if self.prefs["v"] == "top" else area.y + area.height - h
        self.panel_window.move(x, y)
        if update:
            for page in self.pages.values():
                page.view.set_zoom_level(self.scale)
        elif self.scale != 1.0:
            GLib.idle_add(lambda: [p.view.set_zoom_level(self.scale) for p in self.pages.values()] and False)

    def keep_clear(self):
        """The overlay must neither paint nor take clicks over the bead and the text field."""
        panel, overlay = self.pages["panel"], self.pages["overlay"]
        panel.set_shape(self.panel_rects, self.scale)
        _, x, y = panel.window.get_window().get_origin()
        _, ox, oy = overlay.window.get_window().get_origin()
        self.holes = [[r[0] + (x - ox) / self.scale, r[1] + (y - oy) / self.scale, r[2], r[3]] for r in self.panel_rects]
        overlay.set_shape(overlay.rects, self.scale, self.holes)
        holes = [[round(v) for v in hole] for hole in self.holes]
        overlay.post([{"t": "host", "keepout": holes, "avoid": holes[0] if holes else [0, 0, 0, 0]}])

    def settled(self):
        """The panel window has moved: refresh what depends on where it is."""
        self.keep_clear()
        self.report_bounds()
        return False

    def report_bounds(self):
        # So the core can refuse to click inside our own windows.
        self.core and self.core.send({"t": "ui_bounds", "rects": self.desktop_rects()})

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

    def desktop_rects(self):
        rects = []
        for page in self.pages.values():
            _, x, y = page.window.get_window().get_origin()
            rects += [[round(x / self.scale + r[0]), round(y / self.scale + r[1]), r[2], r[3]] for r in page.rects]
        return rects

    # -- core and pages ------------------------------------------------------------------------------------------------
    def from_core(self, messages):
        batches = {name: [] for name in self.pages}
        for message in messages:
            kind = message["t"]
            if kind == "state":
                was, self.mode = self.mode, message.get("mode", "idle")
                if self.mode in ("thinking", "acting") and was not in ("thinking", "acting"):
                    self.play("take")
            elif kind == "say":
                self.play({"ask": "ask", "warn": "ask"}.get(message.get("tone"), "done"))
            elif kind == "pass":
                self.let_through(message.get("ms", 300))
            elif kind == "dock" and message.get("v") in ("top", "bottom") and message.get("h") in ("left", "center", "right"):
                self.move(message["v"], message["h"])
            elif kind == "sounds":
                self.prefs["sounds"] = bool(message.get("on"))
                save_prefs(self.prefs)
            for name in ROUTES.get(kind, ()):
                batches[name].append(message)
        for name, batch in batches.items():
            if batch:
                self.pages[name].post(batch)

    def play(self, name):
        path = os.path.join(SOUNDS, name + ".wav")
        if not self.prefs["sounds"] or not os.path.exists(path):
            return
        try:
            # The core knows this name, so our own sounds don't count as something playing on the computer.
            subprocess.Popen(["paplay", "--client-name=computer-dive", "--property=media.role=event", path],
                             stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        except OSError as error:
            log("no sounds:", error)
            self.prefs["sounds"] = False

    def core_state(self, connected):
        was, self.connected = self.connected, connected
        if connected:
            log("connected to core")
            if not was:
                self.play("open")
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
            overlay = self.pages["overlay"]
            overlay.post([{"t": "erase"}, {"t": "predict", "box": None}, {"t": "state", "mode": "idle"}])

    def from_page(self, page, message):
        kind = message.get("t")
        if kind == "ready":
            page.ready = True
            _, x, y = page.window.get_window().get_origin()
            greeting = [{"t": "host", "origin": [round(x / self.scale), round(y / self.scale)], "measure": self.measure,
                         "connected": self.connected, "dark": self.dark,
                         "anchor": {"v": self.prefs["v"], "h": self.prefs["h"]}}]
            queued, page.queue = page.queue, []
            page.post(greeting + queued)
            if all(p.ready for p in self.pages.values()):
                print(f"ready {(time.monotonic() - STARTED) * 1000:.0f} ms", flush=True)
        elif kind == "bounds":
            rects = [r for r in message.get("rects", []) if len(r) == 4][:32]
            if page.name == "panel":
                self.panel_rects = rects
                self.keep_clear()
            else:
                page.set_shape(rects, self.scale, self.holes)
            self.report_bounds()
        elif kind == "core":
            inner = message.get("msg") or {}
            if inner.get("t") in MAY_SEND[page.name]:
                self.core.send(inner)
        elif kind == "drag" and page.name == "panel":
            self.drag(message)
        elif kind == "sound" and page.name == "panel":
            self.play(os.path.basename(str(message.get("name"))))
        elif kind == "focus" and page.name == "panel":
            self.keyboard(bool(message.get("on")))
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
