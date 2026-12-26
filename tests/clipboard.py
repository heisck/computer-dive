"""Pasting into an app that is slow to take it: the right text arrives, and what the user had copied is back afterwards, unless they copied something new meanwhile. No model: clipboard.py"""
from lib import *
rt = pathlib.Path(os.environ["XDG_RUNTIME_DIR"])
# An app that is busy for as long as `busy` says when the paste key reaches it, with its text in `got`.
APP = r'''
import os, pathlib, time, gi
gi.require_version("Gtk", "4.0"); from gi.repository import Gtk, Gdk, GLib
rt = pathlib.Path(os.environ["XDG_RUNTIME_DIR"])
def key(c, val, code, state):
    if val in (Gdk.KEY_v, Gdk.KEY_V) and state & Gdk.ModifierType.CONTROL_MASK: time.sleep(int((rt / "busy").read_text()) / 1000)
    return False
def activate(app):
    w = Gtk.ApplicationWindow(application=app, title="Slow paste"); w.set_default_size(600, 400); t = Gtk.TextView(); w.set_child(t); b = t.get_buffer()
    k = Gtk.EventControllerKey(); k.set_propagation_phase(Gtk.PropagationPhase.CAPTURE); k.connect("key-pressed", key); w.add_controller(k)
    b.connect("changed", lambda b: (rt / "got").write_text(b.get_text(*b.get_bounds(), False)))
    def poll():
        if (rt / "reset").exists(): b.set_text(""); (rt / "reset").unlink()
        return True
    GLib.timeout_add(10, poll); w.present(); t.grab_focus()
a = Gtk.Application(application_id="test.SlowPaste"); a.connect("activate", activate); a.run([])
'''
# A terminal, which says what is in it but takes text only by keys and the clipboard.
TERMINAL = r'''
import os, pathlib, time, gi
gi.require_version("Gtk", "4.0"); gi.require_version("Vte", "3.91"); from gi.repository import Gtk, Gdk, GLib, Vte
rt = pathlib.Path(os.environ["XDG_RUNTIME_DIR"])
def activate(app):
    w = Gtk.ApplicationWindow(application=app, title="Slow terminal"); w.set_default_size(900, 500); t = Vte.Terminal(); w.set_child(t)
    def key(c, val, code, state):
        if val not in (Gdk.KEY_v, Gdk.KEY_V) or not state & Gdk.ModifierType.CONTROL_MASK: return False
        time.sleep(int((rt / "busy").read_text()) / 1000); t.paste_clipboard(); return True
    k = Gtk.EventControllerKey(); k.set_propagation_phase(Gtk.PropagationPhase.CAPTURE); k.connect("key-pressed", key); w.add_controller(k)
    t.connect("contents-changed", lambda t: (rt / "got").write_text(t.get_text_format(Vte.Format.TEXT) or ""))
    t.spawn_async(Vte.PtyFlags.DEFAULT, None, ["/bin/sh", "-c", "stty -icanon; exec cat >/dev/null"], None, GLib.SpawnFlags.DEFAULT, None, None, -1, None, None, None)
    def poll():
        if (rt / "reset").exists(): t.reset(True, True); (rt / "reset").unlink()
        return True
    GLib.timeout_add(10, poll); w.present(); t.grab_focus()
a = Gtk.Application(application_id="test.SlowTerminal"); a.connect("activate", activate); a.run([])
'''
# The user's side of the clipboard, and with `watch` a history that reads whatever is copied as soon as it is.
USER = r'''
import os, sys, json, base64, time
from gi.repository import Gio, GLib
bus = Gio.bus_get_sync(Gio.BusType.SESSION); RD = "org.gnome.Mutter.RemoteDesktop"; S = RD + ".Session"; loop = GLib.MainLoop(); data = {}; kinds = []; ours = False; watch = False
def call(m, args=None, fds=False, path=None, iface=S):
    if fds: return bus.call_with_unix_fd_list_sync(RD, path or P, iface, m, args, None, 0, 3000, None, None)
    return bus.call_sync(RD, path or P, iface, m, args, None, 0, 3000, None)
P = call("CreateSession", path="/org/gnome/Mutter/RemoteDesktop", iface=RD).unpack()[0]
def take(kind, done):
    for n in range(100):
        try: r, fl = call("SelectionRead", GLib.Variant("(s)", (kind,)), True); break
        except GLib.Error as e:
            if "in parallel" not in str(e) or n == 99: raise
            time.sleep(.005)
    fd = fl.get(r.unpack()[0]); got = bytearray(); os.set_blocking(fd, False)
    def more(*_):
        try: b = os.read(fd, 65536)
        except BlockingIOError: return True
        if b: got.extend(b); return True
        os.close(fd); done(bytes(got)); return False
    GLib.io_add_watch(fd, GLib.IO_IN | GLib.IO_HUP, more)
def signal(c, sender, path, iface, name, p):
    global kinds, ours
    if name == "SelectionOwnerChanged":
        o = p.unpack()[0]
        if "mime-types" in o:
            kinds, ours = o["mime-types"][0], o.get("session-is-owner", False)
            # A history that is slow about it, as on a busy computer, after this many ms.
            if watch and not ours and kinds: k = kinds[0]; GLib.timeout_add(0 if watch is True else watch, lambda: take(k, lambda b: None))
    if name == "SelectionTransfer":
        kind, serial = p.unpack(); r, fl = call("SelectionWrite", GLib.Variant("(u)", (serial,)), True); fd = fl.get(r.unpack()[0]); os.write(fd, data.get(kind, b"")); os.close(fd)
        call("SelectionWriteDone", GLib.Variant("(ub)", (serial, True)))
bus.signal_subscribe(RD, S, None, P, None, 0, signal); call("Start"); call("EnableClipboard", GLib.Variant("(a{sv})", ({},)))
def say(x): print(json.dumps(x), flush=True)
def command(*_):
    global data, watch
    line = sys.stdin.readline()
    if not line: loop.quit(); return False
    c = json.loads(line)
    if c[0] == "watch": watch = c[1]; say(1)
    elif c[0] == "copy":
        data = {k: base64.b64decode(v) for k, v in c[1].items()}; call("SetSelection", GLib.Variant("(a{sv})", ({"mime-types": GLib.Variant("as", list(data))},))); say(1)
    elif ours: say({k: base64.b64encode(v).decode() for k, v in data.items()})
    else:
        got = {}; want = list(kinds)
        def one():
            if not want: say(got); return
            k = want.pop(0); take(k, lambda b: (got.__setitem__(k, base64.b64encode(b).decode()), one()))
        one()
    return True
GLib.io_add_watch(sys.stdin, GLib.IO_IN, command); loop.run()
'''
import base64
(rt / "busy").write_text("0"); (rt / "got").write_text("")
user = subprocess.Popen(["/usr/bin/python3", "-c", USER], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
def u(*c): user.stdin.write(json.dumps(c) + "\n"); user.stdin.flush(); return json.loads(user.stdout.readline())
def copy(**k): u("copy", {name.replace("_", "/"): base64.b64encode(v).decode() for name, v in k.items()})
TEXT, PNG = "text_plain;charset=utf-8", "image_png"
def on_it(): return {k: base64.b64decode(v) for k, v in u("read").items()}
def back(want, within=45):
    end = time.time() + within
    while time.time() < end:
        now = on_it()
        if all(now.get(k.replace("_", "/")) == v for k, v in want.items()): return True
        time.sleep(.2)
    return False
bad = 0
def check(name, ok, *more):
    global bad
    bad += not ok; print("ok  " if ok else "FAIL", name, *more, flush=True)
def got(): return (rt / "got").read_text()
# A terminal breaks lines where it likes.
def arrived_is(want, now): return "".join(now.split()) == "".join(want.split())
def reset():
    (rt / "reset").touch()
    while (rt / "reset").exists(): time.sleep(.01)
    (rt / "got").write_text("")
def wait_got(want, within=8):
    end = time.time() + within
    while time.time() < end and not arrived_is(want, got()): time.sleep(.05)
    return arrived_is(want, got())
NEW = "Néw text, long enough to go by the clipboard: " + "lorem ipsum dolor sit amet " * 8
# Where it can't be seen that a paste arrived the old content waits half a minute; here, five seconds.
c = Core("--no-model", "--no-ui", "--no-voice", env={"DIVE_PASTE_KEEP": "5"})
if os.environ.get("LATE_ONLY"): BUSIES, HISTORIES = (), ()
else: BUSIES, HISTORIES = (0, 50, 100, 300, 600, 1000, 2000), (False, True)
def start(app_is, env):
    app = subprocess.Popen(["/usr/bin/python3", "-c", app_is], env={**os.environ, **env})
    # In front before anything is pasted, which takes longer on a busy computer.
    end = time.time() + 30
    while time.time() < end:
        r = subprocess.run(["gdbus", "call", "--session", "--dest", "org.computerdive.Shell", "--object-path", "/org/computerdive/Shell", "--method", "org.computerdive.Shell.GetWindows"], capture_output=True, text=True).stdout
        if any(w["title"].startswith("Slow") and w.get("focused") for w in json.loads(r[r.index("["):r.rindex("]") + 1])): break
        time.sleep(.1)
    time.sleep(1); return app
for app_is, env, how in ((TERMINAL, {}, "a terminal, which can be read"), (APP, {"GTK_A11Y": "none"}, "an app that can't be read")):
    app = start(app_is, env)
    for watched in HISTORIES:
        u("watch", watched)
        for busy in BUSIES:
            reset(); (rt / "busy").write_text(str(busy)); copy(**{TEXT: b"OLD words", PNG: b"\x89PNG old picture"})
            t = time.time(); r = c.act({"do": "paste", "text": NEW})[0]; took = time.time() - t
            arrived = wait_got(NEW); old = back({TEXT: b"OLD words", PNG: b"\x89PNG old picture"})
            check(f"{how}, {busy} ms busy{', with a history' if watched else ''}: the text arrives and the old content is back", r["ok"] and arrived and old, f"| {took:.2f} s | {r['r'][:160]!r}" + ("" if arrived else f" | got {got()[:40]!r}") + ("" if old else f" | clipboard {on_it()}"))
    u("watch", 100); (rt / "busy").write_text("400"); reset(); copy(**{TEXT: b"OLD words", PNG: b"\x89PNG old picture"})
    three = [f"{n} and this one is long enough to be pasted: " + "é" * 30 + ". " for n in ("First", "Second", "Third")]
    r = c.act(*[{"do": "paste", "text": x} for x in three])
    check(f"{how}: three pastes with a history that reads late", all(x["ok"] for x in r) and wait_got("".join(three), 20), repr(got()[:200]))
    back({TEXT: b"OLD words"})
    u("watch", False); (rt / "busy").write_text("300"); reset(); copy(**{TEXT: b"OLD words", PNG: b"\x89PNG old picture"})
    three = [f"{n} and this one is long enough to be pasted: " + "é" * 30 + ". " for n in ("First", "Second", "Third")]
    r = c.act(*[{"do": "paste", "text": x} for x in three])
    ok = all(x["ok"] for x in r) and wait_got("".join(three), 20)
    check(f"{how}: three pastes right after one another", ok, "" if ok else f"| in order: {[x['r'][:90] for x in r]} | got {len(got())} of {len(''.join(three))}: {[w for w in ('First', 'Second', 'Third', 'OLD') if w in got()]}")
    check(f"{how}: and then the old content", back({TEXT: b"OLD words", PNG: b"\x89PNG old picture"}))
    reset(); copy(**{TEXT: b"OLD words"}); (rt / "busy").write_text("600")
    r = c.act({"do": "paste", "text": NEW})[0]; copy(**{TEXT: b"the user's own, just copied"})
    arrived = wait_got(NEW); time.sleep(7)
    check(f"{how}: what the user copies afterwards stays", r["ok"] and arrived and on_it().get("text/plain;charset=utf-8") == b"the user's own, just copied", on_it())
    # A paste of its own right after: it is to find what the user had copied, not the text that just went by the clipboard.
    reset(); copy(**{TEXT: b"OLD words"}); (rt / "busy").write_text("300")
    r = c.act({"do": "paste", "text": NEW}, {"do": "key", "text": "ctrl+shift+v" if app_is == TERMINAL else "ctrl+v"})
    check(f"{how}: a paste of the user's own right after finds their words", all(x["ok"] for x in r) and wait_got(NEW + "OLD words"), repr(got()[-60:]))
    back({TEXT: b"OLD words"})
    reset(); (rt / "busy").write_text("100"); copy(**{TEXT: b""})
    r = c.act({"do": "paste", "text": NEW})[0]
    check(f"{how}: nothing was copied, and the pasted text isn't left there", r["ok"] and wait_got(NEW) and back({TEXT: b""}), on_it())
    app.kill(); app.wait(); time.sleep(.5)
# Ending while the old content is still owed.
app = start(APP, {"GTK_A11Y": "none"})
u("watch", False); (rt / "busy").write_text("300"); reset(); copy(**{TEXT: b"OLD words"})
r = c.act({"do": "paste", "text": NEW})[0]; c.close(); time.sleep(1)
arrived = wait_got(NEW, 20); old = back({TEXT: b"OLD words"}, 10)
check("ended just after a paste: the text is in, and the old content is back", r["ok"] and arrived and old, f"| {r['r'][:160]!r} | got {got()[:40]!r} | clipboard {on_it()}")
app.kill(); user.kill(); print("FAILED" if bad else "ALL PASSED", bad); sys.exit(bool(bad))
