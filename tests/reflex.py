"""Real-time play through real screen capture and real input. Latency is measured by the game page itself."""
from lib import *
c = Core("--no-model", "--no-ui", "--no-voice", url="about:blank"); print(c.ready); fails = 0
G = (REPO / "tests/game.html").as_uri()
def play(q, code, sec):
    print(c.act({"do": "open", "on": G + q})[0]); time.sleep(.5)
    r = c.ask({"t": "reflex", "code": code, "seconds": sec}); t = c.look()["r"].splitlines()[0]; print(q, r[0]["r"], "\n   page says:", t); return t
t = play("?targets", "let last=0;function frame(s,io){const b=s.find('#ff3b30',{tol:40,min:100});if(b&&s.t-last>90){io.click(b.cx,b.cy);last=s.t}}", 10)
fails += int(t.split("hits ")[1].split()[0]) < 15
t = play("?catch", "function frame(s,io){const l=s.all('#ffcc00',{tol:40,min:60}).sort((a,b)=>b.cy-a.cy)[0];if(l)io.move(l.cx,s.y+580)}", 12)
fails += int(t.split("lost ")[1].split()[0]) > 1
t = play("?catch&keys", "let h=null;function go(io,k){if(h===k)return;if(h)io.up(h);if(k)io.down(k);h=k}function frame(s,io){const l=s.all('#ffcc00',{tol:40,min:60}).sort((a,b)=>b.cy-a.cy)[0],p=s.find('#2f80ff',{tol:40,min:200});if(!l||!p)return go(io,null);const d=l.cx-p.cx;go(io,Math.abs(d)<65?null:d<0?'left':'right')}", 10)
fails += int(t.split("lost ")[1].split()[0]) > 3
c.act({"do": "open", "on": "data:text/html,<title>0</title><body style='height:100vh;margin:0' onmousedown='document.title=%2B%2Bn'><script>n=0</script>"}); time.sleep(.5); t0 = time.time()
r = c.ask({"t": "reflex", "code": "function frame(s,io){for(let i=0;i<40;i++)io.click(400,500)}", "seconds": 5}); took = time.time() - t0; n = int(c.look()["r"].split(" — ")[0]); print(f"clicking as fast as it goes: {n} in 5 s, over after {took:.1f} s", r); fails += n < 300 or took > 5.6
r = c.ask({"t": "reflex", "code": "function frame(s,io){io.click(30,9000)}", "seconds": 3}); print("a click outside:", r[0]); fails += r[0]["ok"] or "outside the play area" not in r[0]["r"]
r = c.ask({"t": "reflex", "code": "function frame(s,io){while(true){}}", "seconds": 3}); print("runaway code:", r[0]); fails += r[0]["ok"]
r = c.ask({"t": "reflex", "code": "let x = ;", "seconds": 3}); print("bad code:", r[0]); fails += r[0]["ok"]
# One that comes as the one before it is ending is run all the same.
lost = sum("ended just now" in c.ask({"t": "reflex", "code": "function frame(s,io){%s}" % ("throw 1" if i % 2 else "io.stop()"), "seconds": 3})[0]["r"] for i in range(40))
print(f"back to back: {lost} of 40 refused"); fails += lost > 0
c.close(); print("FAILED" if fails else "ALL PASSED", fails); sys.exit(bool(fails))
