"""Shed Desk: a made-up tool lending library. Tells the test what was pressed and how the records stand."""
import json, os, threading, urllib.request
import gi
gi.require_version("Gtk", "4.0"); gi.require_version("Adw", "1")
from gi.repository import Adw, Gtk

def post(what, body):
    url = f"{os.environ.get('JOURNEY', '')}/{os.environ.get('JOB', '')}/{what}"
    try: urllib.request.urlopen(urllib.request.Request(url, json.dumps(body).encode()), timeout=3).read()
    except (OSError, ValueError): pass

def pressed(name): post("act", {"name": name})

# name, group, shelf, condition, who has it
ITEMS = [["Step ladder", "Access", "Bay 1", "Good", ""], ["Long ladder", "Access", "Bay 1", "Good", ""], ["Scaffold tower", "Access", "Yard", "Worn", "Owen Pryce, due 30 December"],
         ["Hedge trimmer", "Garden", "Bay 2", "Good", ""], ["Leaf blower", "Garden", "Bay 2", "Worn", "Sunita Rao, due 4 January"], ["Rotavator", "Garden", "Yard", "Good", ""],
         ["Pressure washer", "Cleaning", "Bay 3", "Good", ""], ["Carpet cleaner", "Cleaning", "Bay 3", "Good", ""], ["Wet and dry vacuum", "Cleaning", "Bay 3", "Worn", ""],
         ["Tile cutter", "Building", "Bay 4", "Good", ""], ["Wallpaper steamer", "Building", "Bay 4", "Good", ""], ["Cement mixer", "Building", "Yard", "Worn", ""]]
PEOPLE = ["Choose a member", "Nadine Brand", "Owen Pryce", "Nadia Brandt", "Nadia Bright", "Sunita Rao", "Felix Aubert"]
PERIODS = ["3 days", "1 week", "2 weeks", "4 weeks"]
CONDITIONS = ["Good", "Worn", "Needs repair", "Missing parts"]
loans, changed, retired, returned = [], {}, [], []

def store():
    post("state", {"loans": "; ".join(loans) or "none", "conditions": "; ".join(f"{k}: {v}" for k, v in sorted(changed.items())) or "none",
                   "retired": ", ".join(retired) or "none", "returned": ", ".join(returned) or "none"})

def button(label, act, style=None):
    b = Gtk.Button(label=label, halign=Gtk.Align.CENTER)
    if style: b.add_css_class(style)
    b.connect("clicked", lambda _: (pressed(label), act()))
    return b

def page(title, child, extra=None):
    view = Adw.ToolbarView(content=Gtk.ScrolledWindow(child=Adw.Clamp(child=child, maximum_size=620, margin_top=14, margin_bottom=20, margin_start=14, margin_end=14), hscrollbar_policy=Gtk.PolicyType.NEVER))
    bar = Adw.HeaderBar()
    if extra: bar.pack_end(extra)
    view.add_top_bar(bar)
    return Adw.NavigationPage(title=title, child=view)

def combo(title, choices, selected):
    row = Adw.ComboRow(title=title, model=Gtk.StringList.new(choices), selected=selected)
    row.connect("notify::selected", lambda *_: pressed(title))
    return row

def group(title, *rows):
    g = Adw.PreferencesGroup(title=title)
    for r in rows: g.add(r)
    return g

class Window(Adw.ApplicationWindow):
    def __init__(self, app):
        super().__init__(application=app, title="Shed Desk", default_width=820, default_height=680)
        self.nav = Adw.NavigationView(); self.toasts = Adw.ToastOverlay(child=self.nav); self.set_content(self.toasts)
        self.only = "All"
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=14)
        stats = Gtk.Label(label="12 items  ·  2 out on loan  ·  next open evening Thursday", xalign=0); stats.add_css_class("dim-label"); box.append(stats)
        self.search = Gtk.SearchEntry(placeholder_text="Search tools"); self.search.connect("search-changed", lambda *_: self.fill()); box.append(self.search)
        bar = Gtk.Box(spacing=6)
        for name in ["All", "Access", "Garden", "Cleaning", "Building"]: bar.append(button(name, lambda n=name: self.choose(n), "pill"))
        box.append(bar)
        self.listbox = Gtk.Box(orientation=Gtk.Orientation.VERTICAL); box.append(self.listbox)
        cog = Gtk.Button(icon_name="emblem-system-symbolic"); cog.connect("clicked", lambda _: pressed("cog"))
        self.nav.add(page("Shed Desk", box, cog))
        self.nav.connect("popped", lambda *_: (pressed("Back"), self.fill()))
        self.fill()

    def choose(self, name):
        self.only = name; self.fill()

    def fill(self):
        old = self.listbox.get_first_child()
        if old: self.listbox.remove(old)
        rows = []
        for item in ITEMS:
            name, kind, shelf, state, who = item
            if (self.only != "All" and kind != self.only) or self.search.get_text().lower() not in name.lower() or name in retired: continue
            row = Adw.ActionRow(title=name, subtitle=f"{kind} · {shelf} · {'On loan' if who else 'In the shed'} · {state}", activatable=True)
            row.add_suffix(Gtk.Image(icon_name="go-next-symbolic"))
            row.connect("activated", lambda _, i=item: (pressed(i[0]), self.nav.push(self.item_page(i))))
            rows.append(row)
        self.listbox.append(group("Inventory", *rows))

    def item_page(self, item):
        name, kind, shelf, state, who = item
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=16)
        status = Adw.ActionRow(title="Status", subtitle=f"Out with {who}" if who else "In the shed")
        box.append(group(name, status, Adw.ActionRow(title="Kept in", subtitle=shelf), Adw.ActionRow(title="Group", subtitle=kind)))
        cond = combo("Condition", CONDITIONS, CONDITIONS.index(state)); box.append(group("Upkeep", cond))
        def save():
            item[3] = CONDITIONS[cond.get_selected()]
            changed[name] = item[3]; store(); self.toasts.add_toast(Adw.Toast(title="Condition saved"))
        box.append(button("Save condition", save))
        if who:
            def back():
                returned.append(name); item[4] = ""; status.set_subtitle("In the shed"); store()
            box.append(button("Mark as returned", back))
        else:
            box.append(button("Lend out", lambda: self.nav.push(self.lend_page(item, status)), "suggested-action"))
        box.append(button("Retire item", lambda: (retired.append(name), store(), self.toasts.add_toast(Adw.Toast(title="Item retired"))), "destructive-action"))
        return page(name, box)

    def lend_page(self, item, status):
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=16)
        who, period = combo("Borrower", PEOPLE, 0), combo("Loan period", PERIODS, 1)
        box.append(group(f"Lend the {item[0].lower()}", who, period))
        said = Gtk.Label(wrap=True); box.append(said)
        def confirm():
            if who.get_selected() == 0: said.set_label("Choose who is borrowing it."); return
            item[4] = PEOPLE[who.get_selected()]; loans.append(f"{item[0]} > {item[4]}, {PERIODS[period.get_selected()]}"); store()
            status.set_subtitle(f"Out with {item[4]}"); self.nav.pop()
            self.toasts.add_toast(Adw.Toast(title=f"Lent to {item[4]}"))
        box.append(button("Confirm loan", confirm, "suggested-action"))
        return page("New loan", box)

app = Adw.Application(application_id="dive.test.ShedDesk", flags=32)
app.connect("activate", lambda a: (store(), Window(a).present()))
app.run([])
