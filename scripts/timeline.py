#!/usr/bin/env python3
"""The log of a run with DIVE_DEBUG=1 as a timeline of model calls, programs and results: timeline.py LOG"""
import sys,re,json
for l in open(sys.argv[1],errors="replace"):
    m=re.match(r"\s*(\d+) (.*)",l)
    if not m: continue
    t,r=int(m[1])/1000,m[2]
    if r.startswith('cli "'):
        k=r.split('"')[1]
        if k in("message_start","message_stop"): print(f"{t:7.2f} {k}")
        if k=="assistant" and "tool_use" in r:
            c=re.search(r'"code":"((?:[^"\\]|\\.)*)"',r); print(f"{t:7.2f} CODE",json.loads('"'+c[1]+'"')[:1800] if c else r[:300])
        if k=="user": print(f"{t:7.2f} BACK",r[:900])
        continue
    print(f"{t:7.2f}",r[:500])
