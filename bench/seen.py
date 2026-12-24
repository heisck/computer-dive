#!/usr/bin/env python3
"""What the model has to be shown of the screen: whole jobs of tests/varied.py with DIVE_SEE a, b, c or d, which only the core of commit 861091d knows (`See` in its app.rs; DIVE_BIN says where that one is), one after the other in a desktop of its own, by turns.
   seen.py run ARMS ROUND JOB [JOB ...]   as: seen.py run abcd 1 sheet form      Uses the AI subscription. A run already there is not made again.
   seen.py table [ARMS]                   medians of all runs in tests/logs/seen-*"""
import json, os, pathlib, re, statistics, subprocess, sys, time
repo = pathlib.Path(__file__).resolve().parent.parent; logs = repo / "tests/logs"
CALM, COVERED = float(os.environ.get("CALM", 10)), {"shopping"}   # another window is in front of the one they ask about
def run(job, arm, n):
    tag = f"seen-{job}-{arm}-{n}"; load = os.getloadavg()[0]
    p = subprocess.Popen(["nice", repo / "scripts/headless.sh", "/usr/bin/python3", repo / "tests/varied.py", "calm", *["front"] * (job not in COVERED), job], env={**os.environ, "SIZE": "1920x1080", "SCALE": "1.25", "DIVE_SEE": arm, "TAG": tag, "DIVE_LOG": "full"}, stdout=open(logs / f"{tag}.txt", "w"), stderr=subprocess.STDOUT)
    return tag, load, p
def read(tag):
    """One run, from the log of its session: each turn of the model with what it was given and how long it took."""
    r = json.loads((logs / f"{tag}.json").read_text()); all = [json.loads(l) for l in open(logs / f"{tag}.jsonl")]; _, r["job"], r["arm"], r["n"] = tag.split("-"); turns, told, began = [], None, False
    for e in all:
        w = e["what"]
        if e["from"] == "told": told, began = e["ms"], began or isinstance(w, dict)
        elif e["from"] == "times" and began:
            if "begins" in w: u = w["begins"]; turns.append({"begins": e["ms"] - told, "new": u["input_tokens"] + u.get("cache_creation_input_tokens", 0), "cached": u.get("cache_read_input_tokens", 0), "out": 0, "thought": 0, "acts": None}); block = None
            elif w["at"] == "content_block_start": block = (w["kind"], e["ms"]); turns[-1]["acts"] = turns[-1]["acts"] or (e["ms"] - told if w["kind"] == "tool_use" else None)
            elif w["at"] == "content_block_stop" and block and block[0] == "thinking": turns[-1]["thought"] += e["ms"] - block[1]
            elif w["at"] == "message_delta": turns[-1]["out"] = (w["usage"] or {}).get("output_tokens", 0)
    r["turns"] = turns; m = logs / f"{tag}.meta"; r["load"] = json.loads(m.read_text())["load"] if m.exists() else 0; r["failed"] = sum(json.dumps(e["what"]).count("FAILED `") for e in all if e["from"] == "told" and isinstance(e["what"], list)); return r
def line(r):
    t = r["turns"]; s = lambda k: sum(x[k] for x in t)
    return f"{r['job']:9} {r['arm']} {r['n']} {'ok  ' if r['ok'] else 'FAIL'} {r['secs']:5.1f} s | first act {r['first'] or 0:4.1f} s | {len(t)} turns | thinks {sum(x['thought'] > 0 for x in t)}, {s('thought') / 1000:4.1f} s | begins {[x['begins'] for x in t]} | new {s('new')}, cached {s('cached')}, out {s('out')} | failed {r['failed']} | load {r['load']:.0f}"
if sys.argv[1] == "run":
    arms, n, jobs = sys.argv[2], sys.argv[3], sys.argv[4:]; logs.mkdir(exist_ok=True); todo = []
    for k, job in enumerate(jobs):   # who goes first changes from job to job
        o = arms[k % len(arms):] + arms[:k % len(arms)]; todo += [(job, a) for a in o if not (logs / f"seen-{job}-{a}-{n}.json").exists()]
    for job, a in todo:
        while os.getloadavg()[0] > CALM: time.sleep(2)   # a time taken on a busy computer says nothing
        tag, load, p = run(job, a, n); p.wait(); (logs / f"{tag}.meta").write_text(json.dumps({"load": (load + os.getloadavg()[0]) / 2}))
        try: print(line(read(tag)), flush=True)
        except Exception as e: print(tag, "gave nothing:", repr(e), (logs / f"{tag}.txt").read_text()[-400:], flush=True)
else:
    all = [read(p.stem) for p in sorted(logs.glob("seen-*.json")) if (logs / f"{p.stem}.jsonl").exists()]; arms = sys.argv[2] if len(sys.argv) > 2 else "".join(sorted({r["arm"] for r in all}))
    same = {(r["job"], r["n"]) for r in all if r["arm"] == arms[0]}
    for a in arms[1:]: same &= {(r["job"], r["n"]) for r in all if r["arm"] == a}
    for r in sorted(all, key=lambda r: (r["job"], r["n"], r["arm"])): print(line(r))
    def mid(x, d=1):
        x = sorted(v for v in x if v is not None)
        if not x: return "-"
        q = lambda f: x[min(len(x) - 1, int(len(x) * f))]
        return f"{statistics.median(x):.{d}f} ({q(.25):.{d}f}-{q(.75):.{d}f})"
    print(f"\n{len(same)} jobs that every arm has done; middle (quarter to three quarters)")
    for a in arms:
        rs = [r for r in all if r["arm"] == a and (r["job"], r["n"]) in same]; ts = [t for r in rs for t in r["turns"]]; s = lambda k: [sum(t[k] for t in r["turns"]) for r in rs]
        if rs: print(f"{a}: right {sum(r['ok'] for r in rs)} of {len(rs)} | failed steps {sum(r['failed'] for r in rs)} | first act {mid([r['first'] for r in rs])} s | whole {mid([r['secs'] for r in rs])} s, all {sum(r['secs'] for r in rs):.0f} | turns {mid([len(r['turns']) for r in rs])}, all {len(ts)} | thinks in {sum(t['thought'] > 0 for t in ts)} of {len(ts)}, for {mid([t['thought'] / 1000 for t in ts if t['thought']])} s, all {sum(t['thought'] for t in ts) / 1000:.0f} | begins {mid([t['begins'] for t in ts], 0)} ms, first {mid([r['turns'][0]['begins'] for r in rs if r['turns']], 0)} | a job: new {mid(s('new'), 0)}, cached {mid(s('cached'), 0)}, out {mid(s('out'), 0)} | load {mid([r['load'] for r in rs], 0)}")
