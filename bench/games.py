#!/usr/bin/env python3
"""The real model plays each kind of game of tests/game.html once with each build: how far it got, how many turns it took, how many pictures it asked for or was sent. Uses the AI subscription.
OTHER=/path/to/old/dive scripts/headless.sh python3 bench/games.py [old|new ...] [GAME ...]"""
import sys, pathlib; repo = pathlib.Path(__file__).resolve().parent.parent; sys.path.insert(0, str(repo / "tests"))
args = sys.argv[1:]; sys.argv = sys.argv[:1]
from lib import *
import lib, re, threading
GAMES = {"jump": "Play this running game for me: up arrow jumps. Get as far as you can, at least 60 m; reload the page for another try if it is over.", "bat": "Play this ball game for me with the arrow keys or the mouse. Hit the ball at least 25 times; reload the page for another try if all balls are gone.",
         "maze": "Play this maze game for me with the arrow keys: collect the dots, don't get caught. Collect all of them if you can; reload the page for another try if you are caught.", "pieces": "Play this falling pieces game for me with the arrow keys: left, right, up turns, down drops. Clear at least 3 rows; reload the page for another try if it is over."}
BEST = {"jump": r"at (\d+) m", "bat": r"hits (\d+)", "maze": r"dots (\d+)", "pieces": r"rows (\d+)"}
def used():
    r = subprocess.run(["cswap", "list"], capture_output=True, text=True, env={k: v for k, v in os.environ.items() if not k.startswith("XDG_")}).stdout; m = re.search(r"\(active\).*?5h:\s*(\d+)%", r, re.S); return int(m[1]) if m else 100
bins = {"old": pathlib.Path(os.environ["OTHER"]), "new": lib.BIN}; LIMIT = int(os.environ.get("LIMIT", 150))
for game in [a for a in args if a in GAMES] or list(GAMES):
    for which in [a for a in args if a in bins] or list(bins):
        if used() >= 50: print("half of the allowance is used: stopped"); sys.exit()
        lib.BIN = bins[which]; logs = pathlib.Path(os.environ["XDG_STATE_HOME"], "computer-dive/sessions"); had = set(logs.glob("*.jsonl")); c = Core("--no-ui", "--no-voice", env={"DIVE_LEARN": "off"}); c.act({"do": "open", "on": (repo / "tests/game.html").as_uri() + "?" + game + "&ready"}); best, over = [0], threading.Event()
        def follow():
            while not over.is_set():
                if m := re.search(BEST[game], c.look()["r"].split("\n")[0]): best.append(int(m[1]))
                time.sleep(.3)
        th = threading.Thread(target=follow); th.start(); t = time.time(); stop = threading.Timer(LIMIT, lambda: c.ask({"t": "stop"}, limit=5)); stop.start(); out = c.say(GAMES[game], limit=LIMIT + 60)
        # `-` leaves the play to its program, which goes on, and the model hears when it ends: until the time is up.
        while (([v for v in out if v.get("t") == "turn"] or [{}])[-1].get("reply") or "-").strip() == "-" and time.time() - t < LIMIT: time.sleep(1)
        took = time.time() - t; stop.cancel(); over.set(); th.join()
        turn = [v for v in out if v.get("t") == "turn"]; log = "\n".join(p.read_text() for p in set(logs.glob("*.jsonl")) - had); c.close()
        code = re.findall(r'"name":"mcp__pc__go"', log); given = len(re.findall(r'\(picture\)|"type":"image"', log)); asked = len(re.findall(r"picture\(", log)); plays = len(re.findall(r"reflex\(", log))
        print(f"{game:7}{which}: best {max(best):4} | {took:4.0f} s | turns {sum(v.get('steps', 0) for v in turn)} | programs {len(code)} | pictures sent {given}, asked for {asked} | reflexes {plays} | ended: {(turn or [{}])[-1].get('reply', '')[:120]!r}", flush=True)
        if d := os.environ.get("KEEP"): pathlib.Path(d, f"{game}-{which}.jsonl").write_text(log)
