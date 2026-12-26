"""Eyes and hands inside the private desktop (scripts/headless.sh): Mutter RemoteDesktop + ScreenCast over D-Bus.
Never anywhere else: it moves the pointer, types, and its tests switch GNOME's extensions off."""
import os
import sys
import time

if not os.environ.get("DIVE_HEADLESS"):
    sys.exit("run this through scripts/headless.sh: outside it would take over your real desktop")

import cairo
import gi

gi.require_version("Gst", "1.0")
from gi.repository import Gio, GLib, Gst  # noqa: E402

Gst.init(None)


class Desktop:
    def __init__(self):
        self.bus = Gio.bus_get_sync(Gio.BusType.SESSION)
        self.frame, self.frames, self.node = None, [], None
        rd = "org.gnome.Mutter.RemoteDesktop"
        sc = "org.gnome.Mutter.ScreenCast"
        self.session = self._call(rd, "/org/gnome/Mutter/RemoteDesktop", rd, "CreateSession")[0]
        session_id = self._call(rd, self.session, "org.freedesktop.DBus.Properties", "Get",
                                GLib.Variant("(ss)", (rd + ".Session", "SessionId")))[0]
        cast = self._call(sc, "/org/gnome/Mutter/ScreenCast", sc, "CreateSession",
                          GLib.Variant("(a{sv})", ({"remote-desktop-session-id": GLib.Variant("s", session_id)},)))[0]
        state = self._call("org.gnome.Mutter.DisplayConfig", "/org/gnome/Mutter/DisplayConfig",
                           "org.gnome.Mutter.DisplayConfig", "GetCurrentState")
        connector = state[1][0][0][0]
        self.stream = self._call(sc, cast, sc + ".Session", "RecordMonitor",
                                 GLib.Variant("(sa{sv})", (connector, {"cursor-mode": GLib.Variant("u", 0)})))[0]
        self.bus.signal_subscribe(sc, sc + ".Stream", "PipeWireStreamAdded", self.stream, None, 0,
                                  lambda *a: setattr(self, "node", a[5].unpack()[0]))
        self._call(rd, self.session, rd + ".Session", "Start")
        self.wait(lambda: self.node is not None, 5, "no PipeWire stream")
        self.pipeline = Gst.parse_launch(
            f"pipewiresrc path={self.node} always-copy=true ! videoconvert ! video/x-raw,format=BGRx ! "
            "appsink name=sink emit-signals=true max-buffers=4 sync=false")
        self.pipeline.get_by_name("sink").connect("new-sample", self._sample)
        self.pipeline.set_state(Gst.State.PLAYING)
        self.watchers = []
        # A virtual device's first event is lost while clients learn that it exists, so spend one on each.
        self.key(0xffe1)
        self.click(5, 700)
        # A picture only comes when something changes, and what changed before the stream was ready is not told of again.
        for i in range(10):
            if self.frame is None:
                self.move(6 + i, 700)
                self.pump(2 if i else 1)
        assert self.frame is not None, "no frame captured"

    def _call(self, name, path, iface, method, args=None):
        return self.bus.call_sync(name, path, iface, method, args, None, 0, 5000, None).unpack()

    def _input(self, method, signature, *values):
        self._call("org.gnome.Mutter.RemoteDesktop", self.session, "org.gnome.Mutter.RemoteDesktop.Session", method,
                   GLib.Variant(signature, values))

    def _sample(self, sink):
        at = time.monotonic()
        sample = sink.emit("pull-sample")
        caps = sample.get_caps().get_structure(0)
        width, height = caps.get_value("width"), caps.get_value("height")
        buffer = sample.get_buffer()
        ok, info = buffer.map(Gst.MapFlags.READ)
        data = bytes(info.data)
        buffer.unmap(info)
        self.frame = (at, width, height, data)
        for watch in list(self.watchers):
            watch(self.frame)
        return Gst.FlowReturn.OK

    def pump(self, seconds):
        end = time.monotonic() + seconds
        context = GLib.MainContext.default()
        while time.monotonic() < end:
            if not context.iteration(False):
                time.sleep(0.001)

    def wait(self, condition, timeout, message):
        end = time.monotonic() + max(timeout, 20)       # a busy computer takes longer; what never happens still fails
        while not condition():
            assert time.monotonic() < end, message
            self.pump(0.02)

    # -- input ----------------------------------------------------------------------------------------------------------
    def move(self, x, y):
        self._input("NotifyPointerMotionAbsolute", "(sdd)", self.stream, float(x), float(y))

    def click(self, x, y, button=0x110):
        self.move(x, y)
        self.pump(0.08)
        self._input("NotifyPointerButton", "(ib)", button, True)
        self.pump(0.03)
        self._input("NotifyPointerButton", "(ib)", button, False)
        self.pump(0.15)

    def key(self, keysym):
        self._input("NotifyKeyboardKeysym", "(ub)", keysym, True)
        self._input("NotifyKeyboardKeysym", "(ub)", keysym, False)
        self.pump(0.02)

    def type(self, text):
        for char in text:
            self.key(ord(char))

    # -- eyes -----------------------------------------------------------------------------------------------------------
    def pixel(self, x, y, frame=None):
        _, width, height, data = frame or self.frame
        offset = (int(y) * width + int(x)) * 4
        return data[offset + 2], data[offset + 1], data[offset]  # RGB

    def shot(self, path, crop=None):
        _, width, height, data = self.frame
        image = cairo.ImageSurface.create_for_data(bytearray(data), cairo.FORMAT_RGB24, width, height, width * 4)
        if crop:
            x, y, w, h = crop
            out = cairo.ImageSurface(cairo.FORMAT_RGB24, w, h)
            context = cairo.Context(out)
            context.set_source_surface(image, -x, -y)
            context.paint()
            image = out
        image.write_to_png(path)

    def hide_overview(self):
        self._call("org.gnome.Shell", "/org/gnome/Shell", "org.freedesktop.DBus.Properties", "Set",
                   GLib.Variant("(ssv)", ("org.gnome.Shell", "OverviewActive", GLib.Variant("b", False))))


class Logical(Desktop):
    """Places are those the windows and the protocol use; with SCALE the screen has more pixels than that."""
    k = float(os.environ.get("SCALE") or 1)

    def move(self, x, y):
        super().move(x * self.k, y * self.k)

    def pixel(self, x, y, frame=None):
        return super().pixel(x * self.k, y * self.k, frame)

    def shot(self, path, crop=None):
        super().shot(path, crop and tuple(int(v * self.k) for v in crop))
