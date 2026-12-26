#!/usr/bin/python3
"""Every font the model is told of (core/src/prompt.rs) is the one drawn, by draw() and by say(), checked on the pixels of the real host:

  scripts/headless.sh python3 ui/tests/fonts.py
"""
import os
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from desktop import Logical  # noqa: E402
from fake_core import FakeCore  # noqa: E402

SAMPLE = "Grumpy wizards 0123"
NONE = "no font of this name"  # falls back to our own, Adwaita Sans
# Our own look, and what the system puts in the place of a family it can't draw: a font asked for must look like neither.
OURS = {"Adwaita Sans", "Noto Sans", "Open Sans"}  # (Open Sans is the design Noto Sans was made from)


def families():
    out = subprocess.run(["fc-list", "-f", "%{family[0]}\t%{fontformat}\n", ":lang=en"], capture_output=True, text=True, check=True).stdout
    names = {family.strip() for family, kind in (line.split("\t") for line in out.splitlines()) if kind != "Type 1"}
    return sorted(n for n in names if n and not n.startswith((".", "Noto Sans ", "Noto Serif ")))[:60]


def main():
    time.sleep(2.0)
    d = Logical()
    d.hide_overview()
    app = subprocess.Popen([sys.executable, os.path.join(HERE, "backdrop.py"), "--light"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    core, host = FakeCore(), None
    try:
        d.pump(2.0)
        host = core.start_host("--exit-with-core")
        assert core.connected.wait(15), "the host never connected"
        d.pump(1.5)
        names = families() + ["serif", "mono", "hand", "round"]
        cells = [(40 + 440 * (i % 3), 120 + 40 * (i // 3), 420, 38) for i in range(len(names))]

        def crop(box):
            x, y, w, h = box
            return [d.pixel(i, j) for j in range(y, y + h) for i in range(x, x + w)]

        def inked(a, b):
            return sum(max(abs(i - j) for i, j in zip(p, q)) > 90 for p, q in zip(a, b))

        def still(boxes, ok=lambda got: True):
            """What these places show once it has stopped changing: how long that takes depends on how busy the computer is."""
            got = [None]

            def settled():
                d.pump(0.6)
                before, got[0] = got[0], [crop(b) for b in boxes]
                return got[0] == before and ok(got[0])

            d.wait(settled, 60, "not all of the sample was drawn")
            return got[0]

        def drawn(font_of):
            core.send("erase")
            blank = still(cells)
            core.send("draw", id="f", shapes=[{"k": "text", "text": SAMPLE, "font": font_of(n), "size": 24, "color": "black", "x": c[0], "y": c[1]} for n, c in zip(names, cells)])
            return blank, still(cells, lambda got: all(inked(a, b) > 200 for a, b in zip(blank, got)))

        _, ours = drawn(lambda _: NONE)
        _, instead = drawn(lambda _: "Noto Sans")
        _, asked = drawn(lambda n: n)
        d.shot(os.path.join(HERE, "shots", "fonts-draw.png"))
        same = [n for n, a, b, c in zip(names, ours, instead, asked) if n not in OURS and min(inked(a, c), inked(b, c)) < 40]
        assert not same, f"draw() wrote these in our own font instead: {same}"
        core.send("erase")

        def said(font, n):
            box = [(300, 300, 420, 50)]
            blank = still(box)[0]
            core.drain()
            core.send("say", text=SAMPLE, tone="done", font=font, at=[300, 300, 500], plain=True, dark=False, now=True, n=n)
            core.expect("note", 20)
            got = still(box, lambda got: inked(blank, got[0]) > 200)[0]
            core.send("erase")
            return got

        ours, instead = said(NONE, 1), said("Noto Sans", 2)
        same = []
        for i, n in enumerate(names):
            got = said(n, i + 3)
            if n not in OURS and min(inked(ours, got), inked(instead, got)) < 40:
                same.append(n)
        assert not same, f"say() wrote these in our own font instead: {same}"
        assert inked(said("Adwaita Sans", 100), said("Noto Sans", 101)) > 200, "say() draws the two we may be written in alike"
        print(f"{len(names)} fonts drawn as asked, by draw() and say()")
    finally:
        for p in (host, app):
            if p:
                p.terminate()
        core.close()


if __name__ == "__main__":
    main()
