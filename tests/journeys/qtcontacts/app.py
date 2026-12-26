"""A contacts window of Qt for a journey: a table, a toolbar and a modal Edit dialog. Tells the test each control used and the whole list as it stands."""
import json, os, queue, re, sys, threading, urllib.request
from PyQt6.QtCore import QEvent, QObject, Qt
from PyQt6.QtGui import QAction
from PyQt6.QtWidgets import QApplication, QComboBox, QDialog, QDialogButtonBox, QFormLayout, QHeaderView, QLineEdit, QMainWindow, QMessageBox, QTableWidget, QTableWidgetItem, QToolBar

posts = queue.Queue()
def send():   # one thread, so that a later state never arrives before an earlier one
    while True:
        what, body = posts.get()
        try: urllib.request.urlopen(f"{os.environ['JOURNEY']}/{os.environ['JOB']}/{what}", json.dumps(body).encode(), timeout=2).close()
        except Exception: pass
threading.Thread(target=send, daemon=True).start()
def act(name): posts.put(("act", {"name": name}))

GROUPS = ["Family", "Friends", "Neighbours", "Work", "Other"]
people = [list(p) for p in (
    ("Aisha Bello", "555 0111", "aisha@example.org", "Friends"), ("Ben Carver", "555 0125", "ben@example.org", "Work"), ("Carla Mendes", "555 0102", "carla@example.org", "Neighbours"),
    ("Daniel Okoro", "555 0164", "daniel@example.org", "Friends"), ("Daniela Okoro", "555 0177", "daniela@example.org", "Family"), ("Elif Kaya", "555 0133", "elif@example.org", "Work"),
    ("Farid Haddad", "555 0190", "farid@example.org", "Other"), ("Grace Lim", "555 0158", "grace@example.org", "Family"), ("Hugo Brandt", "555 0146", "hugo@example.org", "Neighbours"),
    ("Ines Duarte", "555 0119", "ines@example.org", "Friends"), ("Jonas Weber", "555 0172", "jonas@example.org", "Work"))]

def digits(phone): return re.sub(r"\D", "", phone)
def tell():
    posts.put(("state", {"contacts": "; ".join(sorted(f"{n.strip()}|{digits(p)}|{e.strip()}|{g}" for n, p, e, g in people))}))

class Field(QLineEdit):
    def __init__(self, text, name): super().__init__(text); self.name = name
    def mousePressEvent(self, e): act(f"{self.name} field"); super().mousePressEvent(e)

class Group(QComboBox):
    def mousePressEvent(self, e): act("Group"); super().mousePressEvent(e)

class Contact(QDialog):
    def __init__(self, parent, title, values):
        super().__init__(parent); self.setWindowTitle(title); self.setModal(True); self.setMinimumWidth(380); form = QFormLayout(self)
        self.fields = [Field(values[0], "Name"), Field(values[1], "Phone"), Field(values[2], "Email")]
        for label, f in zip(("Name", "Phone", "Email"), self.fields): form.addRow(label, f)
        self.group = Group(); self.group.addItems(GROUPS); self.group.setCurrentText(values[3]); self.group.activated.connect(lambda i: act(f"choose {GROUPS[i]}")); form.addRow("Group", self.group)
        box = QDialogButtonBox(QDialogButtonBox.StandardButton.Ok | QDialogButtonBox.StandardButton.Cancel); form.addRow(box)
        box.accepted.connect(lambda: (act("OK"), self.accept())); box.rejected.connect(lambda: (act("Cancel"), self.reject()))
    def values(self): return [f.text().strip() for f in self.fields] + [self.group.currentText()]

class Book(QMainWindow):
    def __init__(self):
        super().__init__(); self.setWindowTitle("Address Book"); self.resize(880, 540)
        bar = QToolBar("Actions"); bar.setMovable(False); self.addToolBar(bar)
        for text, do in (("New contact", self.new), ("Edit", self.edit), ("Delete", self.delete)):
            a = QAction(text, self); a.triggered.connect(lambda _, t=text, d=do: (act(t), d())); bar.addAction(a)
        self.table = t = QTableWidget(0, 4); t.setHorizontalHeaderLabels(["Name", "Phone", "Email", "Group"]); self.setCentralWidget(t)
        t.setSelectionBehavior(QTableWidget.SelectionBehavior.SelectRows); t.setSelectionMode(QTableWidget.SelectionMode.SingleSelection); t.setEditTriggers(QTableWidget.EditTrigger.NoEditTriggers)
        t.horizontalHeader().setSectionResizeMode(QHeaderView.ResizeMode.Stretch); t.verticalHeader().setVisible(False)
        t.horizontalHeader().sectionClicked.connect(lambda i: act(f"header {t.horizontalHeaderItem(i).text()}"))
        t.cellClicked.connect(lambda r, _: act(f"row {t.item(r, 0).text()}")); t.cellDoubleClicked.connect(lambda r, _: self.edit())
        t.viewport().installEventFilter(self); self.fill()

    def eventFilter(self, thing, e):
        if e.type() == QEvent.Type.MouseButtonPress and self.table.itemAt(e.position().toPoint()) is None: act(None)
        return False

    def fill(self, choose=None):
        people.sort(key=lambda p: p[0].lower()); self.table.setRowCount(len(people))
        for r, p in enumerate(people):
            for c, v in enumerate(p): self.table.setItem(r, c, QTableWidgetItem(v))
        self.table.clearSelection(); self.table.setCurrentItem(None)
        if choose in people: self.table.selectRow(people.index(choose))
        tell()

    def current(self):
        rows = self.table.selectionModel().selectedRows()
        return people[rows[0].row()] if rows else None

    def new(self):
        d = Contact(self, "New contact", ["", "", "", "Other"])
        if d.exec() and d.values()[0]: p = d.values(); people.append(p); self.fill(p)

    def edit(self):
        p = self.current()
        if not p: return QMessageBox.information(self, "Edit", "Choose a contact first.")
        d = Contact(self, f"Edit {p[0]}", p)
        if d.exec(): p[:] = d.values(); self.fill(p)

    def delete(self):
        p = self.current()
        if p and QMessageBox.question(self, "Delete contact", f"Delete {p[0]}?") == QMessageBox.StandardButton.Yes: act("Yes, delete"); people.remove(p); self.fill()

app = QApplication(sys.argv); app.setDesktopFileName("dive.journey.contacts"); w = Book(); w.show(); app.exec()
