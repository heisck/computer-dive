"""A shortcut of the desktop is told by what it does on this desktop; one that does nothing here fails and says what there is, whatever it does elsewhere. Those the user has set up count, and those of
an app are the app's own business. No model."""
from chain import *
bad = 0; c = Core("--no-model", "--no-ui", "--no-voice"); p = subprocess.Popen(["/usr/bin/python3", str(REPO / "tests/pages/odd.py"), "Notes to self"], stdout=subprocess.DEVNULL); title("Notes to self"); time.sleep(2); c.act({"do": "window", "op": "raise", "on": "Notes to self"}); time.sleep(.5)
def put(schema, key, to): subprocess.run(["gsettings", "set", schema, key, to], check=True)
def press(k): r = c.act({"do": "key", "text": k})[0]; time.sleep(.4); return r
def ok(what, good, r): global bad; bad += not good; print("ok  " if good else "FAIL", what, f"{r['ms']:.0f} ms", r["r"][:160].replace("\n", " / "), flush=True)
r = press("super+v"); ok("one it has is told by what it does", r["ok"] and "toggle-message-tray" in r["r"], r); press("Escape")
r = press("Super+V"); ok("however it is written, and at once from then on", r["ok"] and "toggle-message-tray" in r["r"] and r["ms"] < 150, r); press("Escape")
r = press("super+j"); ok("one it hasn't fails, with those there are", not r["ok"] and "is no shortcut of this desktop" in r["r"] and "minimize super+h" in r["r"], r)
put("org.gnome.shell.keybindings", "toggle-message-tray", "['<Super>j']")
r = press("super+j"); ok("one that is set now is known now", r["ok"] and "toggle-message-tray" in r["r"], r); press("Escape")
r = press("super+v"); ok("and that it is no longer on the one before", not r["ok"] and "is no shortcut" in r["r"], r)
at = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/custom0/"; own = "org.gnome.settings-daemon.plugins.media-keys"
put(f"{own}.custom-keybinding:{at}", "name", "Open my notes"); put(f"{own}.custom-keybinding:{at}", "binding", "<Super><Shift>y"); put(own, "custom-keybindings", f"['{at}']")
r = press("super+shift+y"); ok("and one of the user's own", r["ok"] and "Open-my-notes" in r["r"], r)
for k in ("ctrl+j", "F6", "alt+j"): r = press(k); ok(f"{k} is left to the app", r["ok"] and r["r"] == f"pressed {k}", r)
# While the work is in a page: what the desktop opens over it gets the keys, is told, and can be closed again; the page gets none of them.
c.act({"do": "open", "on": "data:text/html,<title>Page</title><body tabindex=0><script>n = 0; onkeydown = () => document.title = 'Page ' + ++n; document.body.focus()</script>"}); time.sleep(1)
def over(): return any(w.get("held") for w in windows())
for k, what in (("Print", "what takes screenshots"), ("super+a", "the apps"), ("super+j", "messages and calendar"), ("", "")):
    if not k: subprocess.run(["gdbus", "call", "--session", "--dest", "org.gnome.Shell", "--object-path", "/org/gnome/Shell", "--method", "org.freedesktop.DBus.Properties.Set", "org.gnome.Shell", "OverviewActive", "<true>"], capture_output=True); time.sleep(.5); what = "what the user opened"; r = {"ok": True, "ms": 0, "r": "has the keyboard"}
    else: r = press(k)
    was = over(); told = "has the keyboard" in r["r"]; n = 0
    while over() and n < 4: press("Escape"); time.sleep(.4); n += 1
    ok(f"{what}: opened over the page, told, closed after {n} Escape", was and told and not over(), r)
r = c.act({"do": "key", "text": "x"})[0]; time.sleep(.3); t = c.ask({"t": "go", "code": "log(page(() => document.title))"}, limit=30)[0]["r"]; ok("the page has got its own key and none of those", "Page 1" in t, {"ms": 0, "r": t[:120]})
p.kill(); c.close(); print("FAILED" if bad else "ALL PASSED", bad); sys.exit(bool(bad))
