"""A settings window of GTK 4 and libadwaita for a journey: six sections, one with sub-pages. Tells the test each control used and what differs from how it started."""
import json, os, queue, threading, urllib.request
import gi
gi.require_version("Gtk", "4.0"); gi.require_version("Adw", "1")
from gi.repository import Adw, Gtk

posts = queue.Queue()
def send():   # one thread, so that a later state never arrives before an earlier one
    while True:
        what, body = posts.get()
        try: urllib.request.urlopen(f"{os.environ['JOURNEY']}/{os.environ['JOB']}/{what}", json.dumps(body).encode(), timeout=2).close()
        except Exception: pass
threading.Thread(target=send, daemon=True).start()
def act(name): posts.put(("act", {"name": name}))

def switch(key, title, on): return ("switch", key, title, on)
def spin(key, title, value, low, high): return ("spin", key, title, value, low, high)
def combo(key, title, value, *options): return ("combo", key, title, value, options)

SECTIONS = {
    "General": [combo("general.language", "Language", "English", "English", "Français", "Deutsch"), switch("general.login", "Open at login", False),
                switch("general.updates", "Install updates automatically", True), ("reset",)],
    "Appearance": [combo("appearance.theme", "Theme", "Follow system", "Follow system", "Light", "Dark"), combo("appearance.size", "Text size", "Medium", "Small", "Medium", "Large"),
                   switch("appearance.animations", "Animations", True), switch("appearance.contrast", "High contrast", False)],
    "Notifications": [switch("notifications.allow", "Allow notifications", True), switch("notifications.previews", "Show message previews", True),
                      switch("notifications.badges", "Badges on app icons", True), ("sub", "Quiet hours"), ("sub", "Alerts per app")],
    "Network": [switch("network.proxy", "Use a proxy", False), switch("network.metered", "Metered connection", False), spin("network.sync", "Sync every (minutes)", 15, 5, 120)],
    "Privacy": [switch("privacy.reports", "Send usage reports", False), switch("privacy.recent", "Remember recent files", True), spin("privacy.history", "Keep history (days)", 30, 1, 365)],
    "Power": [spin("power.dim", "Dim screen after (minutes)", 5, 1, 120), spin("power.sleep", "Sleep after (minutes)", 15, 1, 120),
              combo("power.button", "Power button", "Suspend", "Suspend", "Ask", "Do nothing"), switch("power.saver", "Battery saver", False)],
}
SUBS = {
    "Quiet hours": [switch("quiet.on", "Use quiet hours", True), spin("quiet.start", "Starts at (hour)", 23, 0, 23), spin("quiet.end", "Ends at (hour)", 7, 0, 23),
                    switch("quiet.weekends", "Weekends only", False)],
    "Alerts per app": [switch("alerts.mail", "Mail alerts", True), switch("alerts.calendar", "Calendar alerts", True), switch("alerts.chat", "Chat alerts", False)],
}
FIRST = {r[1]: r[3] for rows in [*SECTIONS.values(), *SUBS.values()] for r in rows if r[0] in ("switch", "spin", "combo")}
now, was_reset = dict(FIRST), ["no"]

def tell():
    text = lambda v: ("on" if v else "off") if isinstance(v, bool) else str(v)
    changed = "; ".join(f"{k}={text(now[k])}" for k in sorted(now) if now[k] != FIRST[k])
    posts.put(("state", {"changed": changed or "nothing", "reset": was_reset[0]}))

def put(key, title, value):
    act(title); now[key] = value
    if key == "appearance.theme":
        Adw.StyleManager.get_default().set_color_scheme({"Light": Adw.ColorScheme.FORCE_LIGHT, "Dark": Adw.ColorScheme.FORCE_DARK}.get(value, Adw.ColorScheme.DEFAULT))
    tell()

def row(spec, nav, window):
    kind = spec[0]
    if kind == "switch":
        _, key, title, _ = spec; r = Adw.SwitchRow(title=title, active=now[key]); r.connect("notify::active", lambda r, _: put(key, title, r.get_active()))
    elif kind == "spin":
        _, key, title, _, low, high = spec; r = Adw.SpinRow.new_with_range(low, high, 1); r.set_title(title); r.set_value(now[key])
        r.connect("notify::value", lambda r, _: int(r.get_value()) != now[key] and put(key, title, int(r.get_value())))
    elif kind == "combo":
        _, key, title, _, options = spec; r = Adw.ComboRow(title=title, model=Gtk.StringList.new(list(options))); r.set_selected(options.index(now[key]))
        r.connect("notify::selected", lambda r, _: put(key, title, options[r.get_selected()]))
    elif kind == "sub":
        name = spec[1]; r = Adw.ActionRow(title=name, activatable=True); r.add_suffix(Gtk.Image.new_from_icon_name("go-next-symbolic"))
        r.connect("activated", lambda _: (act(name), nav.push(page(name, SUBS[name], nav, window))))
    else:
        r = Adw.ActionRow(title="Start over", subtitle="Puts every setting back as it came"); b = Gtk.Button(label="Reset all settings", valign=Gtk.Align.CENTER, css_classes=["destructive-action"]); r.add_suffix(b)
        def reset(_): act("Reset all settings"); now.update(FIRST); was_reset[0] = "yes"; tell()
        b.connect("clicked", reset)
    return r

def page(title, rows, nav, window):
    group = Adw.PreferencesGroup()
    for spec in rows: group.add(row(spec, nav, window))
    body = Adw.PreferencesPage(); body.add(group); frame = Adw.ToolbarView(); frame.add_top_bar(Adw.HeaderBar()); frame.set_content(body)
    return Adw.NavigationPage(title=title, child=frame)

def build(app):
    w = Adw.ApplicationWindow(application=app, title="Workstation Settings", default_width=900, default_height=620)
    box = Gtk.Box(); side = Gtk.ListBox(css_classes=["navigation-sidebar"]); side.set_size_request(200, -1); nav = Adw.NavigationView(hexpand=True)
    for name in SECTIONS:
        r = Gtk.ListBoxRow(); r.set_child(Gtk.Label(label=name, xalign=0, margin_top=8, margin_bottom=8, margin_start=6)); r.name = name; side.append(r)
    shown = ["General"]
    def choose(_, r):
        if r and r.name != shown[0]: shown[0] = r.name; act(r.name); nav.replace([page(r.name, SECTIONS[r.name], nav, w)])
    nav.replace([page("General", SECTIONS["General"], nav, w)]); side.select_row(side.get_row_at_index(0)); side.connect("row-selected", choose)
    nav.connect("popped", lambda *_: act("Back"))
    box.append(side); box.append(Gtk.Separator(orientation=Gtk.Orientation.VERTICAL)); box.append(nav); w.set_content(box); w.present(); tell()

app = Adw.Application(application_id="dive.journey.settings", flags=32); app.connect("activate", build); app.run([])
