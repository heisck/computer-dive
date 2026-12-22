"""Tic-tac-toe drawn on the screen and played by talking, then a question that needs the terminal. play.py <model>
Writes what was drawn to /tmp/claude-1000/ttt.svg-like JSON for viewing."""
import threading
from lib import *
c = Core("--model", sys.argv[1] if len(sys.argv) > 1 else "sonnet", "--no-ui", "--no-voice", url="about:blank"); print(c.ready); fails = 0
says = []; t0 = time.perf_counter(); T = lambda: round((time.perf_counter() - t0) * 1000)
def reader():
    for l in c.ui: says.append((T(), json.loads(l)))
threading.Thread(target=reader, daemon=True).start(); v = c.connect("voice"); utt = 0
def tell(text):
    global utt; utt += 1; words = []
    for x in text.split(): time.sleep(.3); words.append(x); v.write(json.dumps({"t": "partial", "utt": utt, "text": " ".join(words)}) + "\n"); v.flush()
    a = T(); v.write(json.dumps({"t": "clause", "utt": utt, "seq": 0, "text": text, "final": True}) + "\n"); v.flush(); time.sleep(.3); end = time.time() + 25
    # Judged first, so it may start a second or two after the words; done is when it has been idle for a while since then.
    idle = None; began = False
    while time.time() < end:
        busy = c.ask({"t": "busy"})[0]["busy"]; began |= busy; idle = None if busy else idle or time.time()
        if idle and time.time() - idle > (.5 if began else 6): break
        time.sleep(.05)
    new = [(at - a, m) for at, m in says if at >= a and m["t"] in ("draw", "erase", "say")]; draws = [x for x in new if x[1]["t"] == "draw"]
    words = " ".join(m["text"] for _, m in new if m["t"] == "say")
    print(f'"{text}": first ink {draws[0][0] if draws else None} ms, last {draws[-1][0] if draws else None} ms, {len(draws)} shapes, done {T() - a} ms, said {words!r}', flush=True)
    return draws, words
def check(n, good): global fails; fails += not good; print("ok  " if good else "FAIL", n, flush=True)
d, _ = tell("let's play tic tac toe, draw the board on my screen, I'm zero and you are X, I'll start"); check("board drawn", len(d) >= 1)
for move in ["okay I'm zero top left corner", "now zero in the bottom right", "mm put mine middle right"]:
    d, w = tell(move); check("my O and its X", len(d) >= 2)
d, w = tell("how much free space do I have on this laptop"); check("answered from the terminal", any(ch.isdigit() for ch in w))
json.dump([m for _, m in says if m["t"] in ("draw", "erase")], open("/tmp/claude-1000/ttt.json", "w")); c.close(); print("FAILED" if fails else "ALL PASSED", fails); sys.exit(bool(fails))
