#!/usr/bin/env python3
"""How long one version of the program takes to describe the screen next to another, on the same pages in the same browser, by turns. No model.
OTHER=/path/to/old/dive SCALE=1.25 SIZE=1920x1080 scripts/headless.sh python3 bench/look.py chrome|firefox|apps ROUNDS [CASE ...]
Tells for each page: median (quartiles) of the time, letters, and how many of the looks told fewer lines than the fullest one."""
import sys, pathlib
how, rounds, *cases = sys.argv[1], int(sys.argv[2]), *sys.argv[3:]; src = pathlib.Path(__file__).with_name("describe.py").read_text().split('if how == "apps":')[0].replace("__file__", repr(str(pathlib.Path(__file__).resolve())))
sys.argv = ["describe.py", "/tmp", how]; exec(src)
import lib, re
from collections import defaultdict
got = defaultdict(list); bins = {"old": pathlib.Path(os.environ["OTHER"]), "new": lib.BIN}
assert bins["old"].read_bytes() != bins["new"].read_bytes(), "the same program twice"
def start(which):
    global c
    c.close(); lib.BIN = bins[which]
    c = Core("--no-model", "--no-ui", "--no-voice", env={"DIVE_WEB": "", "HOME": str(home), "MOZ_ENABLE_WAYLAND": "1", "DIVE_LEARN": "off"})
load = []
all_apps = programs() if how == "apps" else {}
for case in cases or [k for k in all_apps if k != "vscode"] or ["states", "sheet", "wiki"]:
    if how == "apps": alone(all_apps[case]); settle(6 if case in ("writer", "calc") else 2, 6); go("window('maximize')"); time.sleep(1)
    else: go(f"open({json.dumps(PAGES[case])})"); settle(2.5, 9)
    for r in range(rounds):
        for which in ("old", "new") if r % 2 == 0 else ("new", "old"):
            start(which); c.look()  # the first is spent on getting to know the browser
            load.append(float(open("/proc/loadavg").read().split()[0]))
            for _ in range(5): l = c.look(); got[case, which].append((l["ms"], len(l["r"]), l["r"].count("\n"), l["r"]))
    for which in bins:
        g = got[case, which]; ms = [x[0] for x in g]; most = max(x[2] for x in g)
        print(f"{how} {case:7} {which}: {pct(ms, .5):4.0f} ms ({pct(ms, .25):.0f}-{pct(ms, .75):.0f}), most {max(ms):.0f}, {pct([x[1] for x in g], .5)} letters, {sum(x[2] < most for x in g)}/{len(g)} looks with fewer lines", flush=True)
        plain = lambda t: {re.sub(r"\bd\d+ ", "", x) for x in t.split("\n")}; full = max(g, key=lambda x: x[2])[3]
        for d in sorted({x for l in g for x in plain(full) ^ plain(l[3])})[:6]: print("    not in all of them:", d[:160])
        if os.environ.get("KEEP"): pathlib.Path(os.environ["KEEP"], f"{how}-{case}-{which}.txt").write_text(full + "\n")
    if how == "apps": go("window('close')"); time.sleep(.6)
print(f"load {min(load)}-{max(load)}"); c.close()
