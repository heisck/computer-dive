#!/usr/bin/env python3
"""Old against new over whole jobs with the real model: the jobs of tests/journeys, every way at the same moment on its own desktop, so all have the same load.
   bench/rounds.py ROUNDS WAY WAY [set=tune|held] [JOB ...]     WAY: NAME=path/to/dive[+words.json], where words.json is [[old, new], …] to change in the instructions
   bench/rounds.py show FOLDER [NAME NAME]                      the table once more, from the rows kept there
   BIG=1: at 1920x1080 with 125 % (BIG=2: every other round). OUT: folder for rows and logs. LIMIT=90: stops before a round once so much of the 5 hours is used (cswap)."""
import collections, json, math, os, pathlib, random, re, statistics as st, subprocess, sys, time
repo = pathlib.Path(__file__).resolve().parent.parent
def used():
    try: return max((int(x) for x in re.findall(r"(\d+)% +resets \d\d:\d\d ", subprocess.run(["cswap", "list"], capture_output=True, text=True, timeout=60).stdout)), default=0)
    except Exception: return 0
def pct(v, p): v = sorted(v); return v[min(len(v) - 1, int(len(v) * p))] if v else 0
def show(folder, names=()):
    rows = [{**json.loads(l), "round": f.parent.name.split("-")[0]} for f in sorted(folder.glob("*/rows.jsonl")) for l in open(f)]; ways = list(names) or sorted({r["way"] for r in rows}); by = {w: [r for r in rows if r["way"] == w] for w in ways}
    line = lambda n, f: print(f"{n:42}" + "".join(f"{f(by[w]):>20}" for w in ways)); per = lambda k: lambda R: f"{sum(r[k] if isinstance(r[k], (int, float)) else len(r[k]) for r in R) / max(1, len(R)):.2f}"
    print(f"{'':42}" + "".join(f"{w:>20}" for w in ways)); line("jobs", lambda R: str(len(R))); line("right", lambda R: str(sum(r["ok"] for r in R)))
    line("s to done: median (p95), mean", lambda R: f"{pct([r['secs'] for r in R], .5):.1f} ({pct([r['secs'] for r in R], .95):.1f}), {st.mean([r['secs'] for r in R] or [0]):.1f}")
    for n, k in (("rounds a job", "rounds"), ("pictures asked for a job", "looks"), ("programs that only look, a job", "idle"), ("rounds with a thought, a job", "thoughts"), ("thinking tokens a job", "tokens"), ("programs that failed, a job", "failed"), ("wrong clicks a job", "wrong"), ("size at the end (tokens)", "size")):
        for r in rows: r["size"] = max([t.get("sent", 0) for t in r["turns"]] or [0])
        line(n, per(k))
    line("request to its first statement: median (p95)", lambda R: f"{pct([s for r in R for s in r['starts']], .5)} ({pct([s for r in R for s in r['starts']], .95)})")
    if len(ways) == 2:
        # Each pair is one job of one round, done at the same time. The ratio of the times, with its spread by drawing pairs again.
        a, b = ({(r["round"], r["job"]): r for r in by[w]} for w in ways); both = sorted(a.keys() & b.keys()); random.seed(1)
        for n, k in (("seconds", "secs"), ("rounds", "rounds")):
            if not both: break
            x = [math.log(max(.5, b[p][k]) / max(.5, a[p][k])) for p in both]; m = lambda v: (math.exp(st.mean(v)) - 1) * 100; draws = sorted(m(random.choices(x, k=len(x))) for _ in range(4000))
            s = [sum(d[p][k] for p in both) for d in (a, b)]; print(f"{n}, {len(both)} pairs: {m(x):+.0f} % (95 %: {draws[100]:+.0f} to {draws[3900]:+.0f}); in all {s[0]:.0f} -> {s[1]:.0f} ({(s[1] / max(1, s[0]) - 1) * 100:+.0f} %); less in {sum(v < -.03 for v in x)}, more in {sum(v > .03 for v in x)}")
    print(f"\n{'':18}" + "".join(f"{w:>26}" for w in ways) + "      (right, median s, rounds, wrong clicks)")
    for j in sorted({r["job"] for r in rows}): print(f"{j:18}" + "".join((lambda R: f"{sum(r['ok'] for r in R)}/{len(R)} {pct([r['secs'] for r in R], .5):6.1f} {st.mean([r['rounds'] for r in R]):5.1f} {sum(len(r['wrong']) for r in R):3}".rjust(26) if R else " " * 26)([r for r in by[w] if r["job"] == j]) for w in ways))
if __name__ == "__main__":
    if sys.argv[1] == "show": show(pathlib.Path(sys.argv[2]), sys.argv[3:]); sys.exit()
    rounds = int(sys.argv[1]); ways = [a.split("=", 1) for a in sys.argv[2:] if "=" in a and not a.startswith("set=")]; rest = [a for a in sys.argv[2:] if "=" not in a or a.startswith("set=")]
    out = pathlib.Path(os.environ.get("OUT", repo / "tests/logs/rounds" / time.strftime("%m%d-%H%M"))).resolve(); out.mkdir(parents=True, exist_ok=True); was = len({p.name.split("-")[0] for p in out.iterdir() if p.is_dir()})
    for n in range(was, was + rounds):
        if (u := used()) >= int(os.environ.get("LIMIT", 101)): print(f"stopped: {u} % of the 5 hours is used"); break
        big = os.environ.get("BIG") == "1" or os.environ.get("BIG") == "2" and n % 2; ps = []
        for name, how in ways:
            exe, _, words = how.partition("+"); at = out / f"{n}-{name}"; at.mkdir(exist_ok=True); env = {**os.environ, "DIVE_BIN": str(pathlib.Path(exe).resolve()), "DIVE_OUT": str(at), "DIVE_AS_NAME": name, **({"SIZE": "1920x1080", "SCALE": "1.25"} if big else {}), **({words.split("=")[0]: words.split("=")[1]} if "=" in words else {"DIVE_AS_SWAP": str(pathlib.Path(words).resolve())} if words else {})}
            ps.append((at, name, subprocess.Popen([repo / "scripts/turn.sh", "desk", repo / "scripts/headless.sh", "python3", "-u", repo / "tests/journeys.py", *rest], env=env, stdout=open(at / "said", "a"), stderr=subprocess.STDOUT, cwd=repo)))
        for at, name, p in ps:
            p.wait(); f = at / "rows.jsonl"
            if f.exists(): f.write_text("".join(json.dumps({**json.loads(l), "round": n, "way": name}) + "\n" for l in open(f)))
        print(f"round {n}{' (big)' if big else ''}: " + "; ".join(f"{name} {sum(json.loads(l)['ok'] for l in open(at / 'rows.jsonl')) if (at / 'rows.jsonl').exists() else 'nothing'} right" for at, name, _ in ps), flush=True)
    print(out); show(out, [w[0] for w in ways])
