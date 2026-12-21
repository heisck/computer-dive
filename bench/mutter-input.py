"""Checks whether GNOME's Mutter RemoteDesktop D-Bus API can inject input with no permission dialog, and times it.
Moves the pointer 1 px right and back, so the desktop ends where it started."""
import time
from gi.repository import Gio, GLib
bus = Gio.bus_get_sync(Gio.BusType.SESSION)
def call(path, iface, method, args=None, sig=None):
    return bus.call_sync("org.gnome.Mutter.RemoteDesktop", path, iface, method, args, GLib.VariantType(sig) if sig else None, Gio.DBusCallFlags.NONE, 5000, None)
t = time.perf_counter()
session = call("/org/gnome/Mutter/RemoteDesktop", "org.gnome.Mutter.RemoteDesktop", "CreateSession", None, "(o)").unpack()[0]
call(session, "org.gnome.Mutter.RemoteDesktop.Session", "Start")
print(f"session {session} started in {(time.perf_counter()-t)*1000:.0f} ms")
lat = []
for dx in (1, -1) * 50:
    a = time.perf_counter()
    call(session, "org.gnome.Mutter.RemoteDesktop.Session", "NotifyPointerMotionRelative", GLib.Variant("(dd)", (float(dx), 0.0)))
    lat.append((time.perf_counter() - a) * 1000)
lat.sort()
print(f"100 relative pointer moves: median {lat[50]:.2f} ms, p95 {lat[95]:.2f} ms")
call(session, "org.gnome.Mutter.RemoteDesktop.Session", "Stop")
