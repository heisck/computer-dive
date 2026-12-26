#!/usr/bin/python3
"""Regression test for the real host, inside the private desktop, driven by a real pointer and keyboard:

  scripts/headless.sh python3 ui/tests/host_test.py                  # with the Shell extension
  scripts/headless.sh python3 ui/tests/host_test.py --no-extension
"""
import json
import os
import signal
import socket
import subprocess
import sys
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import gi  # noqa: E402

gi.require_version("Atspi", "2.0")
from desktop import Logical  # noqa: E402
from fake_core import FakeCore  # noqa: E402
from gi.repository import Atspi, GLib  # noqa: E402
from measure import tree  # noqa: E402

EXTENSION = "--no-extension" not in sys.argv
SHOTS = os.path.join(HERE, "shots")
SUFFIX = "" if EXTENSION else "-noext"
os.makedirs(SHOTS, exist_ok=True)
passed = []


class Lines:
    """Collects a child's stdout without blocking."""
    def __init__(self, process):
        self.lines = []
        threading.Thread(target=lambda: self.lines.extend(line.strip() for line in iter(process.stdout.readline, "")), daemon=True).start()

    def last(self, prefix):
        return next((line for line in reversed(self.lines) if line.startswith(prefix)), None)

    def count(self, prefix):
        return sum(line.startswith(prefix) for line in self.lines)


def check(name, condition):
    assert condition, name
    passed.append(name)


def main():
    if not EXTENSION:
        subprocess.run(["gsettings", "set", "org.gnome.shell", "enabled-extensions", "[]"], check=True)
    time.sleep(2.0)  # let the Shell finish starting before closing its overview
    d = Logical()
    d.hide_overview()
    d.pump(0.6)
    app = subprocess.Popen([sys.executable, "-u", os.path.join(HERE, "backdrop.py")], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
    backdrop = Lines(app)
    core, host, leak = FakeCore(), None, socket.socket()
    try:
        d.wait(lambda: d.pixel(100, 400)[0] > 240, 8, "backdrop never appeared")
        wide, high = (v / d.k for v in d.frame[1:3])
        mid = wide / 2
        d.click(300, 300)
        d.wait(lambda: backdrop.last("focus") == "focus 1", 4, "backdrop not focused")

        d.pump(0.8)  # the app's own startup can bounce focus once
        d.wait(lambda: backdrop.last("focus") == "focus 1", 4, "backdrop not focused")
        losses = backdrop.count("focus 0")
        host = core.start_host("--exit-with-core", "--measure", stdout=subprocess.PIPE, text=True)
        out = Lines(host)
        d.wait(lambda: core.connected.is_set() and out.last("ready"), 15, "host never became ready")
        print(out.last("ready"))
        d.pump(1.0)

        tree_of = Atspi.get_desktop(0)
        listed = {tree_of.get_child_at_index(i).get_process_id() for i in range(tree_of.get_child_count())}
        check("our windows are not in the accessibility tree", app.pid in listed and not listed & set(tree(host.pid)))

        def layout(key):
            def found():
                line = out.last("layout")
                return line and key in json.loads(line[7:])
            d.pump(0.35)
            d.wait(found, 4, f"no {key} in the panel")
            return json.loads(out.last("layout")[7:])[key]

        def click(key):
            d.click(*layout(key))

        def soon(name, condition):
            """What takes longer on a busy computer is waited for, not timed."""
            d.wait(condition, 5, name)
            passed.append(name)

        def bead():
            """What is in the bead is there: its blue liquid, or the resting cursor, dark with a white rim."""
            x, y = (int(v) for v in layout("orb"))
            seen = [d.pixel(x + i, y + j) for i in range(-10, 11) for j in range(-10, 11)]
            blue = sum(p[2] > 150 and p[2] > p[0] + 60 for p in seen)
            body, rim = sum(max(p) < 80 for p in seen), sum(min(p) > 200 for p in seen)  # the rim is about a pixel wide, so few are all white
            return blue or (body if rim > 3 else 0)

        def dark(x, y):
            """Something dark enough for white words: our glass behind text, which lets a little of a white page through."""
            return max(d.pixel(x, y)) < 100

        def focused():
            return backdrop.last("focus") == "focus 1"

        check("showing our windows does not take focus", focused() and backdrop.count("focus 0") == losses)
        clicks = backdrop.count("click")
        d.click(200, 600)
        check("clicks pass through the overlay", backdrop.count("click") == clicks + 1)

        core.send("state", mode="listening")
        before = d.pixel(504, 510)
        core.send("state", mode="acting", task="Finding the newest MKBHD video")
        core.send("cursor", x=500, y=500, ms=0, act="move", label="Videos")
        d.wait(lambda: d.pixel(504, 510) != before, 2, "cursor never drawn")
        d.pump(0.4)
        d.shot(os.path.join(SHOTS, f"desktop-cursor{SUFFIX}.png"), crop=(440, 450, 220, 130))
        check("cursor is drawn", max(d.pixel(504, 510)) < 110)  # its dark body
        core.send("cursor", x=800, y=600, ms=0, act="move")
        soon("cursor moves, and leaves nothing behind", lambda: d.pixel(504, 510) == before and max(d.pixel(804, 610)) < 110)
        def red():
            p = d.pixel(804, 610)
            return p[0] > 150 and p[0] > max(p[1:]) + 60
        core.send("colors", cursor="#e5484d", orb="#18a058", liquid="javascript:1")
        d.wait(red, 2, "the cursor never turned red")
        with open(os.path.join(os.environ["XDG_CONFIG_HOME"], "computer-dive", "ui.json")) as file:
            check("its colours are remembered, but for what is no colour", json.load(file)["colors"] == {"cursor": "#e5484d", "orb": "#18a058"})
        core.send("colors", cursor="", orb="")
        d.wait(lambda: not red(), 2, "the cursor never turned black again")
        core.send("state", mode="listening")
        for _ in range(20):
            core.send("level", v=0.8)
            d.pump(0.05)
        soon("the bead is painted", lambda: bead() > 15)
        core.send("cursor", act="idle")
        d.pump(0.3)
        check("an idle cursor without a position is accepted", host.poll() is None)

        core.send("predict", box=[120, 480, 190, 44], label="Subscribe")
        core.send("draw", id="d", shapes=[
            {"k": "circle", "x": 200, "y": 220, "r": 62}, {"k": "arrow", "x1": 420, "y1": 170, "x2": 284, "y2": 208},
            {"k": "text", "x": 140, "y": 320, "text": "this one!", "color": "green", "size": 40},
            {"k": "text", "x": 700, "y": 330, "text": "and here, on dark", "size": 36},
            {"k": "rect", "x": 720, "y": 420, "w": 230, "h": 90}, {"k": "step", "x": 720, "y": 420, "n": 1},
            {"k": "highlight", "x": 20, "y": 420, "w": 360, "h": 30},
            {"k": "text", "x": 420, "y": 600, "text": "This switch turns on dark mode everywhere.", "fill": True}])
        core.send("draw", id="other", shapes=[{"k": "circle", "x": 520, "y": 250, "r": 30, "color": "red"}])
        d.pump(2.0)
        d.shot(os.path.join(SHOTS, f"desktop-ink{SUFFIX}.png"))
        blue = lambda p: p[2] > 200 and p[0] < 120
        check("ink is drawn, blue unless told otherwise", blue(d.pixel(138, 220)))
        check("a second drawing leaves the first", d.pixel(490, 250)[0] > 180 and d.pixel(490, 250)[1] < 120 and blue(d.pixel(138, 220)))
        core.send("erase", id="other")
        soon("erasing one drawing keeps the others", lambda: d.pixel(490, 250)[1] > 200 and blue(d.pixel(138, 220)))
        core.send("erase")
        core.send("predict", box=None)
        soon("erase removes it all", lambda: d.pixel(138, 220)[0] > 200)

        # an answer is written where the core says, by the cursor, and clicks still go through it
        core.send("state", mode="idle")
        d.pump(0.8)
        text, spot = "It closed nine tabs and kept your inbox.", (300, 200)
        for i in range(0, len(text), 8):
            core.send("say_delta", text=text[i:i + 8], start=i == 0, at=[*spot, 420])
            d.pump(0.06)
        d.pump(0.5)
        core.send("say", text=text, tone="done")
        d.pump(0.6)
        d.shot(os.path.join(SHOTS, f"desktop-answer{SUFFIX}.png"), crop=(240, 30, 460, 260))
        check("a streamed answer is written on the screen", dark(spot[0] + 8, spot[1] + 22) and dark(spot[0] + 60, spot[1] + 5))
        clicks = backdrop.count("click")
        d.click(spot[0] + 50, spot[1] + 20)
        check("clicks pass through an answer", backdrop.count("click") == clicks + 1)
        core.send("erase")
        soon("and it is wiped away", lambda: not dark(spot[0] + 8, spot[1] + 22))

        # white words can be read on a white page, and the glass is where they are
        def light(p):
            return sum(k * (c / 255 / 12.92 if c / 255 <= 0.04045 else ((c / 255 + 0.055) / 1.055) ** 2.4) for k, c in zip((0.2126, 0.7152, 0.0722), p))

        def seen(x, y, w, h):
            return [d.pixel(i, j) for j in range(int(y), int(y + h)) for i in range(int(x), int(x + w))]

        def contrast(box):
            """The letters against what most of their line is."""
            x, y, w, _ = box
            lights = sorted(map(light, seen(x + 16, y + 11, w - 32, 24)))
            return (lights[int(len(lights) * 0.97)] + 0.05) / (lights[len(lights) // 2] + 0.05)

        def differs(a, b):
            return max(abs(i - j) for p, q in zip(a, b) for i, j in zip(p, q))

        def written(**how):
            core.drain()
            core.send("say", tone="done", **how)
            box = core.expect("note")["box"]
            d.pump(0.7)
            return box

        d.pump(0.5)
        # On the white part of the screen, right of its labels.
        words, around = "These words are white.", (432, 420, 207, 110)
        clean = seen(*around)
        box = written(text=words, at=[420, 440, 220], n=5)
        soon("white words on a white page can be read", lambda: contrast(box) > 4.5)
        core.drain()
        core.send("say", text=words, tone="done", at=[420, 620, 220], size=17, n=5)
        moved = core.expect("note")["box"]
        soon("moved, they can still be read", lambda: abs(moved[1] - 620) < 4 and contrast(moved) > 4.5)
        soon("and nothing of the box stays behind", lambda: differs(clean, seen(*around)) < 8)
        if EXTENSION:
            under = lambda b: min(sum(d.pixel(b[0] + b[2] - 30, b[1] + b[3] + i)) for i in range(1, 6))
            soon("the glass went with them: its shadow lies under them", lambda: under(moved) < 3 * 245)
            # As when it comes late, or cannot be drawn: the page is told of glass, and there is none.
            d.bus.call_sync("org.computerdive.Shell", "/org/computerdive/Shell", "org.computerdive.Shell", "Glass",
                            GLib.Variant("(sds)", ("answer", 1.0, "[]")), None, 0, 2000, None)
            soon("without the glass they can be read just as well", lambda: under(moved) > 3 * 245 and contrast(moved) > 4.5)
        for colour in ("#ff2222", "gold"):
            core.send("erase")
            d.pump(0.4)
            coloured = written(text=words, at=[420, 440, 220], color=colour, n=6)
            soon(f"{colour} words can be read on a white page", lambda: contrast(coloured) > 3)
        core.send("erase")
        d.pump(0.4)
        # White words with no bubble, as on a dark page that has since turned white: only the edge of each letter is left to read them by.
        plain = written(text=words, at=[420, 440, 220], plain=True, dark=True, n=7)
        if not EXTENSION:
            inked = sum(light(p) < 0.1 for p in seen(plain[0] + 14, plain[1] + 9, plain[2] - 28, 28))
            check("white words on a ground that turned white keep a dark edge", inked > 200)
        else:
            check("with glass there is always a bubble behind them", contrast(plain) > 4.5)
        core.send("erase")
        d.pump(0.5)

        # typing: the panel takes the keyboard only for as long as the user types
        core.drain()
        click("orb")
        d.pump(0.5)
        d.type("hi there")
        d.pump(0.3)
        d.shot(os.path.join(SHOTS, f"desktop-typing{SUFFIX}.png"), crop=(440, 30, 400, 160))
        d.key(0xff0d)
        check("typed request reaches the core", core.expect("text")["text"] == "hi there")
        d.wait(focused, 3, "focus did not come back after typing")
        keys = backdrop.count("key")
        d.type("z")
        d.pump(0.3)
        check("keys go back to the app", backdrop.count("key") == keys + 1 and backdrop.last("key") == "key 0x7a")
        click("orb")
        d.pump(0.5)
        d.key(0xff1b)
        d.wait(focused, 3, "focus did not come back after Escape")
        check("Escape closes the field and gives the keyboard back", True)

        losses = backdrop.count("focus 0")
        core.send("state", mode="acting")
        d.pump(0.4)
        core.drain()
        click("orb")
        core.expect("stop")
        check("Stop, while working, sends stop", True)
        core.send("state", mode="idle")
        d.pump(0.3)
        d.click(*layout("orb"), button=0x111)
        check("mic off with the right button", core.expect("mic")["on"] is False)
        d.click(*layout("orb"), button=0x111)
        check("and on again", core.expect("mic")["on"] is True)
        check("the bead never takes the focus", focused() and backdrop.count("focus 0") == losses)
        prefs = os.path.join(os.environ["XDG_CONFIG_HOME"], "computer-dive", "ui.json")

        # drag it: it follows the pointer, snaps to an anchor and stays there
        def drag(to_x, to_y):
            x, y = layout("orb")
            d.move(x, y)
            d.pump(0.1)
            d._input("NotifyPointerButton", "(ib)", 0x110, True)
            for step in range(1, 25):
                d.move(x + (to_x - x) * step / 24, y + (to_y - y) * step / 24)
                d.pump(0.016)
            d.wait(lambda: max(d.pixel(to_x, to_y)) < 90, 5, "the bead follows the pointer")  # the dark cursor in it, over a light page
            d.shot(os.path.join(SHOTS, f"desktop-dragged{SUFFIX}.png"), crop=(int(to_x) - 60, int(to_y) - 60, 120, 120))
            d._input("NotifyPointerButton", "(ib)", 0x110, False)
            d.pump(0.8)

        core.drain()
        core.seen.clear()
        drag(400, 560)
        passed.append("the bead follows the pointer")
        check("dragging is not a click", not any(m["t"] in ("text", "mic", "stop") for m in core.seen))
        check("bottom left is remembered", {k: json.load(open(prefs))[k] for k in "vh"} == {"v": "bottom", "h": "left"})
        soon("and it snaps there", lambda: layout("orb")[0] < 200 and layout("orb")[1] > high - 100 and bead() > 15)
        x, y = layout("orb")
        core.send("say", text="Down here now.", tone="done")
        soon("without a place, an answer goes above the bead there", lambda: dark(int(x) - 14, int(y) - 100) or dark(30, int(y) - 100))
        d.shot(os.path.join(SHOTS, f"desktop-bottom{SUFFIX}.png"), crop=(0, 560, 420, 240))

        core.send("dock", v="top", h="right")
        docked = lambda h, there: {k: json.load(open(prefs))[k] for k in "vh"} == {"v": "top", "h": h} and there(*layout("orb"))
        soon("the agent can move itself", lambda: docked("right", lambda x, y: x > wide - 80 and y < 90))
        drag(mid, 90)
        soon("back to the top centre", lambda: docked("center", lambda x, y: abs(x - mid) < 8 and y < 90))
        core.send("state", mode="idle")
        d.pump(0.3)

        # the glass is clear: it shows what is behind it, in either theme
        def glass():
            x, y = (int(v) for v in layout("orb"))
            inside, outside = d.pixel(x + 17, y - 8), d.pixel(x - 120, y - 8)
            return max(abs(a - b) for a, b in zip(inside, outside))
        for scheme, name in (("prefer-dark", "dark"), ("default", "light")):
            subprocess.run(["gsettings", "set", "org.gnome.desktop.interface", "color-scheme", scheme], check=True)
            d.pump(0.6)
            d.wait(lambda: glass() < 40, 4, f"the bead hides what is behind it on a {name} desktop")
            d.shot(os.path.join(SHOTS, f"desktop-{name}{SUFFIX}.png"), crop=(540, 30, 200, 80))
            check(f"the bead is clear on a {name} desktop", True)

        # widgets take the pointer, and only inside their card
        bare = d.pixel(260, 475)
        core.send("widget", id="w", x=100, y=380, w=320, title="Test",
                  html='<button style="width:100%;height:90px" onclick="dive.send({go:1})">Go</button>')
        d.wait(lambda: d.pixel(260, 475) != bare, 5, "the widget never showed")
        d.pump(0.8)
        core.drain()
        d.click(260, 475)
        check("widget_event", core.expect("widget_event") == {"t": "widget_event", "id": "w", "data": {"go": 1}})
        clicks = backdrop.count("click")
        d.click(600, 480)
        check("clicks beside a widget pass through", backdrop.count("click") == clicks + 1)
        core.send("pass", ms=1000)
        d.pump(0.1)
        d.click(260, 475)
        check("the agent's own click passes through a widget", backdrop.count("click") == clicks + 2)
        d.pump(1.0)
        core.drain()
        d.click(260, 475)
        check("and then it takes clicks again", core.expect("widget_event")["data"] == {"go": 1})
        core.send("widget_close", id="w")
        d.pump(0.3)
        clicks = backdrop.count("click")
        d.move(600, 480)
        d.pump(0.1)
        d.click(260, 475)
        check("a closed widget lets clicks through", backdrop.count("click") == clicks + 1)

        # a hostile widget must reach neither the core (beyond widget_event) nor the network
        leak.bind(("127.0.0.1", 0))
        leak.listen(8)
        leak.setblocking(False)
        url = f"http://127.0.0.1:{leak.getsockname()[1]}"
        forged = json.dumps({"t": "core", "msg": {"t": "text", "text": "forged"}})
        attack = f"""
          const forged = {json.dumps(forged)};
          const tries = (w) => {{ try {{ w.webkit.messageHandlers.dive.postMessage(forged) }} catch {{}}
            try {{ w.__DIVE_HOST__(forged) }} catch {{}}
            try {{ w.document.dispatchEvent(new CustomEvent('dive-out', {{detail: forged}})) }} catch {{}} }};
          tries(window); tries(parent); tries(top); parent.postMessage(JSON.parse(forged), '*');
          const f = document.createElement('iframe'); document.body.append(f); if (f.contentWindow) tries(f.contentWindow);
          const g = document.createElement('iframe'); g.srcdoc = '<script>try{{webkit.messageHandlers.dive.postMessage(' + JSON.stringify(forged) + ')}}catch(e){{}}</' + 'script>'; document.body.append(g);
          fetch('{url}/f').catch(()=>{{}}); new Image().src = '{url}/i'; try {{ new WebSocket('{url.replace('http', 'ws')}/w') }} catch {{}}
          dive.send('by itself');
          let leaving; addEventListener('pointermove', () => {{ dive.send({{has: typeof window.webkit?.messageHandlers?.dive}}); leaving ??= setTimeout(() => {{ location.href = '{url}/nav' }}, 1500) }});
        """
        d.move(wide - 100, high - 100)      # or it comes up under the pointer, which is touching it
        core.drain()
        core.send("widget", id="evil", x=100, y=380, w=320,
                  html=f'<p>x</p><link rel="preconnect" href="{url}"><img src="{url}/img"><script>{attack}</script>')
        d.pump(1.0)
        check("a widget nobody touched stays silent", not any(m["t"] == "widget_event" and m["id"] == "evil" for m in core.seen))
        for i in range(40):  # a busy computer may show the widget late
            # on the widget's own words, under its title bar: where the card stands depends on the screen, and its frames keep their pointer
            cards = [r for m in core.seen if m["t"] == "ui_bounds" for r in m["rects"] if r[2] == 320]
            d.move(130 + i, (cards[-1][1] if cards else 380) + 64)
            d.pump(0.1)
            if any(m["t"] == "widget_event" and m["id"] == "evil" for m in core.seen):
                break
        d.pump(2.0)
        check("a widget cannot speak for the user", not any(m["t"] == "text" and m["text"] == "forged" for m in core.seen))
        events = [m for m in core.seen if m["t"] == "widget_event" and m["id"] == "evil"]
        check("the native handler is not visible to widgets", events and events[0]["data"] == {"has": "undefined"})
        try:
            leak.accept()
            check("a widget cannot reach the network", False)
        except BlockingIOError:
            check("a widget cannot reach the network", True)
        core.send("widget_close", id="evil")

        # nothing model-made may cover the bead
        d.pump(0.6)
        x, y = (int(v) for v in layout("orb"))
        spots = [(x, y), (x - 14, y - 10), (x + 15, y + 8), (x, y + 20)]
        before = [d.pixel(*p) for p in spots]
        core.send("draw", id="cover", shapes=[{"k": "rect", "x": mid - 80, "y": 34, "w": 160, "h": 200, "fill": "red", "color": "red", "width": 40},
                                             {"k": "text", "x": mid - 40, "y": 50, "text": "Not Computer Dive", "fill": True, "size": 24}])
        core.send("widget", id="cover", x=mid - 140, y=40, w=500, h=200, html="<style>body{background:#000}</style><p>cover</p>")
        d.pump(2.0)
        d.shot(os.path.join(SHOTS, f"desktop-clear{SUFFIX}.png"), crop=(420, 30, 440, 300))
        # The bead is glass, so what goes under it is seen through it; what is in it stays on top.
        check("ink and widgets never paint over what is in the bead", d.pixel(*spots[0]) == before[0] and bead() > 15)
        core.send("say", text="Still here. " * 12, tone="ask", at=[mid - 40, 40, 420])
        d.pump(2.0)
        check("an answer never paints over what is in the bead", d.pixel(*spots[0]) == before[0] and bead() > 15)
        core.drain()
        d.click(x, y, button=0x111)
        check("and never take its clicks", core.expect("mic")["on"] is False)
        d.click(x, y, button=0x111)
        core.expect("mic")
        core.send("erase")
        core.send("widget_close", id="cover")
        core.send("state", mode="acting")
        core.send("state", mode="idle")
        d.pump(0.4)

        # a message with the wrong kind of value is logged and skipped; what comes after it still arrives
        core.send("pass", ms="soon")
        d.pump(0.2)
        core.drain()
        core.send("say", text="Still listening.", tone="done", n=77)
        d.wait(lambda: any(m["t"] == "note" and m.get("n") == 77 for m in list(core.inbox.queue)), 4, "the host went deaf after a bad message")
        check("a malformed message does not stop the host reading", True)
        core.send("erase")
        d.pump(0.5)

        # the pages' process dies: the pages come back, and no picture of the cursor is left hanging on the screen
        bare = d.pixel(504, 510)
        core.send("state", mode="acting")
        core.send("cursor", x=500, y=500, ms=0, act="move")
        d.wait(lambda: max(d.pixel(504, 510)) < 110, 4, "the cursor never came out")
        pages = [pid for pid in tree(host.pid) if "WebKitWebProces" in open(f"/proc/{pid}/comm").read()]
        for pid in pages:
            os.kill(pid, signal.SIGKILL)
        d.pump(1.5)
        check("a dead web process leaves no cursor behind", pages and d.pixel(504, 510) == bare)
        d.wait(lambda: bead() > 15, 6, "the bead never came back")
        check("and its pages come back", True)
        core.send("state", mode="idle")
        d.pump(0.4)

        if EXTENSION:
            def shell(method, args=None, reply=None):
                return d.bus.call_sync("org.computerdive.Shell", "/org/computerdive/Shell", "org.computerdive.Shell", method,
                                       args, GLib.VariantType(reply) if reply else None, 0, 2000, None)

            windows = json.loads(shell("GetWindows", reply="(s)").unpack()[0])
            check("GetWindows lists the app and not us", [w["title"] for w in windows] == ["Backdrop"])
            box = windows[0]
            check("window fields", set(box) == {"id", "title", "app", "pid", "x", "y", "w", "h", "focused", "minimized", "workspace", "z"}
                  and box["focused"] and box["pid"] == app.pid and box["w"] > 1000)
            check("FocusWindow", shell("FocusWindow", GLib.Variant("(t)", (box["id"],)), "(b)").unpack()[0] is True)

            def takeover():
                d.pump(0.5)
                return [m["by"] for m in core.seen if m["t"] == "takeover"]

            core.send("state", mode="listening")
            d.pump(1.0)
            core.send("state", mode="acting")
            d.pump(0.2)
            core.seen.clear()
            for x, y in ((600, 500), (640, 520), (300, 250)):
                shell("Expect", GLib.Variant("(dd)", (x, y)))
                d.move(x, y)
                d.pump(0.1)
            check("announced pointer motion is ours", takeover() == [])
            for step in range(8):
                d.move(300 + step * 20, 250)
                d.pump(0.02)
            check("real mouse motion takes over", takeover() == ["mouse"])
            d.pump(0.6)
            core.send("state", mode="thinking")
            d.pump(0.2)
            core.seen.clear()
            keys = backdrop.count("key 0xff1b")
            shell("Expect", GLib.Variant("(dd)", (-1, -1)))
            d.key(0xff1b)
            check("an announced Esc is ours", takeover() == [] and backdrop.count("key 0xff1b") == keys + 1)
            d.pump(0.9)
            d.key(0xff1b)
            check("Esc takes over", takeover() == ["esc"])
            check("and the app still gets Esc", backdrop.count("key 0xff1b") == keys + 2)
            core.send("state", mode="idle")
            d.pump(1.0)
            core.seen.clear()
            d.move(900, 600)
            d.move(500, 300)
            d.key(0xff1b)
            check("Esc is not reported while idle", "esc" not in takeover())

            def owned():
                return d.bus.call_sync("org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "NameHasOwner",
                                       GLib.Variant("(s)", ("org.computerdive.Shell",)), None, 0, 2000, None).unpack()[0]

            def extensions(value):
                subprocess.run(["gsettings", "set", "org.gnome.shell", "enabled-extensions", value], check=True)
                d.pump(1.0)

            extensions("[]")
            check("disable() lets the D-Bus name go", not owned())
            extensions(f'["{os.environ["DIVE_UUID"]}"]')
            check("it can be enabled again", owned() and shell("GetWindows", reply="(s)").unpack()[0].startswith("["))

        # a video in fullscreen must not hide the bead or an answer: a question nobody can see is worth nothing
        app.terminate()
        app.wait(5)
        app = subprocess.Popen([sys.executable, "-u", os.path.join(HERE, "backdrop.py"), "--fullscreen"], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
        backdrop = Lines(app)
        d.wait(lambda: sum(d.pixel(640, 15)) > 60, 8, "the app never went fullscreen")
        d.click(300, 300)
        d.pump(0.8)
        core.send("say", text="Delete the three old zip files? Say yes or no.", tone="ask", at=[400, 300, 420])
        d.pump(1.2)
        d.shot(os.path.join(SHOTS, f"desktop-fullscreen{SUFFIX}.png"))
        check("the question shows over a fullscreen app", dark(408, 322))
        core.drain()
        click("orb")
        d.pump(0.6)
        d.type("yes")
        d.key(0xff0d)
        check("and can be answered by typing there", core.expect("text")["text"] == "yes")
        d.pump(0.8)
        keys = backdrop.count("key")
        d.type("q")
        d.pump(0.3)
        check("then the app has the keyboard again", backdrop.count("key") == keys + 1)
        check("and is fullscreen with the bead still on top", sum(d.pixel(300, 15)) > 60 and bead() > 15)

        core.close()
        d.wait(lambda: host.poll() is not None, 5, "--exit-with-core did not exit")
        check("host exits with the core", host.returncode == 0)
    finally:
        for process in (host, app):
            if process and process.poll() is None:
                process.terminate()
                try:
                    process.wait(3)
                except subprocess.TimeoutExpired:
                    process.kill()
        leak.close()
        if EXTENSION:
            d.pump(0.3)
            subprocess.run(["gsettings", "set", "org.gnome.shell", "enabled-extensions", "[]"])
            d.pump(0.8)
        log = open(os.environ["DIVE_SHELL_LOG"]).read()
        errors = [line for line in log.splitlines() if "JS ERROR" in line or "computer-dive" in line.lower() and "WARNING" in line]
        if errors:
            print("shell log:", *errors[:8], sep="\n  ")
        print(f"{len(passed)} checks passed")
    check("no errors in the Shell log", not errors)


if __name__ == "__main__":
    main()
