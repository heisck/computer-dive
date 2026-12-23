"""How quickly a real model gets through work in a window that isn't ours: steps, seconds, clicks. Uses the AI subscription (a minute or so a run).
   speed.py boards | threads | cards | moles  [chrome | firefox] [model] [effort]"""
from chain import *
what, which, model, effort = (sys.argv[1:] + ["boards", "chrome", "claude-sonnet-5-6", "low"][len(sys.argv) - 1:])[:4]
TASKS = {"boards": ("board.html", "board 1", "Play the picture game in this window to the end. What is the word it gives you?", "won"),
         "threads": ("threads.html", "threads", "Open a new thread in the mobile app project and send this message: the login button is cut off on small phones", "sent to"),
         "cards": ("cards.html", "cards", "Drag every card onto the slot with its number", "sorted"),
         "moles": ("../game.html?targets", "game", "Play this for fifteen seconds: hit the red discs, as many as you can", "hits")}
page, first, ask, last = TASKS[what]
c = Core("--no-ui", "--no-voice", "--model", model, "--effort", effort); p = other(which, (REPO / "tests/pages" / page.split("?")[0]).resolve().as_uri() + page[len(page.split("?")[0]):]); title(first)
c.ask({"t": "go", "code": f"window('maximize', '{first}')"}); time.sleep(6)
shown = []; c.ui._sock = None
import threading
def watch():
    try:
        for l in c.ui:
            m = json.loads(l)
            if m.get("t") in ("say", "goal") and m.get("text"): shown.append((m["t"], m["text"]))
    except Exception: pass
threading.Thread(target=watch, daemon=True).start()
t = time.time(); r = c.say(ask, limit=170)[-1]; took = time.time() - t
end = [w["title"] for w in windows()]; ok = any(last in x for x in end)
print("ok  " if ok else "FAIL", f"{what} in {which}, {model} {effort}: {took:.1f} s, {r.get('steps')} turns of the model, first act after {r.get('first_act_ms')} ms, {len(r.get('acts') or [])} acts |", [x for x in end if last in x or first[:5] in x][:1], "|", shown)
p.terminate(); c.close(); print("ALL PASSED 0" if ok else "FAILED 1"); sys.exit(not ok)
