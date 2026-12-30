# What a program writes nearly right is taken, and what it can't know is told it at once. No model runs.
# Run with: scripts/headless.sh python3 tests/tolerant.py
import os, pathlib, subprocess, sys, time
sys.path.insert(0, str(pathlib.Path(__file__).parent))
from chain import windows, Core

# A program whose command is not its name, installed before the core looks what there is.
run = pathlib.Path(os.environ["XDG_RUNTIME_DIR"])
(run / "quillcmd").write_text("""#!/usr/bin/python3
import gi; gi.require_version("Gtk", "4.0"); from gi.repository import Gtk
def run(app): Gtk.ApplicationWindow(application=app, title="Fancy Writer").present()
a = Gtk.Application(application_id="org.example.Writer"); a.connect("activate", run); a.run()
"""); (run / "quillcmd").chmod(0o700)
apps = pathlib.Path(os.environ["XDG_DATA_HOME"], "applications"); apps.mkdir(parents=True, exist_ok=True)
(apps / "org.example.Writer.desktop").write_text(f"[Desktop Entry]\nType=Application\nName=Fancy Writer\nExec={run}/quillcmd %U\n")
c = Core("--no-model", "--no-ui", "--no-voice")
fails = 0

def check(name, code, want):
    global fails
    r = c.ask({"t": "go", "code": code}, limit=60)[0]["r"].split("</done>")[0]
    ok = want in r
    fails += not ok
    print("ok  " if ok else "FAIL", name, "" if ok else r[:300].replace("\n", " / "))

check("waiting gives something to ask about", 'log(wait(() => 1) && wait(5) === undefined, typeof wait(5))', "undefined")
check("a step gives something to ask about", 'log(say("x").valueOf())', "true")
check("a copy", 'const a = {d: new Date(0), m: new Map([[1, [2]]])}; const b = structuredClone(a); log(b.m.get(1)[0], b.d.getTime(), b.m !== a.m)', "2 0 true")
check("an address taken apart", 'const u = new URL("/a/../b?q=two+words#x", "https://Example.org:81/c/d"); log(u.href, u.host, u.searchParams.get("q"))', "https://example.org:81/b?q=two+words#x example.org:81 two words")
check("letters as they are seen", 'log([...new Intl.Segmenter().segment("e\\u0301👍🏽🇬🇭a")].length, [...new Intl.Segmenter("en", {granularity: "word"}).segment("Hi there!")].filter(s => s.isWordLike).length)', "4 2")
check("later", 'let n = 0; setTimeout(() => n++, 10); log(n, new TextDecoder().decode(new TextEncoder().encode("é")), crypto.randomUUID().length)', "1 é 36")
check("a number without quotes", 'log(d42 + "!", d7)', "d42! d7")
check("a name of its own goes over that", 'const d1 = 5; log(d1 + 1)', "6")
check("a reflex knows what is around it", 'const times = 3; function twice(x) { return x * times } log(reflex((s, io) => { log("seen", twice(2)); return io.stop("done " + twice(1)) }, {seconds: 2}))', "done 3")
check("a key called Print", 'key("Print"); key("Escape"); key("Menu"); log("pressed")', "pressed\n")
# A window of this desktop, to be worked by names that are nearly right.
APP = """
import gi, subprocess; gi.require_version("Gtk", "4.0"); from gi.repository import Gtk, GLib
def run(app):
    w = Gtk.ApplicationWindow(application=app, title="Keys and Things"); box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8); w.set_child(box)
    buttons = {}
    def pressed(b):
        print(b.get_label(), flush=True)
        if b.get_label() == "Remake":
            old = buttons["Refresh"]; box.remove(old); add("Refresh")
        if b.get_label() == "Load":
            buttons["Continue"].set_sensitive(False); GLib.timeout_add(800, lambda: buttons["Continue"].set_sensitive(True) and False)
    def add(name):
        b = Gtk.Button(label=name); b.connect("clicked", pressed); box.append(b); buttons[name] = b
    for name in ["Generate key", "Delete all", "Send later", "Add to cart", "Add to list", "Remake", "Load", "Continue", "Refresh"]: add(name)
    for i in range(30): add(f"Filler {i}")
    add("Far Away")
    def pick(b):
        print("Pick", flush=True); subprocess.Popen(["/usr/bin/python3", "-c", PICK])
    o = Gtk.Button(label="Choose"); o.connect("clicked", pick); box.prepend(o)
    w.set_child(None); s = Gtk.ScrolledWindow(); s.set_child(box); w.set_default_size(300, 500); w.set_child(s)
    w.present()
PICK = '''
import gi; gi.require_version("Gtk", "4.0"); from gi.repository import Gtk
def run(app):
    w = Gtk.ApplicationWindow(application=app, title="Pick one"); b = Gtk.Button(label="Take it"); b.connect("clicked", lambda _: app.quit()); w.set_child(b); w.present()
a = Gtk.Application(application_id="org.example.Pick"); a.connect("activate", run); a.run()
'''
a = Gtk.Application(application_id="org.example.Keys"); a.connect("activate", run); a.run()
"""
app = subprocess.Popen(["/usr/bin/python3", "-c", APP], stdout=subprocess.PIPE, text=True)
os.set_blocking(app.stdout.fileno(), False)
def out():
    try:
        return os.read(app.stdout.fileno(), 65536).decode()
    except BlockingIOError:
        return ""
def pressed(name, code, want):
    """The buttons the window says were pressed, in turn."""
    global fails
    out()
    r = c.ask({"t": "go", "code": code + "; wait(300)"}, limit=60)[0]["r"].split("</done>")[0]
    got = out().split("\n")[:-1]
    ok = got == want
    fails += not ok
    print("ok  " if ok else "FAIL", name, "" if ok else f"{got} {r[:200]!r}")
# On a busy machine the window takes a while: until it is in front, a name is looked for in whatever else is.
end = time.time() + 30
while not any(w["focused"] and w["title"] == "Keys and Things" for w in windows()) and time.time() < end:
    time.sleep(.2)
time.sleep(1)
pressed("a name with words to spare", 'click("Generate a new key")', ["Generate key"])
pressed("what is waited for is what is clicked", 'wait("Generate the key"); click("Generate the key")', ["Generate key"])
check("Delete is not Delete all", 'click("Delete", {ms: 500})', 'no "Delete"')
check("nor Send, Send later", 'click("Send", {ms: 500})', 'no "Send"')
check("what there is instead is told", 'click("Generate a token", {ms: 500})', "there is: Generate key")
check("two that fit alike are told", 'click("Add", {ms: 500})', "could be any of")
pressed("off for a moment", 'click("Load"); click("Continue")', ["Load", "Continue"])
pressed("made anew under the same number", 'const id = see().find(x => x.name === "Refresh").id; click("Remake"); wait(300); click(id)', ["Remake", "Refresh"])
pressed("a number without its letter", 'click(see().find(x => x.name === "Refresh").id.slice(1))', ["Refresh"])
check("another window by another name", 'window("raise", "keys"); window("raise", "Keys and Things"); log("came")', "came")
pressed("far below what shows", 'click("Far Away")', ["Far Away"])
pressed("after a dialog of another program has closed, its opener is gone on in", 'click("Choose"); wait("Take it"); click("Take it"); wait(700); click("Refresh")', ["Pick", "Refresh"])
# A window is told of before it has grown to its size, and the pointer would meet what lies under it: its buttons are pressed by their own action.
c.ask({"t": "go", "code": 'window("raise", "Keys and Things"); wait(400)'}, limit=60)
check("a button of a window that has just come is not clicked by place", 'click("Choose"); wait("Take it"); click("Take it")', 'pressed button "Take it"')
end = time.time() + 10
while any(w["title"] == "Pick one" for w in windows()) and time.time() < end:
    time.sleep(.2)
left = [w["title"] for w in windows() if w["title"] == "Pick one"]
fails += bool(left)
print("FAIL" if left else "ok  ", "and it has done what it is for: the window is gone")
out()
check("a program is opened by its command", 'open("quillcmd"); log("no error")', "no error")
check("and it is in front", 'log(see().length >= 0 && room() !== null); wait("Fancy Writer"); log("there")', "there")
app.kill()
c.close()
print(f"{fails} failed")
sys.exit(1 if fails else 0)
