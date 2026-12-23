"""How long after the first word the work begins, with the real models: ahead.py [on|off] [rounds]     off: the voice part doesn't hand over what is certain when asked, so only
whole clauses arrive. Words at speaking pace, cut into clauses by the voice part's own rules; a word is certain two words later. No audio. Uses the AI subscription."""
import threading
from lib import *
sys.path.insert(0, str(REPO / "voice")); from dive_text import FILLER, HANGING, clause_text, find_boundary, is_hanging, words_from_text
on = "off" not in sys.argv; rounds = int(next((a for a in sys.argv[1:] if a.isdigit()), 1))
SAY = [("press reset on this page because I would like to begin again with the whole thing from zero", lambda n, t: n == 0),
       ("write the word mango in the box down there because that is the fruit my sister likes best of all", lambda n, t: "mango" in t),
       ("press plus four times on that counter so that we have something to begin with when the others get here", lambda n, t: n == 4),
       ("write apple in the box oh wait sorry what I meant to say was that it should be orange", lambda n, t: "orange" in t and "apple" not in t),
       ("I was wondering whether you could press reset for me and write kiwi in the box while you are at it", lambda n, t: n == 0 and "kiwi" in t)]
c = Core("--no-ui", "--no-voice", "--model", "sonnet", url=(REPO / "tests/counter.html").as_uri()); fails = 0; t0 = time.time(); T = lambda: time.time() - t0
v, w, lock = c.connect("voice"), c.connect("ctl"), threading.Lock(); w.write('{"t":"watch"}\n'); w.flush(); acts, log = [], []; S = dict(utt=0, words=[], sent=0)
def send(**m): v.write(json.dumps(m) + "\n"); v.flush()
def clause(n, final, **k):
    part = S["words"][S["sent"]:n]; S["sent"] = n; send(t="clause", utt=S["utt"], text=clause_text(part), final=final, **k)
def listen():
    for l in v:
        m = json.loads(l)
        if on and m["t"] == "cut" and m["utt"] == S["utt"]:
            with lock:
                n = len(S["words"]) - 2
                while n > S["sent"] and S["words"][n - 1].norm in HANGING | FILLER: n -= 1
                if n - S["sent"] > 2 and not is_hanging(S["words"][S["sent"]:n]): clause(n, False, cut=True)
threading.Thread(target=listen, daemon=True).start()
threading.Thread(target=lambda: [log.append((T(), json.loads(l))) for l in w], daemon=True).start()
def ui():
    for l in c.ui:
        m = json.loads(l)
        if m["t"] == "cursor" and m.get("act") in ("click", "type"): acts.append(T())
threading.Thread(target=ui, daemon=True).start()
def speak(text):
    all_ = words_from_text(text); S.update(utt=S["utt"] + 1, words=[], sent=0); a = T()
    for x in all_:
        time.sleep(.3)
        with lock:
            S["words"].append(x); send(t="partial", utt=S["utt"], text=" ".join(y.text for y in S["words"]))
            if (b := find_boundary(S["words"], S["sent"], len(S["words"]) - 2)): clause(b, False)
    time.sleep(.45)
    with lock: clause(len(S["words"]), True)
    return a, T()
def state(): r = c.look()["r"]; return int(next(l for l in r.splitlines() if l.startswith("- count")).split()[3]), r
busy = lambda: c.ask({"t": "busy"})[0]["busy"]
got = []
for text, good in SAY * rounds:
    a, e = speak(text); time.sleep(.5); end = time.time() + 20
    while time.time() < end and busy(): time.sleep(.1)
    first = next((x for x in acts if x >= a), None); n, page = state(); ok = good(n, page); fails += not ok
    turns = sum(m["t"] == "turn" for at, m in log if at >= a); got.append((first - a if first else 99, T() - e)); sent = [round(at - a, 1) for at, m in log if at >= a and m["t"] == "heard" and m["as"] in ("Go", "You")][:1]; print("ok  " if ok else "FAIL", f"first yes {sent} first act {got[-1][0]:.1f} s after the first word (said in {e - a:.1f} s), {turns} turns, count {n} | {text[:60]}", flush=True); time.sleep(.5)
x = sorted(g[0] for g in got); print("early start", "on" if on else "off", f"| first word to first act: median {pct(x, .5):.1f} s, all {[round(i, 1) for i in x]}"); c.close(); print("FAILED" if fails else "ALL PASSED", fails); sys.exit(bool(fails))
