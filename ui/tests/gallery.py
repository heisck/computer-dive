#!/usr/bin/python3
"""Screenshots of the real host for looking at, into ui/tests/shots/:

  scripts/headless.sh python3 ui/tests/gallery.py bead       # every state of the bead, light and dark, over three backgrounds
  scripts/headless.sh python3 ui/tests/gallery.py glass [NAME]   # the glass up close over six backgrounds; also with SCALE=1.25 SIZE=1920x1080
  scripts/headless.sh python3 ui/tests/gallery.py ink        # drawings, a widget and the cursor over three backgrounds
  scripts/headless.sh python3 ui/tests/gallery.py cursor     # the cursor at rest in the bead, at work and on its way; also with SCALE=1.25 or 2
  scripts/headless.sh python3 ui/tests/gallery.py real [NAME]    # text box, answer, card, drag, lock screen, fullscreen film
  SIZE=800x600 scripts/headless.sh python3 ui/tests/gallery.py small   # a small screen with far too much text
"""
import json
import os
import subprocess
import sys
import threading
import time

import cairo

HERE = os.path.dirname(os.path.abspath(__file__))
SHOTS = os.path.join(HERE, "shots")
sys.path.insert(0, HERE)
from desktop import Desktop  # noqa: E402
from fake_core import ANSWER, WIDGET, FakeCore  # noqa: E402

WHAT = sys.argv[1] if len(sys.argv) > 1 else "bead"
WIDTH, HEIGHT = map(int, os.environ.get("SIZE", "1280x800").split("x"))


class Stage:
    def __init__(self):
        self.d = Desktop()
        self.d.hide_overview()
        self.app = None
        self.backdrop("--light")
        self.core = FakeCore()
        self.host = self.core.start_host("--exit-with-core", "--measure", stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
        self.lines = []
        threading.Thread(target=lambda: self.lines.extend(iter(self.host.stdout.readline, "")), daemon=True).start()
        self.d.wait(lambda: any(line.startswith("ready") for line in self.lines), 20, "host never became ready")
        self.d.pump(0.6)

    def backdrop(self, *args):
        old = self.app
        self.app = subprocess.Popen([sys.executable, os.path.join(HERE, "backdrop.py"), *args], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.d.pump(1.6)
        if old:
            old.terminate()
            old.wait(5)
            self.d.pump(0.5)

    def theme(self, scheme):
        subprocess.run(["gsettings", "set", "org.gnome.desktop.interface", "color-scheme", scheme], check=True)
        self.d.pump(0.5)

    def click(self, key):
        self.d.pump(0.4)
        at = json.loads(next(line for line in reversed(self.lines) if line.startswith("layout"))[7:])[key]
        self.d.click(*at)

    def close(self):
        self.core.close()
        try:
            self.host.wait(3)
        except subprocess.TimeoutExpired:
            self.host.kill()
        self.app.terminate()


def sheet(cells, path, columns):
    """Tiles equally sized crops into one picture."""
    images = [cairo.ImageSurface.create_from_png(cell) for cell in cells]
    w, h = images[0].get_width(), images[0].get_height()
    out = cairo.ImageSurface(cairo.FORMAT_RGB24, w * columns + 4 * (columns - 1), h * ((len(images) + columns - 1) // columns) + 4)
    cr = cairo.Context(out)
    cr.set_source_rgb(1, 0, 1)
    cr.paint()
    for i, image in enumerate(images):
        cr.set_source_surface(image, (i % columns) * (w + 4), (i // columns) * (h + 4))
        cr.rectangle((i % columns) * (w + 4), (i // columns) * (h + 4), w, h)
        cr.fill()
    out.write_to_png(path)
    for cell in cells:
        os.unlink(cell)


def voice(stage, seconds=1.0):
    stage.core.send("vad", speaking=True)
    stage.core.send("state", mode="listening")
    for i in range(int(seconds * 20)):
        stage.core.send("level", v=0.35 + 0.6 * abs((i % 7) - 3) / 3)
        stage.d.pump(0.05)


def bead(stage):
    d, core = stage.d, stage.core
    crop = (WIDTH // 2 - 230, 28, 460, 200)
    for scheme in ("default", "prefer-dark"):
        stage.theme(scheme)
        name = "dark" if scheme == "prefer-dark" else "light"
        cells = []

        def take(label):
            d.pump(0.15)
            cells.append(os.path.join(SHOTS, f"cell-{len(cells)}-{label}.png"))
            d.shot(cells[-1], crop=crop)

        for background in ("--light", "--dark", "--busy"):
            stage.backdrop(background)
            core.send("state", mode="idle")
            d.pump(0.6)
            take("idle")
            voice(stage)
            take("listening")
            core.send("state", mode="acting")
            d.pump(0.5)
            take("working")
            core.send("say", text=ANSWER, tone="done")
            core.send("state", mode="idle")
            d.pump(1.6)
            take("answer")
            core.send("erase")
            stage.click("orb")
            d.pump(0.6)
            d.type("make it louder")
            d.pump(0.3)
            take("typing")
            d.key(0xff1b)
            d.pump(0.5)
        sheet(cells, os.path.join(SHOTS, f"bead-{name}.png"), 5)
    stage.theme("default")


BEHIND = ("--light", "--dark", "--page", "--busy", "--photo", "--video")


def close_up(stage, at=66):
    """The bead and a little around it, as sharp as the screen shows it. `at`: its middle, below the screen's top."""
    _, width, _, _ = stage.d.frame
    dense = width / (1536 if width == 1920 else width)
    half = round(46 * dense)
    return (width // 2 - half, round(at * dense) - half, 2 * half, 2 * half)


def glass(stage):
    """One picture a background and state (idle, listening, working twice), and all of them on one sheet."""
    d, core = stage.d, stage.core
    out = os.path.join(SHOTS, "glass", sys.argv[2] if len(sys.argv) > 2 else "now")
    os.makedirs(out, exist_ok=True)
    photo = os.environ.get("PHOTO")
    cells = []
    for background in BEHIND:
        name = background[2:]
        stage.backdrop(f"{background}={photo}" if photo and name in ("photo", "video") else background, "--bare")
        core.send("state", mode="idle")
        d.pump(1.2)

        def take(label):
            cells.append(os.path.join(out, f"{name}-{label}.png"))
            d.shot(cells[-1], crop=close_up(stage))

        take("idle")
        voice(stage)
        take("listening")
        core.send("state", mode="acting")
        d.pump(1.0)
        take("working")
        d.pump(0.62)
        take("diving")
        core.send("state", mode="idle")
        d.pump(0.8)
        d.shot(os.path.join(out, f"{name}-screen.png"), crop=(d.frame[1] // 2 - 240, 0, 480, 200))
    # Four times as large, so that single pixels can be judged.
    images = [cairo.ImageSurface.create_from_png(cell) for cell in cells]
    side, zoom = images[0].get_width(), 3
    sheet_ = cairo.ImageSurface(cairo.FORMAT_RGB24, 4 * (side * zoom + 6), len(BEHIND) * (side * zoom + 6))
    cr = cairo.Context(sheet_)
    cr.set_source_rgb(1, 0, 1)
    cr.paint()
    for i, image in enumerate(images):
        cr.save()
        cr.translate((i % 4) * (side * zoom + 6), (i // 4) * (side * zoom + 6))
        cr.scale(zoom, zoom)
        cr.rectangle(0, 0, side, side)
        cr.clip()
        cr.set_source_surface(image, 0, 0)
        cr.get_source().set_filter(cairo.FILTER_NEAREST)
        cr.paint()
        cr.restore()
    sheet_.write_to_png(os.path.join(out, "sheet.png"))


BOARD = [{"k": "path", "d": "M560 250V520"}, {"k": "path", "d": "M650 250V520"}, {"k": "path", "d": "M475 340H735"}, {"k": "path", "d": "M475 430H735"}]


def ink(stage):
    d, core = stage.d, stage.core
    cells = []
    for background in ("--light", "--dark", "--busy"):
        stage.backdrop(background)
        core.send("erase")
        core.send("draw", id="board", shapes=BOARD)
        for i, (kind, x, y) in enumerate((("o", 605, 385), ("x", 515, 295), ("o", 695, 475), ("x", 695, 295))):
            shape = [{"k": "circle", "x": x, "y": y, "r": 28}] if kind == "o" else \
                [{"k": "path", "d": f"M{x - 25} {y - 25}L{x + 25} {y + 25}", "color": "red"}, {"k": "path", "d": f"M{x + 25} {y - 25}L{x - 25} {y + 25}", "color": "red"}]
            core.send("draw", id=f"m{i}", shapes=shape)
        core.send("draw", id="teach", shapes=[
            {"k": "text", "x": 80, "y": 120, "text": "Your move!", "size": 46},
            {"k": "arrow", "x1": 230, "y1": 200, "x2": 460, "y2": 300},
            {"k": "text", "x": 90, "y": 560, "text": "a² + b² = c²", "size": 38, "color": "black"},
            {"k": "highlight", "x": 24, "y": 640, "w": 340, "h": 28},
            {"k": "rect", "x": 800, "y": 560, "w": 220, "h": 90}, {"k": "step", "x": 800, "y": 560, "n": 1},
            {"k": "text", "x": 820, "y": 690, "text": "This switch turns on dark mode everywhere.", "fill": True}])
        core.send("cursor", x=880, y=260, ms=0, act="move", label="Subscribe")
        core.send("state", mode="acting")
        core.send("predict", box=[780, 310, 180, 40], label="Play")
        if background == "--busy":
            core.send("widget", id="w", title="Heat map", x=60, y=200, w=340, html=WIDGET)
        d.pump(2.6)
        cells.append(os.path.join(SHOTS, f"ink-{background[2:]}.png"))
        d.shot(cells[-1])
        core.send("widget_close", id="w")
        core.send("predict", box=None)
    stage.theme("prefer-dark")
    core.send("widget", id="w", title="Heat map", x=60, y=200, w=340, html=WIDGET)
    d.pump(2.0)
    d.shot(os.path.join(SHOTS, "widget-dark.png"))


PANEL = """<div class="big">3 old downloads</div><p class="muted">Nothing has opened them since May.</p>
<div class="stat"><span class="value">4.2 GB</span><span class="label">Space</span></div><div class="stat"><span class="value">87 days</span><span class="label">Untouched</span></div>
<button class="primary">Delete them</button><button>Keep</button>"""


def real(stage):
    """The glass where it is met: the text box, the words under the bead, an answer, a card with buttons written one after
    another, the bead dragged, a locked screen and back, and a film filling the screen."""
    d, core = stage.d, stage.core
    out = os.path.join(SHOTS, "real", sys.argv[2] if len(sys.argv) > 2 else "")
    os.makedirs(out, exist_ok=True)
    photo = ["--photo=" + os.environ["PHOTO"]] if os.environ.get("PHOTO") else ["--photo"]
    video = ["--video=" + os.environ["PHOTO"]] if os.environ.get("PHOTO") else ["--video"]

    def shot(name):
        d.shot(os.path.join(out, name + ".png"))

    scale = float(os.environ.get("SCALE") or 1)

    def at(key):
        """Where the host says a control is, in the pixels the pointer moves by (the host counts in the desktop's own)."""
        d.pump(0.4)
        return [v * scale for v in json.loads(next(line for line in reversed(stage.lines) if line.startswith("layout"))[7:])[key]]

    for name, args in (("light", ["--light"]), ("dark", ["--dark"]), ("page", ["--page"]), ("busy", ["--busy"]), ("photo", photo)):
        stage.backdrop(*args, "--bare")
        core.send("state", mode="acting", task="x")
        core.send("goal", text="Finding old downloads")
        core.send("widget", id="w", title="Downloads", x=int(WIDTH / float(os.environ.get("SCALE") or 1)) - 420, y=170, w=360, html=PANEL)
        core.send("say", text="I found three downloads nothing has opened since May. Shall I delete them?", tone="ask", at=[60, 220, 420])
        core.send("draw", id="d", shapes=[{"k": "text", "x": 80, "y": 420, "text": "This card sits on glass too.", "fill": True}])
        d.pump(2.6)
        shot(name + "-all")
        core.send("erase")
        core.send("widget_close", id="w")
        core.send("goal", text="")
        core.send("state", mode="idle")
        d.pump(0.9)
        d.click(*at("orb"))
        d.pump(0.9)
        shot(name + "-typing")
        d.key(0xff1b)
        d.pump(0.6)

    stage.backdrop("--busy", "--bare")
    d.pump(0.5)
    x, y = at("orb")
    d.move(x, y)
    d.pump(0.4)
    shot("hover")
    d._input("NotifyPointerButton", "(ib)", 0x110, True)
    for step in range(1, 13):
        d.move(x - 300 * step / 12, y + 250 * step / 12)
        d.pump(0.02)
    d.pump(0.3)
    shot("dragging")
    d._input("NotifyPointerButton", "(ib)", 0x110, False)
    d.pump(1.0)
    shot("dropped")
    core.send("dock", v="top", h="center")
    d.pump(0.12)
    shot("arriving")
    d.pump(1.0)

    def lock(on):
        subprocess.run(["gdbus", "call", "--session", "-d", "org.gnome.ScreenSaver", "-o", "/org/gnome/ScreenSaver",
                        "-m", "org.gnome.ScreenSaver.SetActive", "true" if on else "false"], check=False, stdout=subprocess.DEVNULL)
        d.pump(2.5)

    lock(True)
    shot("locked")
    lock(False)
    d.hide_overview()
    d.pump(1.5)
    shot("unlocked")

    stage.backdrop(*video, "--bare", "--fullscreen")
    d.pump(1.0)
    shot("film-1")
    d.pump(0.7)
    shot("film-2")
    core.send("state", mode="acting", task="x")
    core.send("cursor", x=300, y=300, ms=0, act="move")
    d.pump(1.6)
    shot("film-working")
    # The agent's cursor beside the one in the resting bead: they are to be the same.
    stage.backdrop("--light", "--bare")
    core.send("state", mode="idle")
    d.pump(1.5)
    core.send("cursor", x=int(WIDTH / scale / 2) + 90, y=34, ms=0, act="move")
    d.pump(0.5)
    shot("two-cursors")
    core.send("cursor", act="idle")
    d.pump(1.0)
    d.click(*at("orb"))
    d.pump(0.9)
    d.click(*at("quit"))
    d.pump(0.1)
    shot("leaving")


def cursor(stage):
    d, core, scale = stage.d, stage.core, float(os.environ.get("SCALE", 1))
    bead = [int(v) for v in json.loads(next(line for line in reversed(stage.lines) if line.startswith("layout"))[7:])["orb"]]

    def shot(name, x, y, w, h):
        d.shot(os.path.join(SHOTS, f"cursor-{scale:g}-{name}.png"), crop=[round(v * scale) for v in (x, y, w, h)])

    for ground in ("light", "dark"):
        stage.backdrop(f"--{ground}", "--bare")
        core.send("state", mode="idle")
        d.pump(1.5)
        shot(f"{ground}-bead", bead[0] / scale - 40, bead[1] / scale - 34, 80, 80)
        core.send("state", mode="acting")
        core.send("cursor", x=200, y=500, act="move")
        d.pump(1.2)
        shot(f"{ground}-out", 160, 470, 80, 80)
        for name, to in (("far", (1000, 300)), ("near", (1060, 330)), ("back", (240, 420))):
            frames = []
            d.watchers.append(frames.append)
            core.send("cursor", x=to[0], y=to[1], act="move")
            d.pump(0.9)
            d.watchers.clear()
            for i, frame in enumerate(frames[:40]):
                d.frame = frame
                shot(f"{ground}-{name}-{i:02}", 180, 240, 920, 320)
        core.send("cursor", x=600, y=400, act="click")
        d.pump(0.45)
        shot(f"{ground}-click", 540, 340, 120, 120)
        d.pump(1)


def small(stage):
    d, core = stage.d, stage.core
    long = "Open the settings, then find every place where notifications can be turned off and list them for me. " * 9
    stage.backdrop("--busy")
    core.send("widget", id="w", title="A widget wider than the space there is for it, with a long title", w=900, html=WIDGET)
    d.pump(0.5)
    core.send("say", text=long + "\n\n- one very-long-unbroken-" + "x" * 120, tone="warn")
    d.pump(4.0)
    d.shot(os.path.join(SHOTS, "small.png"))


def main():
    os.makedirs(SHOTS, exist_ok=True)
    time.sleep(1.0)
    stage = Stage()
    try:
        {"bead": bead, "glass": glass, "cursor": cursor, "ink": ink, "real": real, "small": small}[WHAT](stage)
    finally:
        stage.close()


if __name__ == "__main__":
    main()
