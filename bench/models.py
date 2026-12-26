#!/usr/bin/env python3
"""Compares brains from sessions of tests/varied.py or tests/speed.py run with bench/as (see there): each turn from the moment the model could begin, each job as the test judged it.
bench/models.py FOLDER ...     Each holds turns.jsonl (DIVE_AS_LOG) and log (what the test printed). SHOW=job prints that job's programs. Prices are what the CLI reckons at API rates."""
import collections, json, os, pathlib, re, statistics, sys
turns, jobs = collections.defaultdict(list), []
for d in map(pathlib.Path, sys.argv[1:]):
    said = (d / "log").read_text(errors="replace") if (d / "log").exists() else ""; asks = {}; kinds = [m.groups() for m in re.finditer(r"^--- (\w+): (.*)$", said, re.M)]
    way = last = "?"; job = None; t = None; since = 0; spent = 0.0
    def end():
        global t
        if t and job: job["turns"].append(t); turns[way].append(t)
        t = None
    for l in (d / "turns.jsonl").read_text().splitlines():
        v = json.loads(l); w, at = v["what"], v["at"]
        if w == "start": way = v["way"]
        elif w == "user":
            # After a clearing the earlier requests stand in front of the new one, so the last one named is it.
            here = {k: v["text"].rfind(a[:60]) for k, a in kinds} | {"boards": v["text"].rfind("Play the picture game")}; name = max(here, key=here.get); name = name if here[name] >= 0 else None
            if v["text"].startswith("<done>\nearlier") and len(v["text"]) <= 300: name = kinds[[k for k, _ in kinds].index(last) + 1][0]   # cut short in a log
            last = name or last
            if name and (not job or job["name"] != name): job = {"way": way, "name": name, "at": at, "turns": [], "failed": [], "usd": 0.0, "dir": d.name}; jobs.append(job)
            elif not name and v["text"].startswith(("/clear", "Starting up")): job = None
            since = at
        elif w == "begins": end(); t = {"first": at - since, "from": since, "think": 0, "thought": False, "code": "", "words": "", "u": {}, "in": v["usage"]}
        elif w == "came":
            since = at
            if job and "FAILED" in v["text"]: job["failed"].append(re.search(r"FAILED[^\n]*", v["text"])[0][:230])
            if t: t["ran"] = at - t["from"]
        elif w == "result":
            end(); now = v["usd"] or 0; usd = now - spent if now >= spent else now; spent = now   # begins again after a clearing
            if job: job["usd"] += usd; job["end"] = at; job["error"] = v["error"] and v["said"]
        elif t:
            if w == "block" and v["kind"] == "thinking": t["thought"] = True; t["th"] = at
            elif w == "block_end" and t.get("th"): t["think"] += at - t.pop("th")
            elif w in ("code", "words"): t.setdefault("act" if w == "code" else "talk", at - since); t[w] += v["text"]
            elif w == "usage": t["u"] = v["usage"]
            elif w == "ends": t["whole"] = at - since
    end()
    for j in jobs:
        if j["dir"] != d.name: continue
        for m in re.finditer(rf"^(ok  |FAIL) {j['name']}: ([^|]*)\|(.*)$", said, re.M): j.setdefault("said", {})[m[2].strip()] = (m[1] == "ok  ", m[3].strip())
        if m := re.search(rf"^(ok  |FAIL) {j['name']} in .*?: ([\d.]+) s, (\d+) turns.*?first act after (\S+) ms(.*)$", said, re.M): j["said"] = {"done right": (m[1] == "ok  ", m[5][:200]), "comes to an end": (True, m[2] + " s"), "first step soon": (True, f"{float(m[4]) / 1000:.1f} s" if m[4] != "None" else "none")}
q = lambda x, f: sorted(x)[min(len(x) - 1, int(len(x) * f))] if x else 0
mid = lambda x: f"{round(statistics.median(x))} ({round(q(x, .25))}-{round(q(x, .75))})" if x else "-"
print("PER TURN, ms, median (quartiles): first sign | first of the program | whole answer | thought in, how long, tokens | wrote | read")
for w, g in turns.items():
    g = [t for t in g if "whole" in t]; th = [t for t in g if t["thought"]]; tk = [(t["u"].get("output_tokens_details") or {}).get("thinking_tokens", 0) for t in g]
    print(f"{w:36} n={len(g):3} {mid([t['first'] for t in g])} | {mid([t['act'] for t in g if 'act' in t])} | {mid([t['whole'] for t in g])} | {len(th)} of {len(g)}, {mid([t['think'] for t in th])}, sum {sum(tk)} | {mid([t['u'].get('output_tokens', 0) for t in g])} | {mid([sum(t['in'].get(k) or 0 for k in ('input_tokens', 'cache_read_input_tokens', 'cache_creation_input_tokens')) for t in g])}")
print("\nPER JOB")
for j in sorted(jobs, key=lambda j: (j["name"], j["way"])):
    s = j.get("said", {}); g = lambda k: s.get(k, (None, "?")); other = [f"{k}: {v[1][:70]}" for k, v in s.items() if not v[0] and k != "done right"]
    print(f"{j['name']:9} {j['way']:35} {j['dir']:12} {'RIGHT' if g('done right')[0] else 'WRONG' if g('done right')[0] is False else '?':5} {g('comes to an end')[1].split('|')[0].strip():>6} first {g('first step soon')[1]:>6} turns {len(j['turns'])} failed {len(j['failed'])} {j['usd'] * 100:5.2f} c", *other, sep=" | ")
    for f in j["failed"]: print("            ", f)
    if os.environ.get("SHOW") == j["name"]:
        for t in j["turns"]: print("     >", t["code"][:1500], "|", t["words"][:300])
print("\nPER BRAIN")
for w in turns:
    g = [j for j in jobs if j["way"] == w and j.get("said")]; secs = [float(m[1]) for j in g if (m := re.match(r"([\d.]+) s", j["said"].get("comes to an end", (0, ""))[1]))]
    print(f"{w:36} right {sum(bool(j['said'].get('done right', (0,))[0]) for j in g)} of {len(g)}, jobs with a failed program {sum(bool(j['failed']) for j in g)}, turns a job {statistics.mean([len(j['turns']) for j in g] or [0]):.1f}, pictures asked for {sum('picture(' in t['code'] for j in g for t in j['turns'])}, job {statistics.median(secs or [0]):.1f} s (p95 {q(secs, .95):.1f}, sum {sum(secs):.0f}), {sum(j['usd'] for j in g) * 100:.1f} c")
