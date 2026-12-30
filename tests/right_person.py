"""The right one of two people with the same first name: emojis tell them apart, a first name alone is no guess, and nothing is sent while another chat is
open than the one that was picked. In an app and on a page. No model."""
from lib import *
import re
APP = '''
import gi, sys; gi.require_version("Gtk", "4.0")
from gi.repository import Gtk
def build(app):
    w = Gtk.ApplicationWindow(application=app, title="Chats", default_width=700, default_height=420); h = Gtk.Box(); w.set_child(h)
    if FOLDER: f = Gtk.ListBox(width_request=120); f.append(Gtk.ListBoxRow(child=Gtk.Label(label="Everyone"))); f.get_row_at_index(0).update_property([Gtk.AccessibleProperty.LABEL], ["Everyone"]); h.append(f); w.set_title("Everyone")
    l = Gtk.ListBox(width_request=300); h.append(l); v = Gtk.Box(orientation=1, hexpand=True); h.append(v); e = Gtk.Entry(placeholder_text="Write a message...", vexpand=True, valign=Gtk.Align.END)
    e.update_property([Gtk.AccessibleProperty.LABEL], ["Write a message..."]); v.append(e)
    for n, last in PEOPLE:
        r = Gtk.ListBoxRow(child=Gtk.Label(label=n, xalign=0, height_request=44)); r.who = n; r.update_property([Gtk.AccessibleProperty.LABEL], [f"{n}, {last}, 11:47 PM"]); l.append(r)
    def opened(_, r):
        if r and not FOLDER and not (STUCK and w.get_title() != "Chats"): w.set_title(r.who)
        e.grab_focus()
    l.connect("row-activated", opened)
    e.connect("activate", lambda _: (print(w.get_title() + "|" + e.get_text(), flush=True), e.set_text(""))); w.present()
a = Gtk.Application(application_id="dive.test.Chats"); a.connect("activate", build); a.run([])
'''
PAGE = '''<title>Chats</title><style>li{height:44px;list-style:none;cursor:pointer}</style><ul id=f role=list style="float:left;width:120px;margin:0;padding:0"></ul><ul id=l role=list style="margin-left:160px"></ul><input aria-label="Type a message" id=m><pre id=o></pre><script>
if (FOLDER) { f.innerHTML = '<li role=listitem tabindex=0 aria-label="Everyone">Everyone</li>'; document.title = "Everyone"; }
for (const [n, last] of PEOPLE) { const li = document.createElement("li"); li.setAttribute("role", "listitem"); li.tabIndex = 0; li.setAttribute("aria-label", n + ", " + last + ", 11:47 PM"); li.textContent = n; l.append(li);
  li.onclick = () => { if (!FOLDER && !(STUCK && document.title !== "Chats")) document.title = n; m.focus(); }; }
m.onkeydown = (e) => { if (e.key === "Enter") { o.textContent += document.title + "|" + m.value + "\\n"; m.value = ""; } };</script>'''
STONE, CACTUS, OMAR = "Nadia Stone", "Nadia🌵🎈☀️", "Omar"
PEOPLE = [(STONE, "Seen, ok"), (CACTUS, "Not seen, Here is the long list of what to bring along to the lake"), (OMAR, "Seen, bye")]
send = lambda n: f"click({json.dumps(n, ensure_ascii=False)}); type('message', 'hi', {{enter: true}})"
# what is run, whether a second chat won't open (or "folder": there is a list of folders too, and the window is called after the one that is open), what is to arrive, what is to be said
CASES = [("the emojis asked for", send(CACTUS), False, [f"{CACTUS}|hi"], None), ("the other one", send(STONE), False, [f"{STONE}|hi"], None), ("a first name alone", send("Nadia"), False, [], "could be any of"),
         ("only one of that name", send("Omar"), False, [f"{OMAR}|hi"], None), ("another chat stayed open", send(STONE) + ";" + send(CACTUS), True, [f"{STONE}|hi"], "nothing was sent"),
         ("a window that is called after the folder", send(CACTUS), "folder", ["Everyone|hi"], None)]
bad = 0; c = Core("--no-model", "--no-ui", "--no-voice")
def told(name, where, got, want, r, says):
    global bad
    ok = got == want and (says is None or says in r); bad += not ok; print("ok  " if ok else "FAIL", where, name, "" if ok else f"{got} {r[:400]!r}", flush=True)
for name, code, stuck, want, says in CASES:
    p = subprocess.Popen(["/usr/bin/python3", "-c", APP.replace("PEOPLE", repr(PEOPLE)).replace("STUCK", str(stuck == True)).replace("FOLDER", str(stuck == "folder"))], stdout=subprocess.PIPE, text=True, env={**os.environ, "GTK_A11Y": "atspi"}); time.sleep(2)
    r = c.ask({"t": "go", "code": f"window('raise', '{'Everyone' if stuck == 'folder' else 'Chats'}'); wait(300); " + code}, limit=60)[0]["r"]; time.sleep(.4); p.kill(); told(name, "app ", p.stdout.read().split("\n")[:-1], want, r, says)
f = pathlib.Path(tempfile.mkdtemp()) / "chats.html"
for name, code, stuck, want, says in CASES:
    f.write_text("<!doctype html><meta charset=utf-8>" + PAGE.replace("PEOPLE", json.dumps(PEOPLE)).replace("STUCK", str(stuck == True).lower()).replace("FOLDER", str(stuck == "folder").lower()))
    r = c.ask({"t": "go", "code": f"open('file://{f}'); wait(300); " + code}, limit=60)[0]["r"]
    out = c.ask({"t": "go", "code": "log(page(() => document.querySelector('pre').textContent))"}, limit=60)[0]["r"]; got = re.findall(r"^\"?(\w.*\|hi)", out.split("<screen>")[0], re.M); told(name, "page", got, want, r, says)
c.close(); print("FAILED" if bad else "ALL PASSED", bad); sys.exit(bool(bad))
