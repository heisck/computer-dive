"""What the whole program takes while it waits, hears speech and shows work: memory and CPU of each of its processes. No AI is used.
    scripts/headless.sh python3 bench/footprint.py [seconds of each part, 12]"""
import sys, threading
sys.path.insert(0, str(__import__("pathlib").Path(__file__).resolve().parent.parent / "tests"))
from lib import *

SECS = float(sys.argv[1]) if len(sys.argv) > 1 else 12
TICK = os.sysconf("SC_CLK_TCK")

def tree(pid):
    kids = {}
    for e in filter(str.isdigit, os.listdir("/proc")):
        try: kids.setdefault(int(open(f"/proc/{e}/stat").read().rsplit(")", 1)[1].split()[1]), []).append(int(e))
        except OSError: pass
    out, todo = [], [pid]
    while todo: p = todo.pop(); out.append(p); todo += kids.get(p, [])
    return out

def called(p):
    a = open(f"/proc/{p}/cmdline").read().split("\0")
    return next((os.path.basename(x) for x in a if x.endswith(".py")), None) or os.path.basename(a[0].split(" --")[0])[:22]

def snap():
    out = {}
    for p in tree(c.p.pid):
        try:
            f = open(f"/proc/{p}/stat").read().rsplit(")", 1)[1].split()
            m = {l.split(":")[0]: int(l.split()[1]) for l in open(f"/proc/{p}/smaps_rollup") if l.endswith("kB\n")}
            w = sum(int(l.split()[1]) for t in os.listdir(f"/proc/{p}/task") for l in open(f"/proc/{p}/task/{t}/status") if l.startswith("voluntary"))
            out[p] = (called(p), (int(f[11]) + int(f[12])) / TICK, m["Pss"] / 1024, m["Private_Dirty"] / 1024, int(f[17]), w)
        except (OSError, KeyError): pass
    return out

def part(name, during=None):
    if during: during()
    a, t = snap(), time.time(); time.sleep(SECS); b, t = snap(), time.time() - t
    print(f"\n{name}\n{'':24}{'CPU %':>8}{'PSS MB':>9}{'dirty MB':>10}{'threads':>9}{'wakes/s':>9}")
    sums = {}
    for p, (n, cpu, pss, own, th, w) in b.items():
        if p in a: sums[n] = [x + y for x, y in zip(sums.get(n, [0] * 5), [(cpu - a[p][1]) / t * 100, pss, own, th, max(0, w - a[p][5]) / t])]
    rows = [(n, *v) for n, v in sums.items()]
    for r in sorted(rows, key=lambda r: -r[2]) + [("all", *(sum(r[i] for r in rows) for i in range(1, 6)))]:
        print(f"{r[0]:24}{r[1]:8.1f}{r[2]:9.0f}{r[3]:10.0f}{r[4]:9}{r[5]:9.0f}", flush=True)

c = Core("--no-model", url="about:blank")
heard = c.connect("ctl")
end = time.time() + 60
while time.time() < end and not any(n == "dive_voice.py" and pss > 200 for n, _, pss, *_ in snap().values()): time.sleep(1)
time.sleep(8)
part("waiting, in a quiet room")
clips = sorted((REPO / "voice/tests/clips").glob("*.wav"))
def talk():
    def run():
        until = time.time() + SECS + 1
        while time.time() < until:
            for w in clips:
                if time.time() > until: break
                subprocess.run(["paplay", w])
    threading.Thread(target=run, daemon=True).start(); time.sleep(1)
if clips: part("while somebody talks", talk)
time.sleep(4)
part("waiting again, afterwards")
c.close()
