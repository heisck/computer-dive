# What cost the model another look or another try: fields for dates, times and choices filled in one step, what lies under a dialog, what isn't there yet,
# and how soon it is told that something isn't there. No model runs.
# Run with: scripts/headless.sh python3 tests/rounds.py [chrome|firefox|gtk|qt]
import os, pathlib, subprocess, sys, time
sys.path.insert(0, str(pathlib.Path(__file__).parent))
from chain import Core, other, windows
which = sys.argv[1] if len(sys.argv) > 1 else "chrome"
c = Core("--no-model", "--no-ui", "--no-voice", env={"DIVE_WEB": ""}); fails = 0

def check(name, code, *want, most=9000, least=0):
    """`want`: all of it in what came of the program or in the title of a window. `most`, `least`: the ms it may take."""
    global fails
    t = time.time(); r = c.ask({"t": "go", "code": code}, limit=60)[0]["r"].split("</done>")[0]; ms = (time.time() - t) * 1000
    end = time.time() + 1.5
    while not (ok := all(w in r + " ".join(w["title"] for w in windows()) for w in want)) and time.time() < end: time.sleep(.05)
    ok = ok and least <= ms <= most; fails += not ok
    print("ok  " if ok else "FAIL", f"{ms:5.0f} ms", name, "" if ok else (r[:400] + " | " + " ".join(w["title"] for w in windows())).replace("\n", " / "), flush=True)

if which == "gtk":
    APP = """
import gi, sys; gi.require_version("Gtk", "4.0"); gi.require_version("Adw", "1"); from gi.repository import Gtk, Adw
def run(app):
    w = Adw.ApplicationWindow(application=app, title="Choices", default_width=700, default_height=500); l = Gtk.ListBox(margin_top=20)
    for name, all in (("Style", ["Light", "Dark", "Follow the system"]), ("Sleep after", [str(i) for i in range(5, 95, 5)])):
        r = Adw.ComboRow(title=name, model=Gtk.StringList.new(all)); r.connect("notify::selected", lambda r, _: w.set_title(f"Choices {r.get_title()}={r.get_selected_item().get_string()}")); l.append(r)
    w.set_content(l); w.present()
a = Adw.Application(application_id="org.example.Choices"); a.connect("activate", run); a.run()"""
    p = subprocess.Popen(["/usr/bin/python3", "-c", APP]); time.sleep(3)
    check("a drop-down of an app", "type('Style', 'Dark')", "Style=Dark", 'chose "Dark"')
    check("one with more than it shows", "type('Sleep after', '75')", "Sleep after=75")
    check("what it hasn't got, with what it has", "type('Style', 'Purple')", 'has no "Purple"', "Follow the system", "Sleep after=75")
    check("and goes on well after that", "type('Style', 'Light')", "Style=Light")
    check("something that isn't there is given up soon", "click('Nowhere')", 'no "Nowhere"', most=8000)
elif which == "qt":
    # Its places are counted from below the title bar, and the entries of a drop-down come only once it was opened.
    APP = """
from PyQt6.QtWidgets import *
a = QApplication([]); w = QMainWindow(); w.setWindowTitle("Rows"); t = QTableWidget(12, 1); w.setCentralWidget(t); w.resize(500, 460)
for i in range(12): t.setItem(i, 0, QTableWidgetItem(f"Row {'ABCDEFGHIJKL'[i]}"))
t.cellClicked.connect(lambda r, _: w.setWindowTitle(f"Rows {t.item(r, 0).text()}"))
def ask():
    d = QDialog(w); d.setWindowTitle("Details"); f = QFormLayout(d); f.addRow("Name", QLineEdit()); c = QComboBox(); c.addItems(["Family", "Friends", "Neighbours", "Work"]); f.addRow("Group", c)
    e = QComboBox(); e.addItems(["Any", "Large (old)", "Large", "Übergröße"]); f.addRow("Size", e)
    for x in (c, e): x.currentTextChanged.connect(lambda x: d.setWindowTitle(f"Details {x}."))
    d.open()
b = w.addToolBar("Actions"); b.addAction("Details").triggered.connect(ask); w.show(); a.exec()"""
    p = subprocess.Popen(["/usr/bin/python3", "-c", APP]); time.sleep(3)
    check("a row where it is, not the one above it", "click('Row E')", "Rows Row E")
    check("a drop-down in a dialog that has just come, by the words beside it", "click('Details'); type('Group', 'Neighbours')", "Details Neighbours")
    check("and once more", "type('Group', 'Friends')", "Details Friends")
    check("what it hasn't got", "type('Group', 'Nobody')", 'has no "Nobody"', "Family | Friends", "Details Friends")
    check("the very name, not the one before it that begins with it", "type('Size', 'Large')", "Details Large.")
    check("one with a letter that the keyboard hasn't got", "type('Size', 'Übergröße')", "Details Übergröße.")
else:
    page = (pathlib.Path(__file__).parent / "pages" / "rounds.html").as_uri(); p = other(which if which == "firefox" else "chrome-read", page); time.sleep(4)
    c.ask({"t": "go", "code": "wait('Rounds')"})
    check("a date", "type('Date', '2027-01-31')", "d=2027-01-31")
    check("a time, though its words are long and there is a field for plain text", "type('Start time', '10:30')", "s=10:30")
    check("a time as it is said", "type('End time', '2:15 pm')", "e=14:15")
    check("both in one", "type('Meeting', '2027-03-04T09:05')", "m=2027-03-04T09:05")
    check("what isn't a time is not put anywhere", "type('Start time', 'soon')", "give all of it like 14:30", "m=2027-03-04T09:05")
    check("and is read back as it is given", "log(see('Start time').map(x => x.value).join(), see('Meeting').map(x => x.value).join())", "10:30", "2027-03-04T09:05")
    check("a field with several lines in it is found", "log(see('Notes')[0].value.split('\\n').length + ' lines,', see('After it').length + ' after')", '2 lines, 1 after')
    check("a drop-down, not the link that has its name in it", "type('Role', 'Editor')", "r=Editor")
    check("a drop-down that a page has made itself, and opens slowly", "type('Colour', 'Green')", "c=Green")
    check("one that is open already, not the same word elsewhere on the page", "type('Colour', 'Red'); click('Colour'); wait(500); type('Colour', 'Green')", "c=Green")
    check("far down a long list, not the first that has the word in it", "type('Country', 'Samoa')", "co=Samoa", 'chose "Samoa"')
    check("one of a long list by its name", "type('Country', 'Ghana')", "co=Ghana")
    check("of two that fit alike neither", "type('Size', 'Large')", "could be any of", "Large, in store")
    check("the browser's own list that is open already", "click('Size'); wait(500); type('Size', 'Large, online')", "sz=Large, online")
    check("a time that has seconds too", "type('Exact time', '14:35')", "z=14:35")
    check("a heading in sight, not a link further down that begins like it", "click('Report'); click('Shipping')", "Rounds: shipping")
    check("what it hasn't got", "type('Colour', 'Mauve')", 'has no "Mauve"', "Blue", "shipping")
    check("a button that opens a list", "type('Assignee', 'Priya')", "who=Priya Nair")
    check("a menu is seen that takes a moment to come", "click('Options'); const m = see('archive'); log(m.length); click(m[0])", "menu Archive")
    check("a sentence with the words in it is not what they mean", "click('Options'); click('Move to')", "menu Move to folder")
    check("what is read is what came of it", "click('Report'); log(read('Total'))", "Total: 250")
    check("a name rather than the tick box for it", "click('Nadia Orlov')", "opened Nadia")
    check("the title of a window counts as there", "wait('opened Nadia')", "is there", most=2500)
    check("what a dialog covers is not pressed, and what to do is told", "click('Rename'); wait(400); click('Save')", "is covered by", "Rename file", "Cancel", "opened Nadia", most=4000)
    check("a list that the dialog opens on top of itself", "click('Status'); click('Done with it')", "state done")
    check("and the dialog can be used", "click('Apply'); click('Save')", "saved")
    check("all that was typed is in before the next click", "type('Label', 'signup page'); click('Keep')", "kept signup page")
    check("something that isn't there is given up soon", "click('Nowhere')", 'no "Nowhere"', most=8000)
    check("a dialog's button, not the browser's own that closes the window", "click('About'); click('Close')", "shut")
    check("a button behind the dialog that is closing, not the dialog's heading of that name", "click('New entry'); click('Keep entry'); click('New entry')", "entry 2")
    check("words on the page, not the browser's tab with them in its title", "click('Keep entry'); click('Pictures'); wait('Album of May'); click('Album')", "in it")
    check("what lies under a bar that stays at the top", "click('Read on'); wait('a bar'); click('Tucked away')", "tucked")
    check("what a page only fetches on the way down", "click('Copper kettle')", "took Copper kettle", most=7000)
    check("back up", "scroll('top'); wait(300)")
    check("but not while there is a sign that says to wait", "click('Work'); click('Finished')", "finished")
    # The second page: what is easily chosen, pressed or written wrong.
    c.ask({"t": "go", "code": "click('Other page'); wait('Working time')"})
    check("one of a list that looks for what is typed", "type('Owner', 'Priya')", "owner=Priya Nair")
    check("its offer to make one is not one of them", "type('Owner', 'Kofi')", "nothing was chosen", 'Create "Kofi"', "owner=Priya Nair"); c.ask({"t": "go", "code": "key('escape')"})
    check("two that differ only in brackets", "type('Region', 'Korea')", "could be any of", "Korea (North) | Korea (South)", "owner=Priya Nair")
    check("the very name, not the one before it that begins with it", "type('Fit', 'Slim')", "fit=Slim", 'chose "Slim"')
    check("one with a letter that the keyboard hasn't got", "type('Nation', 'Österreich')", "nation=Österreich", most=4500)
    check("one of several that can be chosen, once", "type('Tags', 'Blue'); wait(300)", "tags=Blue.")
    check("two fields for numbers are not a time", "type('Hours', '5')", "hours=5")
    check("the seconds of a time", "type('Lap', '14:35:20')", "lap=14:35:20")
    check("and are told", "log(see('Lap').map(x => x.value).join())", "14:35:20")
    check("seconds where there are none", "type('Alarm', '14:35:20')", "can't take", "lap=14:35:20")
    check("a time with more behind it", "type('Lap', '14:35:20:7')", "can't take", "lap=14:35:20")
    check("morning after afternoon", "type('Alarm', '14:35'); type('Alarm', '9:05')", "alarm=09:05")
    check("a day that doesn't exist", "type('Due', '2027-02-31')", "can't take", "alarm=09:05")
    check("a field that never says what is in it is waited for once", "click('Drawn field'); type('', 'a'); wait(300); type('', 'b')", "drawn b")
    ms = int(next((l for l in c.ask({"t": "go", "code": "let t = Date.now(); type('', 'c'); log(Date.now() - t)"})[0]["r"].splitlines() if l.strip().isdigit()), 9999)); fails += ms > 390; print("ok  " if ms <= 390 else "FAIL", f"{ms:5} ms and then no more", flush=True)
    check("a control that is gone is told of at once", "const b = see('Fleeting')[0]; click('Remove it'); wait(200); let t = Date.now(); try { click(b) } catch (e) { log(Date.now() - t < 1300 ? 'soon' : 'late', String(e)) }", "soon", "no longer there")
    check("what lies under something that can't be got away is not pressed", "click('Lay the glass'); click('Under glass', {right: true})", "is covered by", "Sheet of glass")
    # The user goes to another window while something is waited for, and there is a button of that name in it.
    sys.path.insert(0, str(pathlib.Path(__file__).parent.parent / "ui/tests")); from desktop import Desktop; import threading
    THEIRS = """
import gi; gi.require_version("Gtk", "4.0"); from gi.repository import Gtk
def run(app):
    w = Gtk.ApplicationWindow(application=app, title="Theirs", default_width=500, default_height=300); b = Gtk.Button(label="Hand it in"); b.connect("clicked", lambda _: w.set_title("Theirs: handed in")); w.set_child(b); w.present()
a = Gtk.Application(application_id="org.example.Theirs"); a.connect("activate", run); a.run()"""
    q = subprocess.Popen(["/usr/bin/python3", "-c", THEIRS]); d = Desktop(); d.pump(.5); end = time.time() + 15
    while not (t := next((w for w in windows() if w["title"] == "Theirs" and w["focused"]), None)) and time.time() < end: time.sleep(.1)
    c.ask({"t": "go", "code": "open('Choices'); wait(500)"})
    def away(): time.sleep(.7); d.key(0xffe1); subprocess.run(["gdbus", "call", "--session", "--dest", "org.computerdive.Shell", "--object-path", "/org/computerdive/Shell", "--method", "org.computerdive.Shell.FocusWindow", str(t["id"])], capture_output=True)
    threading.Thread(target=away).start(); check("nothing is pressed in a window that the user goes to meanwhile", "click('Hand it in')", "FAILED")
    time.sleep(.5); ok = any(w["title"] == "Theirs" for w in windows()); fails += not ok; print("ok  " if ok else "FAIL", "      and their button is as it was", flush=True); q.terminate()
p.terminate(); c.close(); print("all well" if not fails else f"{fails} failed"); sys.exit(bool(fails))
