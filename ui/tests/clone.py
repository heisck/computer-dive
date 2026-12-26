#!/usr/bin/python3
"""The panel for one's own voice in the real host: what it sends, how it looks, and that it leaves nothing behind. Shots go to ui/tests/shots/.
  scripts/headless.sh python3 ui/tests/clone.py"""
import os
import time

from desktop import Logical
from gallery import SHOTS, Stage

READ = "The sky was clear this morning, so I walked along the river and thought about the days ahead."


def main():
    os.makedirs(SHOTS, exist_ok=True)
    s = Stage(Logical)
    show = lambda state, **more: s.core.send("clone", state=state, text=READ, **{"have": False, "why": "", **more})

    def press(key, does, name):
        s.core.drain()
        s.click(key)
        assert s.core.expect("clone") == {"t": "clone", "do": does}, name
        print("ok", name)

    def shot(name):
        s.d.pump(0.5)
        s.d.shot(f"{SHOTS}/clone-{name}.png", (middle - 200, 20, 400, 330))

    before = None
    try:
        middle = s.d.frame[1] / s.d.k / 2
        before = s.d.pixel(middle, 250)
        for theme in ("prefer-light", "prefer-dark"):
            s.theme(theme)
            tone = theme[7:]
            bare, at = s.d.pixel(middle - 10, 95), time.monotonic()
            show("ready")
            s.d.wait(lambda: s.d.pixel(middle - 10, 95) != bare, 3, "the panel never showed")
            print(f"ok it shows after {(time.monotonic() - at) * 1000:.0f} ms")
            shot(f"ready-{tone}")
            press("clone-rec", "record", "record")
            show("recording")
            s.core.send("clone_level", v=0.6)
            shot(f"recording-{tone}")
            press("clone-rec", "stop", "done reading")
            show("ready", why="That was too short. Read all of it.")
            shot(f"wrong-{tone}")
            show("recorded", have=True)
            shot(f"recorded-{tone}")
            press("clone-listen", "play", "listen")
            press("clone-use", "use", "use it")
            press("clone-delete", "delete", "delete it")
            show("making")
            shot(f"making-{tone}")
            show("done", have=True)
            shot(f"done-{tone}")
            press("clone-close", "close", "close")
            s.core.send("clone", state="")
            s.d.pump(0.6)
        s.theme("prefer-light")
        s.d.wait(lambda: s.d.pixel(middle, 250) == before, 3, "the panel left something on the screen")
        print("ok nothing is left behind")
    finally:
        s.close()


if __name__ == "__main__":
    main()
