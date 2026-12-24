#!/usr/bin/python3
"""Host timings and memory inside the private desktop.

  scripts/headless.sh python3 ui/tests/measure.py [--no-extension] [--cpu]      (--cpu: only what the bead takes)

"message → pixel" is from writing the core's socket to the first recorded frame showing the change, so it includes the
screen recording's own delay (an upper bound). The virtual monitor runs at 60 Hz: one frame is 16.7 ms.
"""
import json
import os
import random
import statistics
import subprocess
import sys
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from desktop import Desktop  # noqa: E402
from fake_core import FakeCore, demo  # noqa: E402

EXTENSION = "--no-extension" not in sys.argv


def quantiles(values):
    ordered = sorted(values)
    at = lambda q: ordered[min(len(ordered) - 1, int(q * len(ordered)))]
    return f"median {statistics.median(ordered):.1f}  p95 {at(0.95):.1f}  max {ordered[-1]:.1f} ms  (n={len(ordered)})"


def tree(pid):
    children = {}
    for entry in filter(str.isdigit, os.listdir("/proc")):
        try:
            with open(f"/proc/{entry}/stat") as f:
                children.setdefault(int(f.read().rsplit(")", 1)[1].split()[1]), []).append(int(entry))
        except OSError:
            pass
    found, stack = [], [pid]
    while stack:
        current = stack.pop()
        found.append(current)
        stack += children.get(current, [])
    return found


def usage(pid):
    """(PSS MB, RSS-private MB, CPU seconds, per-process PSS) of the host and everything it started."""
    pss, private, cpu, parts = 0, 0, 0.0, []
    for p in tree(pid):
        try:
            with open(f"/proc/{p}/smaps_rollup") as f:
                rows = {line.split(":")[0]: int(line.split()[1]) for line in f if line.endswith("kB\n")}
            with open(f"/proc/{p}/stat") as f:
                fields = f.read().rsplit(")", 1)[1].split()
            with open(f"/proc/{p}/comm") as f:
                name = f.read().strip()
        except OSError:
            continue
        pss += rows.get("Pss", 0)
        private += rows.get("Private_Dirty", 0) + rows.get("Private_Clean", 0)
        cpu += (int(fields[11]) + int(fields[12])) / os.sysconf("SC_CLK_TCK")
        parts.append(f"{name} {rows.get('Pss', 0) / 1024:.0f}")
    return pss / 1024, private / 1024, cpu, parts


def bead_cpu(d, core, host, gnome_shell):
    """What the host and the compositor take with the bead at rest, at work and with a voice."""
    def of_shell():
        with open(f"/proc/{gnome_shell}/stat") as f:  # it alone, not the programs it has started
            fields = f.read().rsplit(")", 1)[1].split()
        return (int(fields[11]) + int(fields[12])) / os.sysconf("SC_CLK_TCK")

    def cpu_over(seconds, during=lambda: None, every=0.05):
        cpu, shell, end = usage(host.pid)[2], of_shell(), time.monotonic() + seconds
        while time.monotonic() < end:
            during()
            d.pump(every)
        return (usage(host.pid)[2] - cpu) / seconds * 100, (of_shell() - shell) / seconds * 100

    stamps = []
    watch = lambda frame: stamps.append(frame[0])
    core.send("state", mode="idle")
    d.pump(6)
    d.watchers.append(watch)
    idle = cpu_over(8, every=0.5)
    d.watchers.remove(watch)
    print(f"CPU idle (bead at rest, over 8 s): {idle[0]:.1f} % of one core (gnome-shell {idle[1]:.1f} %); screen frames: {len(stamps)}")
    for name, mode, during in (("'Working'", "acting", lambda: None), ("the voice ripple", "listening", lambda: core.send("level", v=0.3 + 0.5 * random.random()))):
        core.send("state", mode=mode)
        d.pump(1)
        stamps.clear()
        d.watchers.append(watch)
        used = cpu_over(5, during, every=0.005 if mode == "acting" else 0.05)
        d.watchers.remove(watch)
        print(f"CPU while {name}: {used[0]:.1f} % of one core (gnome-shell {used[1]:.1f} %); frame interval:", quantiles([(b - a) * 1000 for a, b in zip(stamps, stamps[1:])]))


def shell_pid():
    """The private desktop's own gnome-shell."""
    mine = os.environ["XDG_RUNTIME_DIR"].encode()
    for pid in filter(str.isdigit, os.listdir("/proc")):
        try:
            with open(f"/proc/{pid}/comm") as f:
                if f.read().strip() != "gnome-shell":
                    continue
            with open(f"/proc/{pid}/environ", "rb") as f:
                if b"XDG_RUNTIME_DIR=" + mine in f.read():
                    return int(pid)
        except OSError:
            pass
    return 0


def main():
    if not EXTENSION:
        subprocess.run(["gsettings", "set", "org.gnome.shell", "enabled-extensions", "[]"], check=True)
    time.sleep(2.0)
    d = Desktop()
    d.hide_overview()
    d.pump(0.6)
    app = subprocess.Popen([sys.executable, os.path.join(HERE, "backdrop.py")], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    core, lines, host = FakeCore(), [], None
    print(f"== {'with' if EXTENSION else 'without'} the Shell extension")
    try:
        d.pump(2.0)
        starts = []
        for run in range(4):
            began = time.monotonic()
            host = core.start_host("--exit-with-core", "--measure", stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
            line = host.stdout.readline()
            assert line.startswith("ready"), line
            starts.append((time.monotonic() - began) * 1000)
            if run < 3:
                host.terminate()
                host.wait(5)
                core.connected.clear()
                d.pump(0.3)
        print(f"start (spawn → both pages ready): first {starts[0]:.0f} ms, then " + ", ".join(f"{s:.0f}" for s in starts[1:]) + " ms")
        threading.Thread(target=lambda: lines.extend(iter(host.stdout.readline, "")), daemon=True).start()
        d.pump(1.0)
        pss, private, _, parts = usage(host.pid)
        print(f"memory after start: PSS {pss:.0f} MB, private {private:.0f} MB  [{', '.join(parts)}]")
        if "--cpu" in sys.argv:
            bead_cpu(d, core, host, shell_pid())
            return

        def latency(send, x, y):
            before = d.pixel(x, y)
            seen = []
            watch = lambda frame: (not seen) and d.pixel(x, y, frame) != before and seen.append(frame[0])
            d.watchers.append(watch)
            began = time.monotonic()
            send()
            d.wait(lambda: seen, 2, f"pixel {x},{y} never changed")
            d.watchers.remove(watch)
            return (seen[0] - began) * 1000

        core.send("state", mode="acting")
        core.send("cursor", x=100, y=600, ms=0, act="move")
        d.pump(1.0)
        # It always flies there (130 to 300 ms) and the work never waits for it, so what counts is how soon it sets off.
        leaves, lands, at = [], [], (100, 600)
        for i in range(40):
            x, y = 200 + (i % 8) * 90, 300 + (i % 3) * 120
            for seen, (px, py) in ((leaves, at), (lands, (x, y))):
                d.pump(0.4 + random.random() * 0.05)
                if seen is lands:
                    core.send("cursor", x=at[0], y=at[1], act="move")
                    d.pump(0.5)
                seen.append(latency(lambda: core.send("cursor", x=x, y=y, act="move"), px + 11, py + 14))
            at = (x, y)
        print("cursor message → it sets off:", quantiles(leaves))
        print("cursor message → it is there:", quantiles(lands))
        draws = []
        core.send("cursor", x=1200, y=750, ms=0, act="move")
        for i in range(30):
            x, y = 150 + (i % 6) * 120, 300 + (i % 4) * 100
            core.send("erase")
            d.pump(0.3)
            draws.append(latency(lambda: core.send("draw", id="m", shapes=[{"k": "step", "x": x, "y": y, "n": i}]), x, y + 11))
        print("draw message (step badge) → pixel:", quantiles(draws))
        core.send("erase")
        d.pump(0.3)
        core.send("state", mode="idle")
        d.pump(1)
        answers = []
        for i in range(15):
            core.send("state", mode="acting")  # wipes the last answer away
            d.pump(0.5)
            answers.append(latency(lambda: core.send("say_delta", text="Here is what I found ", start=True, at=[300, 300, 420]), 308, 322))
        print("first piece of an answer → its bubble on screen:", quantiles(answers))
        core.send("state", mode="acting")
        d.pump(0.5)
        strokes = []
        for i in range(20):
            x = 150 + (i % 6) * 120
            core.send("erase")
            d.pump(0.3)
            strokes.append(latency(lambda: core.send("draw", id="m", shapes=[{"k": "path", "d": f"M{x} 420H{x + 90}", "width": 12}]), x + 2, 420))
        print("draw message (animated stroke, first ink) → pixel:", quantiles(strokes))
        core.send("erase")
        d.pump(0.5)

        # flight: frames while it moves
        core.send("state", mode="listening")  # no panel animation in the recording (the ripple needs levels)
        core.send("cursor", x=120, y=160, ms=0, act="move")
        d.pump(1.0)
        lines.clear()
        frames, gaps, per_flight = [], [], []
        watch = lambda frame: frames.append(frame)
        for i in range(24):
            d.pump(0.25)
            x, y = (1100, 650) if i % 2 == 0 else (120, 160)
            patch = [(x + dx, y + dy) for dx in (4, 8, 12, 16) for dy in (8, 14, 20)]
            frames.clear()
            d.watchers.append(watch)
            began = time.monotonic()
            core.send("cursor", x=x, y=y, ms=180, act="move")
            d.pump(0.6)
            d.watchers.remove(watch)
            final = [d.pixel(px, py, frames[-1]) for px, py in patch]
            landed = next(f[0] for f in frames if [d.pixel(px, py, f) for px, py in patch] == final)
            flight = [f[0] for f in frames if f[0] <= landed]
            per_flight.append(len(flight))
            gaps += [(b - a) * 1000 for a, b in zip(flight, flight[1:])]
        print(f"flights across the screen: frames drawn per flight median {statistics.median(per_flight)}")
        print("  frame interval in flight:", quantiles(gaps))
        raf = [t for line in lines if line.startswith("stats") for t in json.loads(line[6:])["frames"]]
        if raf:
            print("  overlay requestAnimationFrame interval:", quantiles(raf))

        core.send("state", mode="listening")
        d.pump(0.5)
        stamps = []
        watch = lambda frame: stamps.append(frame[0])
        d.watchers.append(watch)
        for i in range(120):
            core.send("cursor", x=200 + i * 6, y=300 + i * 2, ms=16, act="drag")
            d.pump(1 / 60)
        d.watchers.remove(watch)
        stream = [(b - a) * 1000 for a, b in zip(stamps, stamps[1:])]
        print(f"60 updates/s drag for 2 s: {len(stamps)} frames; interval:", quantiles(stream))

        demo(core, pause=0.25)
        d.pump(1.0)
        pss, private, _, parts = usage(host.pid)
        print(f"memory after the full demo: PSS {pss:.0f} MB, private {private:.0f} MB  [{', '.join(parts)}]")
        def cpu_over(seconds, during=lambda: None, every=0.05):
            cpu, end = usage(host.pid)[2], time.monotonic() + seconds
            while time.monotonic() < end:
                during()
                d.pump(every)
            return (usage(host.pid)[2] - cpu) / seconds * 100

        core.send("erase")
        core.send("predict", box=None)
        core.send("state", mode="acting")  # folds any answer
        core.send("cursor", act="idle")
        core.send("state", mode="idle")
        d.pump(6)
        stamps.clear()
        d.watchers.append(watch)
        print(f"CPU idle (bead at rest, over 8 s): {cpu_over(8, every=0.5):.1f} % of one core")
        d.watchers.remove(watch)
        print(f"  screen frames while idle: {len(stamps)}")
        core.send("state", mode="acting")
        d.pump(1)
        stamps.clear()
        d.watchers.append(watch)
        busy = cpu_over(5, every=0.005)
        d.watchers.remove(watch)
        print(f"CPU while 'Working' (droplets moving): {busy:.1f} % of one core; frame interval:", quantiles([(b - a) * 1000 for a, b in zip(stamps, stamps[1:])]))
        core.send("state", mode="listening")
        d.pump(1)
        stamps.clear()
        d.watchers.append(watch)
        ripple = cpu_over(5, lambda: core.send("level", v=0.3 + 0.5 * random.random()))
        d.watchers.remove(watch)
        print(f"CPU while the voice ripple moves: {ripple:.1f} % of one core; frame interval:", quantiles([(b - a) * 1000 for a, b in zip(stamps, stamps[1:])]))
        print(f"PSS at the end {usage(host.pid)[0]:.0f} MB")
    finally:
        core.close()
        if host:
            try:
                host.wait(3)
            except subprocess.TimeoutExpired:
                host.kill()
        app.terminate()


if __name__ == "__main__":
    main()
