#!/usr/bin/python3
"""Do an answer's box and its words come, grow and end together? Filmed on a screen like the user's, with real glass:

  SCALE=1.25 SIZE=1920x1080 scripts/headless.sh python3 ui/tests/together.py [--rounds N] [--shots DIR]

In every picture: how far the box reaches, and how far the letters in it. The words arrive as an AI writes them.
"""
import os
import statistics
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from desktop import Desktop  # noqa: E402
from fake_core import FakeCore  # noqa: E402

X, Y, WIDE = 300, 300, 440
PIECES = ["Both ", "files are ", "gone from ", "the chat, for ", "her too, and ", "nothing else ", "was touched."]
SHOTS = sys.argv[sys.argv.index("--shots") + 1] if "--shots" in sys.argv else None
ROUNDS = int(sys.argv[sys.argv.index("--rounds") + 1]) if "--rounds" in sys.argv else 4


def main():
    d = Desktop()
    d.hide_overview()
    k = d.frame[1] / 1536 if d.frame[1] == 1920 else 1
    behind = subprocess.Popen([sys.executable, os.path.join(HERE, "backdrop.py"), "--bare"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    core, host = FakeCore(), None
    try:
        host = core.start_host("--exit-with-core", stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
        assert host.stdout.readline().startswith("ready")
        d.pump(2.5)
        left, right = int((X - 20) * k), int((X + WIDE + 60) * k)

        def reach(frame, was):
            """In the text's first line, from the left edge of the box: how far the box goes, its dark ground, and the letters."""
            _, wide, _, data = frame

            def row(y):
                at = (int(y * k) * wide + left) * 4
                return data[at:at + (right - left) * 4], was[3][at:at + (right - left) * 4]
            now, then = row(Y + 6)
            box = max((i for i in range(0, len(now), 4) if sum(abs(now[i + c] - then[i + c]) for c in range(3)) > 60), default=0)
            if box < 35 * 4 * k:
                return [0, 0, 0]
            ground = i = int(40 * k) * 4
            while i < box and max(now[i:i + 3]) < 130:
                ground = i = i + 4
            ink = 0
            for y in range(Y + 16, Y + 30, 2):
                now, _ = row(y)
                ink = max(ink, max((i for i in range(int(35 * k) * 4, ground, 4) if min(now[i:i + 3]) > 170 and max(now[i:i + 3]) - min(now[i:i + 3]) < 24), default=0))
            return [max(0, round(v / 4 / k) - 20) if v > 35 * 4 * k else 0 for v in (box, ground, ink)]

        def film(say, seconds):
            was, seen = d.frame, []
            watch = seen.append
            d.watchers.append(watch)
            t0 = time.monotonic()
            say()
            d.pump(seconds)
            d.watchers.remove(watch)
            return [(round((f[0] - t0) * 1000), *reach(f, was)) for f in seen], seen

        def written(gap):
            def say():
                for i, p in enumerate(PIECES):
                    core.send("say_delta", text=p, start=i == 0, n=7, at=[X, Y, WIDE])
                    d.pump(gap)
                core.send("say", text="".join(PIECES), n=7, at=[X, Y, WIDE], tone="done")
            return say

        kinds = {"in pieces": written(0.05), "slowly": written(0.25), "all at once": lambda: core.send("say", text="".join(PIECES), n=7, at=[X, Y, WIDE], tone="done")}
        wrong = []
        for name, say in kinds.items():
            first, over, last = [], [], []
            for n in range(ROUNDS):
                got, seen = film(say, 2.4)
                box, ink = next((t for t, b, _, _ in got if b), None), next((t for t, _, _, i in got if i), None)
                assert box is not None and ink is not None, f"{name}: nothing seen: {got[:40]}"
                first.append(ink - box)
                end = max(i for _, _, _, i in got)
                last.append(next(t for t, _, _, i in got if i >= end - 1))
                # Only until then: afterwards the dot flies off across the line that is looked at.
                over.append(max(b - g for t, b, g, _ in got if b and t < last[-1]))
                if SHOTS and n == 0:
                    print("   ", [g for g, h in zip(got, [None] + got) if h is None or g[1:] != h[1:]][:60])
                    keep = d.frame
                    for g, d.frame in list(zip(got, seen))[:90]:
                        if g[1]:
                            d.shot(f"{SHOTS}/{name.replace(' ', '_')}_{g[0]:04}.png", (left, int((Y - 20) * k), right - left, int(100 * k)))
                    d.frame = keep
                core.send("erase", id="say")
                d.pump(0.9)
            print(f"{name:12} first letter {statistics.median(first):.0f} ms after the box {first}; the box is up to {statistics.median(over):.0f} px ahead of the words {over}; "
                  f"the last letter after {statistics.median(last):.0f} ms {last}", flush=True)
            if max(first) > 120 or statistics.median(over) > 24:
                wrong.append(f"{name}: the box is there before its words")
        assert not wrong, wrong
    finally:
        behind.terminate()
        core.close()
        if host:
            try:
                host.wait(3)
            except subprocess.TimeoutExpired:
                host.kill()


if __name__ == "__main__":
    main()
