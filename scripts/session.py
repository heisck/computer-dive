#!/usr/bin/env python3
"""A session of Computer Dive, readable: what was heard and how it was judged, what the model was told, thought and did, and what was shown.
Steps that took a second or longer, failures and what worked after them stand where they happened; the sums of the session come last.
session.py [LOG] [--all] [--sums]     default: the last session in ~/.local/state/computer-dive/sessions; --all adds half-heard words, moves and every time taken; --sums shows only the sums,
which are kept for good in ~/.local/state/computer-dive/sums, also for a session whose log is gone (give that file as LOG)"""
import json, os, pathlib, sys
args = [a for a in sys.argv[1:] if not a.startswith("--")]; every = "--all" in sys.argv
home = pathlib.Path(os.environ.get("XDG_STATE_HOME") or pathlib.Path.home() / ".local/state") / "computer-dive/sessions"
logs = [pathlib.Path(args[0])] if args else sorted(home.glob("*.jsonl"))[-1:]
if not logs: sys.exit(f"no sessions in {home}")
QUIET = {"level", "partial", "cursor", "vad", "predict", "say_delta", "state", "note", "stats"}  # many a second, or told elsewhere

def cut(t, n=1500): t = str(t).strip(); return t if every or len(t) <= n else t[:n] + " …"
def put(ms, what, text): print(f"{ms / 1000:8.2f} {what:9} " + cut(text).replace("\n", "\n" + " " * 19))
def blocks(ms, who, b):
    for x in b if isinstance(b, list) else [{"type": "text", "text": b}]:
        if not isinstance(x, dict): put(ms, who, x); continue
        k = x.get("type")
        if k == "thinking": put(ms, "THINKS", x.get("thinking") or "(not shown)")
        elif k == "text": put(ms, who, x["text"])
        elif k == "tool_use": i = x["input"]; put(ms, "DOES", i.get("code") or json.dumps(i, ensure_ascii=False))
        elif k == "tool_result": blocks(ms, "GOT", x.get("content") or "")
        else: put(ms, who, json.dumps(x, ensure_ascii=False))

def table(sums):
    """Where the time and the tokens went, the most first."""
    print(f"\n{'STEP':46}{'times':>7}{'median':>9}{'95%':>9}{'most':>9}{'in all':>10}   ms")
    for k, v in sorted(sums["took_ms"].items(), key=lambda x: -x[1]["total"]): print(f"{k[:45]:46}{v['n']:7}{v['median']:9.0f}{v['p95']:9.0f}{v['most']:9.0f}{v['total']:10.0f}")
    if sums["failed"]: print("\nFAILED  " + ", ".join(f"{k} {n}×" for k, n in sorted(sums["failed"].items(), key=lambda x: -x[1])))
    if sums["tokens"]: print(f"\n{'TOKENS':46}{'calls':>7}{'new':>9}{'cached':>9}{'wrote':>9}{'read again':>12}")
    for k, v in sorted(sums["tokens"].items(), key=lambda x: -x[1]["read_again"]): print(f"{k[:45]:46}{v['calls']:7}{v['new']:9}{v['cached']:9}{v['wrote']:9}{v['read_again']:12}")
kept = logs[0] if logs[0].suffix == ".json" else logs[0].parent.with_name("sums") / f"{logs[0].stem}.json"
if "--sums" in sys.argv or logs[0].suffix == ".json":
    if not kept.exists(): sys.exit(f"no sums for {logs[0]}: it is from before they were kept")
    table(json.loads(kept.read_text())); sys.exit()

broke = {}  # what failed and hasn't worked since, and when
print(logs[0])
for l in logs[0].read_text(errors="replace").splitlines():
    try: e = json.loads(l)
    except ValueError: continue  # cut off when it was ended
    ms, who, m = e["ms"], e["from"], e["what"]; t = m.get("t") if isinstance(m, dict) else None
    if who == "model" and isinstance(m, list): blocks(ms, "MODEL", m)
    elif who == "model": put(ms, "turn over", f"{m.get('ms')} ms" + (f" ERROR {m.get('result')}" if m.get("error") else ""))
    elif who == "told" and isinstance(m, dict): put(ms, "TOLD" + ("+" if m.get("while_working") else ""), m["message"])
    elif who == "told": blocks(ms, "GOT", m)
    elif who == "failed": broke[m.get("step")] = ms; put(ms, "FAILED", f"{m.get('step')} " + " ".join(f"{k}: {v}" for k, v in m.items() if k != "step"))
    elif who == "time":
        step = m["step"]
        if step in broke and not m.get("failed"): put(ms, "worked", f"{step} {m.get('on', '')}, {(ms - broke.pop(step)) / 1000:.1f} s after it had failed")
        if every or m["took"] >= 1000: put(ms, "took", f"{m['took']:.0f} ms  {step} " + " ".join(str(v) for k, v in m.items() if k not in ("step", "took", "utt")))
    elif who == "voice" and t == "clause": put(ms, "HEARD", f'"{m["text"]}"' + ("" if m.get("final") else " …"))
    elif t == "heard": put(ms, "judged", json.dumps({k: v for k, v in m.items() if k != "t"}, ensure_ascii=False))
    elif t == "say": put(ms, "SHOWN", m["text"])
    elif t in QUIET and not every: continue
    else: put(ms, who, m if isinstance(m, str) else json.dumps(m, ensure_ascii=False))
if kept.exists(): table(json.loads(kept.read_text()))
