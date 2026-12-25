"""`cancel()` ends the program before it, whatever it is at, within a tenth of a second, and the new one starts at once. No model: cancel.py"""
import threading
from lib import *
c = Core("--no-model", "--no-ui", "--no-voice", url=FIXTURE)
def go(code, out, key):
    t = time.time(); r = c.ask({"t": "go", "code": code}, limit=60); out[key] = (t, time.time(), r[0]["r"].split("<screen>")[0])
bad = 0
GAME = 'reflex("function frame(s,io){io.click(s.x+200+(s.t%100),s.y+300)}", {seconds: 20})'
BUSY = 'reflex("function frame(s,io){while(true){}}", {seconds: 20})'
for name, first in (("a game program", GAME), ("a game program that never yields", BUSY), ("a wait", "wait(20000)"), ("a wait for text", 'wait("no such words", 20000)'),
                    ("a script in the page", "page(() => new Promise(r => setTimeout(r, 20000)))"), ("a command", "run('sleep 20')"), ("a loop", "for (;;) see()")):
    c.act({"do": "script", "text": "window.N=0;addEventListener('mousedown',()=>N++,true)"})
    o = {}; a = threading.Thread(target=go, args=(first, o, "a")); a.start(); time.sleep(1.5)
    sent = time.time(); go('cancel();\nlog("at", run("date +%s.%N"))', o, "b"); a.join()
    started = float(o["b"][2].split("at ")[1].split()[0]) - sent; ended = o["a"][1] - sent
    n = c.act({"do": "script", "text": "return N"})[0]["r"]; time.sleep(.4); later = c.act({"do": "script", "text": "return N"})[0]["r"]
    # The first answer comes with a look at the screen, so the next program's first step says better when it was over.
    ok = started < .2 and "ended" in o["a"][2] and n == later
    bad += not ok; print("ok  " if ok else "FAIL", name, f"| the next program began {started*1000:.0f} ms after cancel was sent; clicks after it: {'none' if n == later else n + ' then ' + later}", "" if ok else o["a"][2][:200], flush=True)
c.close(); print("FAILED" if bad else "ALL PASSED", bad); sys.exit(bool(bad))
