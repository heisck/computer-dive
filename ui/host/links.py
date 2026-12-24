"""The host's two connections: the core's Unix socket (JSON lines) and the GNOME Shell extension's D-Bus service."""
import json
import os
import socket
import sys

from gi.repository import Gio, GLib

MAX_LINE = 4 * 1024 * 1024  # a widget's HTML is the largest thing the core sends


def log(*args):
    print("dive-ui:", *args, file=sys.stderr, flush=True)


class CoreLink:
    def __init__(self, on_messages, on_connected):
        runtime = os.environ.get("XDG_RUNTIME_DIR", f"/run/user/{os.getuid()}")
        self.path = os.environ.get("DIVE_SOCK") or os.path.join(runtime, "computer-dive", "core.sock")
        self.on_messages, self.on_connected = on_messages, on_connected
        self.sock, self.buffer, self.watch, self.delay = None, bytearray(), 0, 100
        self.connect()

    def connect(self):
        sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        try:
            sock.connect(self.path)
        except OSError:
            sock.close()
            self.delay = min(self.delay * 2, 2000)
            GLib.timeout_add(self.delay, self.connect)
            return False
        sock.settimeout(1.0)
        self.sock, self.delay = sock, 100
        self.buffer.clear()
        self.watch = GLib.io_add_watch(sock.fileno(), GLib.PRIORITY_HIGH, GLib.IOCondition.IN | GLib.IOCondition.HUP | GLib.IOCondition.ERR, self.read)
        self.send({"t": "hello", "role": "ui", "token": os.environ.get("DIVE_TOKEN", "")})
        self.on_connected(True)
        return False

    def read(self, _fd, _condition):
        try:
            data = self.sock.recv(1 << 16)
        except OSError:
            data = b""
        if not data:
            self.drop()
            return False
        self.buffer += data
        end = self.buffer.rfind(b"\n")
        if end < 0:
            if len(self.buffer) > MAX_LINE:
                log("line too long, reconnecting")
                self.drop()
                return False
            return True
        lines, self.buffer = bytes(self.buffer[:end]), self.buffer[end + 1:]
        messages = []
        for line in lines.split(b"\n"):
            try:
                message = json.loads(line)
            except ValueError:
                continue
            if isinstance(message, dict) and isinstance(message.get("t"), str):
                messages.append(message)
        if messages:
            self.on_messages(messages)
        return True

    def drop(self):
        if self.sock:
            self.sock.close()
            self.sock = None
            self.on_connected(False)
            GLib.timeout_add(self.delay, self.connect)

    def send(self, message):
        if not self.sock:
            return
        try:
            self.sock.sendall(json.dumps(message, separators=(",", ":")).encode() + b"\n")
        except OSError as error:
            log("send failed:", error)


class ShellLink:
    """org.computerdive.Shell, when the extension is installed; everything here is optional."""
    NAME = IFACE = "org.computerdive.Shell"
    PATH = "/org/computerdive/Shell"

    def __init__(self, on_present, on_user_input):
        self.present = False
        self.lacks = set()  # what a copy of the extension from before this host doesn't know
        try:
            self.bus = Gio.bus_get_sync(Gio.BusType.SESSION)
        except GLib.Error as error:
            log("no session bus:", error.message)
            self.bus = None
            return

        def appeared(*_):
            self.present = True
            self.lacks.clear()
            self.focused_window()  # any call registers us, which is what arms the Esc watch
            on_present(True)

        def vanished(*_):
            self.present = False
            on_present(False)

        Gio.bus_watch_name_on_connection(self.bus, self.NAME, Gio.BusNameWatcherFlags.NONE, appeared, vanished)
        self.bus.signal_subscribe(self.NAME, self.IFACE, "UserInput", self.PATH, None, Gio.DBusSignalFlags.NONE,
                                  lambda *args: on_user_input(args[5].unpack()[0]))

    def _call(self, method, args, reply=None):
        try:
            return self.bus.call_sync(self.NAME, self.PATH, self.IFACE, method, args, reply, Gio.DBusCallFlags.NO_AUTO_START, 300, None)
        except GLib.Error as error:
            log(method, "failed:", error.message)
            return None

    def ask(self, method, args, done=None, reply="(b)"):
        """Without waiting for the answer; `done` gets it, or False."""
        if not self.present or method in self.lacks:
            return

        def answered(bus, result):
            try:
                value = bus.call_finish(result).unpack()
            except GLib.Error as error:
                log(method, "failed:", error.message)
                if error.matches(Gio.dbus_error_quark(), Gio.DBusError.UNKNOWN_METHOD):
                    self.lacks.add(method)
                    return
                value = (False,)
            if done:
                done(value[0] if value else True)

        self.bus.call(self.NAME, self.PATH, self.IFACE, method, args, GLib.VariantType(reply), Gio.DBusCallFlags.NO_AUTO_START, 1000, None, answered)

    def focused_window(self):
        result = self._call("GetWindows", None, GLib.VariantType("(s)")) if self.present else None
        if result is None:
            return None
        return next((w["id"] for w in json.loads(result.unpack()[0]) if w.get("focused")), None)

    def focus_window(self, window_id):
        self._call("FocusWindow", GLib.Variant("(t)", (window_id,)), GLib.VariantType("(b)"))
