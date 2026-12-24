"""listen.py <model> <1|2|12|4> [-v]     4: rules of the user's own, and sounds; 5: our name (two and a half minutes)
Speech as it reaches the core, word by word while it is being said, with the real models: halting in any words, changing course,
talk in the room, and unfinished sentences. No audio: words arrive at speaking pace (about 0.3 s each)."""
import threading
from lib import *
c = Core("--model", sys.argv[1] if len(sys.argv) > 1 else "sonnet", "--no-ui", "--no-voice", url=(REPO / "tests/counter.html").as_uri()); print(c.ready); fails = 0
t0 = time.perf_counter(); T = lambda: round((time.perf_counter() - t0) * 1000); log = []; says = []
w = c.connect("ctl"); w.write('{"t":"watch"}\n'); w.flush()
def reader(f, to):
    for l in f: to.append((T(), json.loads(l)))
threading.Thread(target=reader, args=(w, log), daemon=True).start(); threading.Thread(target=reader, args=(c.ui, says), daemon=True).start()
v = c.connect("voice"); utt = 0
def send(m): v.write(json.dumps(m) + "\n"); v.flush()
def speak(text, pieces=None):
    """pieces: clauses sent while still talking; the default is one, at the end. Returns when the first word began and the last ended."""
    global utt; utt += 1; pieces = pieces or [text]; words = []; a = T()
    for i, p in enumerate(pieces):
        for x in p.split(): time.sleep(.3); words.append(x); send({"t": "partial", "utt": utt, "text": " ".join(words)})
        send({"t": "clause", "utt": utt, "seq": i, "text": p, "final": i == len(pieces) - 1})
    return a, T()
def page(): return c.look()["r"]
def count(): return int(next(l for l in page().splitlines() if l.startswith("- count")).split()[3])
def check(n, good, *x): global fails; fails += not good; print("ok  " if good else "FAIL", n, *x, flush=True)
def after(t, kind): return [(at, m) for at, m in log if at >= t and m["t"] == kind]
def until(f, s=15):
    end = time.time() + s
    while time.time() < end:
        if (r := f()): return r
        time.sleep(.02)
def replies(t): return " ".join(m["text"] for at, m in says if at >= t and m["t"] == "say")
JOB = "press plus forty times and wait half a second after each press"  # at full speed it is over before anyone can object
part = sys.argv[2] if len(sys.argv) > 2 else "12"
for words in ["no no no no no", "halt halt", "ah leave it I've changed my mind"][2 if "3" in part else 0:] if "1" in part or "3" in part else []:
    speak(JOB); until(lambda: count() >= 2); a, e = speak(words); h = until(lambda: after(a, "halted"), 6)
    time.sleep(.6); n = count(); time.sleep(2.5); m = count(); r = replies(a)
    check(f'halted by "{words}"', bool(h) and n == m, f"{h and h[0][0] - a} ms after the first word, {h and h[0][0] - e} ms after the last; count {n} → {m}", repr(r)); 
    until(lambda: not c.ask({"t": "busy"})[0]["busy"]); c.act({"do": "click", "on": "reset"})
if "2" in part or "3" in part:
    speak(JOB); until(lambda: count() >= 2); a, _ = speak("did you eat already there's rice in the kitchen"); n = count(); time.sleep(4)
    check("room talk doesn't disturb the work", count() > n and not after(a, "halted"), n, "→", count(), repr(replies(a)))
if "2" in part:
    a, _ = speak("no wait press reset and then type banana in the box"); ok = until(lambda: '"banana"' in page(), 12); time.sleep(1); check("changes course", bool(ok) and count() < 3, count(), T() - a, "ms", repr(replies(a)))
    until(lambda: not c.ask({"t": "busy"})[0]["busy"]); a = T(); speak("I told him the match starts at nine tonight"); time.sleep(2); check("room talk while idle", not after(a, "turn") and bool(after(a, "ignored")) and not replies(a))
    a, e = speak("", ["press reset", "then press plus three times", "and write mango in the box"]); ok = until(lambda: '"mango"' in page() and count() == 3, 12); check("acts on pieces as they come", bool(ok), count(), f"{T() - e} ms after the last word", repr(replies(a)))
    until(lambda: not c.ask({"t": "busy"})[0]["busy"]); a, _ = speak("", ["okay so I want you to"]); time.sleep(3); check("says nothing about an unfinished sentence", not replies(a), repr(replies(a)))
if "4" in part:
    free = lambda: until(lambda: not c.ask({"t": "busy"})[0]["busy"])
    def said(text, s=12): speak(text); time.sleep(.6); free(); return count()
    def snap(sound="finger snap"): send({"t": "sound", "sound": sound}); time.sleep(.4)
    a = T(); speak("whenever I snap my fingers I want you to press plus"); until(lambda: after(a, "turn"), 20); free(); n = count(); snap(); snap(); snap("clap"); m = count()
    check("a snap presses, without the model", m == n + 2, n, "→", m, repr(replies(a)))
    a = T(); speak("write kiwi in the box"); until(lambda: '"kiwi"' in page(), 12); snap(); check("snaps go on beside other work", count() == m + 1 and '"kiwi"' in page(), count())
    free(); a = T(); speak("okay forget about the snapping"); until(lambda: after(a, "turn"), 20); free(); n = count(); snap(); check("and stop when told", count() == n, n, "→", count(), repr(replies(a)))
    a = T(); speak("I'm talking to other people as well so from now on only listen when I say number one first"); until(lambda: after(a, "turn"), 20); free()
    c.act({"do": "click", "on": "reset"}); n = said("press plus"); check("not without number one", n == 0, n, repr(replies(a)))
    speak("number one press plus"); ok = until(lambda: count() == 1, 12); check("with number one", bool(ok), count()); free()
    a = T(); speak("number one you can listen to everything again"); until(lambda: after(a, "turn"), 20); free(); speak("press plus"); ok = until(lambda: count() == 2, 12); check("as before again", bool(ok), count(), repr(replies(a)))
if "5" in part:
    free = lambda: until(lambda: not c.ask({"t": "busy"})[0]["busy"]); home = lambda: (free(), c.act({"do": "click", "on": "reset"}))
    a = T(); speak("from now on only listen to what has my name for you CK in it because others are talking here"); until(lambda: after(a, "turn"), 20); home()
    for words in ["siki press plus", "please press plus C K", "press sicky the plus button"]:
        a, e = speak(words); ok = until(lambda: count() == 1, 12); check(f'our name gets "{words}" through', bool(ok), f"{T() - e} ms", repr(replies(a))); home()
        until(lambda: False, 31)   # what comes right after our name needs none
        if words.startswith("siki"): a, _ = speak("press plus"); time.sleep(5); check("without it nothing is done", count() == 0, count(), repr(replies(a))); a, e = speak("CK I said"); ok = until(lambda: count() == 1, 12); check("said afterwards it brings back what was left out", bool(ok), count(), f"{T() - e} ms"); home(); until(lambda: False, 31)
ms = sorted(m["ms"] for _, m in log if m["t"] == "heard"); print(f"judging: {len(ms)}x p50 {pct(ms,.5)} p95 {pct(ms,.95)} ms")
if "-v" in sys.argv: [print("  ", at, m) for at, m in log if m["t"] != "turn"]
c.close(); print("FAILED" if fails else "ALL PASSED", fails); sys.exit(bool(fails))
