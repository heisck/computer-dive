# What a program writes nearly right is taken, and what it can't know is told it at once. No model runs.
# Run with: scripts/headless.sh python3 tests/tolerant.py
import os, pathlib, subprocess, sys, time
sys.path.insert(0, str(pathlib.Path(__file__).parent))
from lib import Core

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
check("a key called Print", 'key("Print"); key("Menu"); log("pressed")', "pressed\n")
# A window of this desktop, to be worked by names that are nearly right.
APP = """
import gi; gi.require_version("Gtk", "4.0"); from gi.repository import Gtk, GLib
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
    w.present()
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
time.sleep(4)
pressed("a name with words to spare", 'click("Generate a new key")', ["Generate key"])
pressed("what is waited for is what is clicked", 'wait("Generate the key"); click("Generate the key")', ["Generate key"])
check("Delete is not Delete all", 'click("Delete", {ms: 500})', 'no "Delete"')
check("nor Send, Send later", 'click("Send", {ms: 500})', 'no "Send"')
check("what there is instead is told", 'click("Generate a token", {ms: 500})', "there is: Generate key")
check("two that fit alike are told", 'click("Add", {ms: 500})', "could be any of")
pressed("off for a moment", 'click("Load"); click("Continue")', ["Load", "Continue"])
pressed("made anew under the same number", 'const id = see().find(x => x.name === "Refresh").id; click("Remake"); wait(300); click(id)', ["Remake", "Refresh"])
pressed("a number without its letter", 'click(see().find(x => x.name === "Refresh").id.slice(1))', ["Refresh"])
check("a place tells what was there", 'const e = see().find(x => x.name === "Load"); log(see().length); click(e.id)', "pressed")
check("another window by another name", 'window("raise", "keys"); window("raise", "Keys and Things"); log("came")', "came")
app.kill()
c.close()
print(f"{fails} failed")
sys.exit(1 if fails else 0)
