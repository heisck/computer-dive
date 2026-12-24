#!/usr/bin/python3
"""How smoothly our own things move, and what that costs, in under a minute. On a screen like the user's:

  SCALE=1.25 SIZE=1920x1080 scripts/headless.sh python3 ui/tests/smooth.py [rest working listening flying clicking writing] [--json FILE]

--video puts a moving picture behind everything: what it costs while something moves under the bead, whose frames then count too.

Counts the pictures the compositor really puts out in which the cursor or the bead has changed, so a frame the page drew but nobody
saw doesn't count. The private screen runs at 60 Hz, so 60 is the most there can be.
"""
import json
import math
import os
import subprocess
import sys
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from desktop import Desktop  # noqa: E402
from fake_core import FakeCore  # noqa: E402
from measure import tree  # noqa: E402

TICK = os.sysconf("SC_CLK_TCK")


def cpu(pids):
    """CPU seconds so far, by the name of the process."""
    out = {}
    for pid in pids:
        try:
            with open(f"/proc/{pid}/stat") as f:
                name, rest = f.read().rsplit(")", 1)
        except OSError:
            continue
        fields = rest.split()
        name = name.split("(", 1)[1]
        out[name] = out.get(name, 0) + (int(fields[11]) + int(fields[12])) / TICK
    return out


def compositor():
    """The private desktop's own gnome-shell and Xwayland, not the user's."""
    mine, found = os.environ["XDG_RUNTIME_DIR"].encode(), []
    for pid in filter(str.isdigit, os.listdir("/proc")):
        try:
            with open(f"/proc/{pid}/comm") as f:
                name = f.read().strip()
            if name not in ("gnome-shell", "Xwayland"):
                continue
            with open(f"/proc/{pid}/environ", "rb") as f:
                if b"XDG_RUNTIME_DIR=" + mine in f.read():
                    found.append(pid)
        except OSError:
            pass
    return found


def memory(pids):
    """MB that are these processes' own, shared pages counted by their share."""
    kb = 0
    for pid in pids:
        try:
            with open(f"/proc/{pid}/smaps_rollup") as f:
                kb += sum(int(line.split()[1]) for line in f if line.startswith("Pss:"))
        except OSError:
            pass
    return round(kb / 1024, 1)


class Watch:
    """Notes when a part of the picture changed. Only the green of every other pixel is looked at, which keeps up with 60 a second."""
    def __init__(self, desktop, box):
        self.d, self.box, self.last, self.at, self.all = desktop, box, None, [], 0
        desktop.watchers.append(self.seen)

    def seen(self, frame):
        at, width, _, data = frame
        x, y, w, h = self.box
        now = b"".join(data[(row * width + x) * 4 + 1:(row * width + x + w) * 4:8] for row in range(y, y + h, 2))
        self.all += 1
        if now != self.last:
            self.at.append(at)
            self.last = now

    def end(self):
        self.d.watchers.remove(self.seen)
        return self.at


def rate(at):
    """Changed pictures a second from the first to the last change, and how long the gaps between them are."""
    gaps = sorted((b - a) * 1000 for a, b in zip(at, at[1:]))
    if not gaps:
        return {"fps": 0}
    return {"fps": round(len(gaps) * 1000 / sum(gaps), 1), "p95_ms": round(gaps[int(len(gaps) * 0.95)], 1), "worst_ms": round(gaps[-1], 1)}


def main():
    d = Desktop()
    d.hide_overview()
    d.pump(0.5)
    _, width, height, _ = d.frame
    dense = width / 1536 if width == 1920 else 1  # 125%
    core, host, out, behind = FakeCore(), None, {}, None
    wrong = []  # said at the end, so that what was measured is kept
    if "--video" in sys.argv:
        behind = subprocess.Popen([sys.executable, os.path.join(HERE, "backdrop.py"), "--video", "--bare"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        d.pump(2.0)
    try:
        host = core.start_host("--exit-with-core", "--measure", stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
        assert host.stdout.readline().startswith("ready")
        threading.Thread(target=lambda: [None for _ in iter(host.stdout.readline, "")], daemon=True).start()
        d.pump(1.5)
        shell = compositor()

        def during(name, box, seconds, step=None):
            watch, before, began = Watch(d, box), cpu(tree(host.pid) + shell), time.monotonic()
            n = 0
            while time.monotonic() - began < seconds:
                if step:
                    step(n, time.monotonic() - began)
                    n += 1
                d.pump(0.004)
            took = time.monotonic() - began
            after = cpu(tree(host.pid) + shell)
            used = {k: round((v - before.get(k, 0)) / took * 100) for k, v in after.items() if v - before.get(k, 0) > 0.005 * took}
            got = out[name] = {**rate(watch.end()), "frames": watch.all, "cpu": used, "cpu_all": sum(used.values()),
                               "host_mb": memory(tree(host.pid)), "shell_mb": memory(shell), "load": os.getloadavg()[0]}
            print(f"{name:10} {got['fps']:5} fps   95% of gaps under {got.get('p95_ms', '-')} ms, worst {got.get('worst_ms', '-')} ms   CPU {got['cpu_all']}% {used}"
                  f"   memory {got['host_mb']} + {got['shell_mb']} MB   load {got['load']:.1f}", flush=True)

        def every(gap, send):
            """Calls `send(n)` every `gap` seconds."""
            count = [0]

            def step(_n, t):
                if t >= count[0] * gap:
                    send(count[0])
                    count[0] += 1
            return step

        def once(send):
            return every(1e9, lambda _n: send())

        def mode(name, settle):
            core.send("state", mode=name)
            d.pump(settle)

        bead = [int(v) for v in (width / 2 - 34 * dense, 36 * dense, 68 * dense, 62 * dense)]
        # All below the bead, so that only the cursor counts.
        places, below = [(200, 260), (1300, 620), (260, 640), (1250, 240), (760, 430)], [0, int(130 * dense), width, height - int(140 * dense)]
        words = "Here is what I found about it, in a few plain words that take a moment to write down. "

        def rest():
            mode("idle", 1.0)
            during("rest", bead, 8)

        def working():
            mode("acting", 0.8)
            during("working", bead, 5)

        def listening():
            mode("listening", 0.6)
            during("listening", bead, 5, every(0.05, lambda n: core.send("level", v=0.45 + 0.4 * math.sin(n / 4))))

        def flying():
            mode("acting", 0.2)
            core.send("cursor", x=200, y=300, ms=0, act="move")
            d.pump(0.8)
            # Back and forth across the screen without a stop, as in a long program.
            during("flying", below, 5, every(0.3, lambda n: core.send("cursor", x=places[n % 5][0], y=places[n % 5][1], act="move")))

        def clicking():
            mode("acting", 0.2)
            during("clicking", below, 5, every(0.24, lambda n: core.send("cursor", x=300 + n * 216 % 900, y=300 + n * 168 % 400, act="click")))

        def writing():
            """The letters themselves: how much of the text is on the screen in each picture, without the dot that runs ahead of it."""
            mode("idle", 0.2)
            core.send("cursor", act="idle")
            d.pump(1.2)
            x, y, w, h = (int(v * dense) for v in (290, 290, 470, 300))
            before, ink = d.frame[3], []

            def seen(frame):
                at, wide, _, data = frame
                now = b"".join(data[(row * wide + x) * 4 + 1:(row * wide + x + w) * 4:8] for row in range(y, y + h, 3))
                ink.append((at, sum(abs(p - q) > 70 for p, q in zip(now, was))))
            was = b"".join(before[(row * width + x) * 4 + 1:(row * width + x + w) * 4:8] for row in range(y, y + h, 3))
            d.watchers.append(seen)
            during("writing", [x, y, w, h], 2.4, once(lambda: core.send("say", text=words * 4, n=90, at=[300, 300, 440], plain=True, dark=True)))
            d.watchers.remove(seen)
            most = max(n for _, n in ink)
            steps = [(b - a) / most for (_, a), (_, b) in zip(ink, ink[1:])]
            half = [at for at, n in ink if 0.1 * most < n < 0.9 * most]
            out["writing"] |= {"largest_step": round(max(steps), 2), "from_10_to_90_percent_ms": round((half[-1] - half[0]) * 1000) if half else 0}
            print(f"           the largest part of the text to come in one picture: {max(steps):.0%}; from a tenth to nine tenths of it in {out['writing']['from_10_to_90_percent_ms']} ms", flush=True)
            if max(steps) >= 0.2:
                print("           ", [(round((at - ink[0][0]) * 1000), n) for at, n in ink], flush=True)
            if max(steps) >= 0.2:
                wrong.append("the text pops up instead of being written")

        parts = [rest, working, listening, flying, clicking, writing]
        wanted = [a for a in sys.argv[1:] if a in {p.__name__ for p in parts}]
        for part in parts:
            if not wanted or part.__name__ in wanted:
                part()
    finally:
        if behind:
            behind.terminate()
        core.close()
        if host:
            try:
                host.wait(3)
            except subprocess.TimeoutExpired:
                host.kill()
    if "--json" in sys.argv:
        with open(sys.argv[sys.argv.index("--json") + 1], "w") as f:
            json.dump(out, f, indent=1)
    assert not wrong, wrong[0]


if __name__ == "__main__":
    main()
