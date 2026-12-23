#!/usr/bin/env python3
"""A session of Computer Dive, readable: what was heard and how it was judged, what the model was told, thought and did, and what was shown.
session.py [LOG] [--all]     default: the last session in ~/.local/state/computer-dive/sessions; --all adds half-heard words and moves"""
import json, os, pathlib, sys
args = [a for a in sys.argv[1:] if not a.startswith("--")]; every = "--all" in sys.argv
home = pathlib.Path(os.environ.get("XDG_STATE_HOME") or pathlib.Path.home() / ".local/state") / "computer-dive/sessions"
logs = [pathlib.Path(args[0])] if args else sorted(home.glob("*.jsonl"))[-1:]
if not logs: sys.exit(f"no sessions in {home}")
QUIET = {"level", "partial", "cursor", "transcript", "vad", "predict", "say_delta", "state", "note", "stats"}  # many a second, or told elsewhere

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

print(logs[0])
for l in logs[0].read_text(errors="replace").splitlines():
    try: e = json.loads(l)
    except ValueError: continue  # cut off when it was ended
    ms, who, m = e["ms"], e["from"], e["what"]; t = m.get("t") if isinstance(m, dict) else None
    if who == "model" and isinstance(m, list): blocks(ms, "MODEL", m)
    elif who == "model": put(ms, "turn over", f"{m.get('ms')} ms" + (f" ERROR {m.get('result')}" if m.get("error") else ""))
    elif who == "told" and isinstance(m, dict): put(ms, "TOLD" + ("+" if m.get("while_working") else ""), m["message"])
    elif who == "told": blocks(ms, "GOT", m)
    elif who == "voice" and t == "clause": put(ms, "HEARD", f'"{m["text"]}"' + ("" if m.get("final") else " …"))
    elif t == "heard": put(ms, "judged", json.dumps({k: v for k, v in m.items() if k != "t"}, ensure_ascii=False))
    elif t == "say": put(ms, "SHOWN", m["text"])
    elif t in QUIET and not every: continue
    else: put(ms, who, m if isinstance(m, str) else json.dumps(m, ensure_ascii=False))
