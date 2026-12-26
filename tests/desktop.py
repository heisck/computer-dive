"""Native GTK apps: read by accessibility, pressed and typed into."""
import subprocess
from lib import *
c = Core("--no-model", "--no-ui", "--no-voice"); print(c.ready); fails = 0
def show(r): global fails; fails += any(not x["ok"] for x in r); [print("  ", x) for x in r]
show(c.act({"do": "open", "on": "Text Editor"})); time.sleep(1); c.ask({'t': 'shot', 'path': os.environ["XDG_RUNTIME_DIR"] + '/desk.jpg'}); print(c.look()["r"][:1800])
show(c.act({"do": "type", "text": "Hello from Computer Dive — é €", "append": True})); time.sleep(.2); l = c.look(); print(l["ms"], l["r"][:900]); fails += "Hello from Computer Dive — é €" not in l["r"]
show(c.act({"do": "key", "text": "ctrl+t"})); time.sleep(.4); print(c.look()["r"][:900])
v = [c.look()["ms"] for _ in range(20)]; print(f"desktop look: p50 {pct(v,.5)} p95 {pct(v,.95)} ms")
c.close(); print("FAILED" if fails else "ALL PASSED", fails); sys.exit(bool(fails))
