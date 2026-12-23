"""A player as the desktop knows them (MPRIS), which says when its volume is set and, as real ones, not when its position moves.
   player.py NAME"""
import sys
import gi
from gi.repository import Gio, GLib

name = f"org.mpris.MediaPlayer2.{sys.argv[1]}"
bus = Gio.bus_get_sync(Gio.BusType.SESSION)
XML = """<node><interface name="org.mpris.MediaPlayer2.Player">
<method name="Play"/><method name="Pause"/><method name="PlayPause"/><method name="Seek"><arg type="x" direction="in"/></method>
<property name="PlaybackStatus" type="s" access="read"/><property name="Metadata" type="a{sv}" access="read"/>
<property name="Position" type="x" access="read"/><property name="Volume" type="d" access="readwrite"/>
</interface></node>"""
now = {"status": "Playing", "at": 10_000_000, "volume": 0.8}
def changed(prop, v):
    bus.emit_signal(None, "/org/mpris/MediaPlayer2", "org.freedesktop.DBus.Properties", "PropertiesChanged", GLib.Variant("(sa{sv}as)", ("org.mpris.MediaPlayer2.Player", {prop: v}, [])))
def call(_b, _s, _p, _i, method, args, inv):
    if method == "Seek": now["at"] = max(0, now["at"] + args[0])
    else:
        now["status"] = {"Play": "Playing", "Pause": "Paused"}.get(method, "Paused" if now["status"] == "Playing" else "Playing")
        changed("PlaybackStatus", GLib.Variant("s", now["status"]))
    inv.return_value(None)
def get(_b, _s, _p, _i, prop):
    if prop == "PlaybackStatus": return GLib.Variant("s", now["status"])
    if prop == "Position": return GLib.Variant("x", now["at"])
    if prop == "Volume": return GLib.Variant("d", now["volume"])
    return GLib.Variant("a{sv}", {"xesam:title": GLib.Variant("s", "A song"), "mpris:length": GLib.Variant("x", 200_000_000)})
def put(_b, _s, _p, _i, prop, v):
    now["volume"] = v.get_double(); print("volume", round(now["volume"], 2), flush=True)
    changed("Volume", v); return True
bus.register_object("/org/mpris/MediaPlayer2", Gio.DBusNodeInfo.new_for_xml(XML).interfaces[0], call, get, put)
bus.call_sync("org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "RequestName", GLib.Variant("(su)", (name, 0)), None, 0, -1, None)
print("ready", flush=True); GLib.MainLoop().run()
