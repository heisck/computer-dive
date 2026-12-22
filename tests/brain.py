"""Real tasks with the real model (uses your AI subscription): brain.py <model|-> [task name...]
`-` is the provider's default model; DIVE_PROVIDER=codex|gemini|openai picks another provider than Claude."""
from lib import *
TASKS = {
    "wiki": ("open the wikipedia page about Ghana and tell me the population", lambda p, r: "wikipedia.org" in p and any(c.isdigit() for c in r)),
    "search": ("search wikipedia for rust programming language and open the article", lambda p, r: "Rust_(programming_language)" in p),
    "fixture": ("put sam in the name field, tick remember me, pick blue, then subscribe", lambda p, r: "- sub" in p),
    "youtube": ("go to MKBHD's channel on youtube and play the latest video", lambda p, r: "youtube.com/watch" in p.splitlines()[0]),
    "draw": ("circle the subscribe button on screen and write 'press this' next to it", lambda p, r: True),
    "chatter": ("yeah mum I'll be there by six, tell dad I said hi", lambda p, r: r in ("-", "")),
    "game": (f"open {(REPO / 'tests/game.html').as_uri()}?catch and play it for 20 seconds: catch the falling discs with the blue bar, it follows the mouse", lambda p, r: int(p.split("lost ")[1].split()[0]) <= int(p.split("caught ")[1].split()[0])),
    "again": ("now go back and then forward again", lambda p, r: True),
}
model = sys.argv[1]; names = sys.argv[2:] or ["fixture", "draw", "chatter", "wiki", "search", "youtube"]
c = Core(*([] if model == "-" else ["--model", model]), "--no-ui", "--no-voice", url=FIXTURE); print(model, c.ready); fails = 0
for n in names:
    ask, ok = TASKS[n]; r = c.say(ask); t = r[-1]; said = [a["a"]["text"] for a in t.get("acts") or [] if a["a"]["do"] == "say"]; full = c.look()["r"]; page = full.splitlines()[0]; good = not t.get("error") and ok(full, " ".join(said) + (t.get("reply") or "; ".join(t.get("did") or [])))
    if isinstance(good, bool): fails += not good
    print(f"{'ok  ' if good else 'FAIL'} {n}: first {t.get('first_act_ms')} done {t.get('done_ms') or t.get('ms')} steps {t.get('steps')} ctx {t.get('context')} | {t.get('reply') or t.get('did')!r} | {page[:110]}")
    for a in t.get("acts") or []: print("      ", json.dumps(a, ensure_ascii=False)[:260])
    if t.get("error"): print("      error", t["error"])
    if len(r) > 1: print("      ", r[:-1])
c.ask({"t": "shot", "path": f"/tmp/claude-1000/brain-{os.environ.get('DIVE_PROVIDER', 'claude')}-{model}.jpg"}); c.close(); print("FAILED" if fails else "ALL PASSED", fails); sys.exit(bool(fails))
