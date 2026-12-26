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
# A long line being drawn is let go where it has got to.
c.act({"do": "script", "text": "window.U=0;window.M=0;addEventListener('mouseup',()=>U=Date.now(),true);addEventListener('mousemove',e=>{if(e.buttons)M++},true)"})
o = {}; a = threading.Thread(target=go, args=("drag(Array.from({length: 1500}, (_, i) => `${200 + i % 400},${300 + (i >> 4) % 200}`))", o, "a")); a.start(); time.sleep(2)
before = c.act({"do": "script", "text": "return M"})[0]["r"]
sent = time.time(); go('cancel()', o, "b"); a.join(); up = float(c.act({"do": "script", "text": "return U"})[0]["r"].split()[-1]) / 1000 - sent
ok = before.split()[-1] != "0" and 0 < up < .2; bad += not ok; print("ok  " if ok else "FAIL", f"a long drag | the button came up {up*1000:.0f} ms after cancel was sent", "" if ok else before + o["a"][2][:200])
# What a sound set off, in the middle of a waiting program or on its own.
mic = c.connect("voice")
def clap(): mic.write(json.dumps({"t": "voice", "speaking": False}) + "\n" + json.dumps({"t": "sound", "sound": "clap"}) + "\n"); mic.flush()
go('when("clap", () => { for (;;) { wait(50); run("date +%s.%N >> ~/ticks") } })', {}, "set")
def ticks(): return c.ask({"t": "go", "code": 'log(run("wc -l < ~/ticks 2>/dev/null || echo 0"))'}, limit=20)[0]["r"].split("<done>")[1].split()[0]
for name, first in (("what a sound set off on its own", None), ("what a sound set off in a waiting program", "wait(20000)")):
    o = {}
    if first: a = threading.Thread(target=go, args=(first, o, "a")); a.start(); time.sleep(1)
    clap(); time.sleep(1.5)
    sent = time.time(); go('cancel();\nlog("at", run("date +%s.%N"))', o, "b")
    started = float(o["b"][2].split("at ")[1].split()[0]) - sent; n = ticks(); time.sleep(.6); later = ticks()
    ok = started < .2 and n == later and n != "0"; bad += not ok; print("ok  " if ok else "FAIL", name, f"| the next program began {started*1000:.0f} ms after cancel was sent; went on: {n} then {later}", flush=True)
    if first: a.join()
    c.ask({"t": "go", "code": 'run("rm -f ~/ticks")'}, limit=20)
c.close(); print("FAILED" if bad else "ALL PASSED", bad); sys.exit(bool(bad))
