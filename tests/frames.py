"""Frames from other sites: reading, clicking, typing, refusing card fields, and controls that a page draws again. No model: frames.py"""
import re, sys, threading, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from lib import *
got = []
class Web(BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def do_GET(self):
        page = PAGES.get(self.path.split("?")[0], ""); got.append(self.path)
        self.send_response(200); self.send_header("content-type", "text/html"); self.end_headers(); self.wfile.write(page.encode())
one, two = (ThreadingHTTPServer(("127.0.0.1", 0), Web) for _ in range(2))
for s in (one, two): threading.Thread(target=s.serve_forever, daemon=True).start()
A, B = one.server_port, two.server_port   # localhost and 127.0.0.1 are different sites; two ports of one are the same site
tell = lambda what: f"fetch('/did?{what}')"
PAGES = {
    "/": f"""<title>News</title><h1>Headlines</h1><button onclick="{tell('story')}">Read the story</button>
        <iframe src="http://127.0.0.1:{B}/cookies" style="position:fixed;left:0;top:60px;width:600px;height:260px;background:#fff"></iframe>""",
    "/cookies": f"""<title>Consent</title><p>We value your privacy</p><button onclick="{tell('accept')}">Accept all</button><button onclick="{tell('reject')}">Reject all</button>""",
    "/shop": f"""<title>Checkout</title><h1>Pay</h1><div style="height:1500px">Your basket</div><iframe src="http://127.0.0.1:{B}/card" style="width:500px;height:220px"></iframe><div style="height:900px"></div>""",
    "/card": f"""<title>Card</title><input aria-label="Name on card" value="old name" oninput="{tell("name='+encodeURIComponent(this.value)+'")}"><input aria-label="Card number" autocomplete="cc-number" value="4111111111111111">
        <iframe src="http://localhost:{A}/deep" style="width:300px;height:60px"></iframe>""",
    "/deep": f"""<title>Deep</title><button onclick="{tell('deep')}">Use saved card</button>""",
    "/near": f"""<title>Same site</title><iframe src="http://localhost:{B}/cookies" style="width:500px;height:200px"></iframe>""",
    "/list": """<title>List</title><div id=l></div><script>const d=()=>l.innerHTML='<button onclick="fetch(\\'/did?save\\');d()">Save</button><button>Share</button>';d();setInterval(d,300)</script>""",
    "/did": ""}
bad = 0
def check(name, ok, said=""):
    global bad; bad += not ok; print("ok  " if ok else "FAIL", name, "|", str(said)[:330], flush=True)
def did(what, limit=2):
    end = time.time() + limit
    while time.time() < end:
        if any(what in p for p in got): return True
        time.sleep(.02)
    return False
c = Core("--no-model", "--no-ui", "--no-voice"); go = lambda p: (c.act({"do": "open", "on": f"http://localhost:{A}{p}"}), time.sleep(.5))
r = lambda *a: [(x["ok"], x["r"], x["ms"]) for x in c.act(*a)]
go("/"); seen = c.look()["r"]
check("a frame from another site is read", "Accept all" in seen and "We value your privacy" in seen and "[in a frame from 127.0.0.1" in seen, seen)
check("what it covers is not offered as if it were free", 'button "Read the story"' not in seen, seen)
x = r({"do": "click", "on": "Read the story", "ms": 300}); check("and is said to be covered", not x[0][0] and "frame" in x[0][1], x)
x = r({"do": "click", "on": "Accept all"}); check("a click by name lands in it", x[0][0] and did("accept"), x)
n = re.search(r'(\d+) button "Reject all"', seen); x = r({"do": "click", "on": n[1]}); check("and by number", x[0][0] and did("reject"), (n[1], x))
go("/shop"); x = r({"do": "type", "on": "Name on card", "text": "Ama Mensah"}); check("typing reaches a frame further down, and replaces what was there", x[0][0] and did("name=Ama%20Mensah"), (x, got[-1]))
x = r({"do": "type", "on": "Card number", "text": "4242"}); check("card fields stay the user's", not x[0][0] and "card" in x[0][1], x)
seen = c.look()["r"]; check("and are never read out", "4111" not in seen and "•••" in seen, seen)
x = r({"do": "click", "on": "Use saved card"}); check("a frame inside a frame", x[0][0] and did("deep"), x)
got.clear(); go("/near"); x = r({"do": "click", "on": "Accept all"}); check("a frame from the same site's other address", x[0][0] and did("accept"), x)
x = r({"do": "read", "on": "privacy"}); check("read looks inside too", "value your privacy" in x[0][1], x)
go("/list"); n = re.search(r'(\d+) button "Save"', c.look()["r"])[1]; time.sleep(.7)
x = r({"do": "click", "on": n}); check("a control drawn again is still the same one", x[0][0] and did("save"), x)
t = r({"do": "click", "on": "Nothing like this", "ms": 300}); check("what isn't there is still said to be missing in time", not t[0][0] and t[0][2] < 700, t)
c.close(); print("FAILED" if bad else "ALL PASSED", bad); sys.exit(bool(bad))
