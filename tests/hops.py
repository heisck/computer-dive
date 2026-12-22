"""hops.py <studio|shops|desk> [seed]: jobs that go from page to page: new tabs, small windows, dialogs, another app, and back.
Names, order and places change with the seed. What was done is taken from the pages and files, not from what the model says.
Beside each time stands a person's, worked out with the keystroke-level model (Card, Moran & Newell 1980): a practised one who knows
the way already, reads nothing and makes no mistake, so a low estimate, not a measurement.
    scripts/headless.sh python3 tests/hops.py studio     # the real model (your AI subscription), about a minute"""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import random, threading
from lib import *
part = sys.argv[1]; seed = int(sys.argv[2]) if len(sys.argv) > 2 else int(time.time()); R = random.Random(seed)
KEY, POINT, PRESS, HAND, THINK = .28, 1.1, .2, .4, 1.35
click = THINK + POINT + PRESS; keys = lambda n: HAND + n * KEY + HAND
told = []; pages = {}
class Web(BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def do_GET(self):
        time.sleep(random.uniform(.08, .4)); b = pages.get(self.path.split("?")[0].lstrip("/")); self.send_response(200 if b else 404); self.send_header("content-type", "text/html; charset=utf-8"); self.end_headers(); self.wfile.write(b"<!doctype html><meta charset=utf-8><style>body{font:16px system-ui;margin:28px;color:#223}a,button{margin:6px 10px 6px 0}button{padding:8px 14px}li{margin:14px 0}dialog{border:0;border-radius:12px;box-shadow:0 8px 40px #0004}</style>" + (b or "nothing here").encode())
    def do_POST(self): told.append((time.time(), json.loads(self.rfile.read(int(self.headers["content-length"]))))); self.send_response(204); self.end_headers()
web = ThreadingHTTPServer(("127.0.0.1", 0), Web); threading.Thread(target=web.serve_forever, daemon=True).start(); at = f"http://127.0.0.1:{web.server_address[1]}/"
TELL = "<script>const tell=(o)=>fetch('/',{method:'POST',body:JSON.stringify(o)});tell({page:document.title})</script>"
some = lambda words, n: R.sample(words.split(), n)

if part == "studio":
    files = some("Homepage Checkout Onboarding Pricing Settings Icons Newsletter Dashboard", 5); want = R.choice(files); codes = {f: f"{R.choice('KLMNPR')}{R.randrange(100, 999)}-{R.randrange(1000, 9999)}" for f in files}
    pages["files"] = "<title>Studio files</title><h1>Files</h1><ul>" + "".join(f"<li><a href='/f-{f}' target=_blank>{f}</a> <input placeholder='Note' aria-label='Note for {f}' oninput=\"tell({{note:this.value,on:'{f}'}})\"></li>" for f in files) + "</ul>" + TELL
    for f in files:
        bar = [f"<button onclick='share.showModal()'>{R.choice(['Share', 'Send out', 'Invite'])}</button>", "<button>Undo</button>", "<button>Zoom</button>"]; R.shuffle(bar)
        pages["f-" + f] = f"<title>{f} – Studio</title><div>{''.join(bar)}</div><svg width=700 height=340><rect x=20 y=20 width=300 height=200 rx=16 fill='#cde'/><circle cx=480 cy=160 r=90 fill='#fc9'/></svg><dialog id=share><h2>Let others see {f}</h2><button onclick=\"open('/c-{f}','','width=420,height=300')\">Show the code</button><button onclick='share.close()'>Close</button></dialog>" + TELL
        pages["c-" + f] = f"<title>Code</title><p>Anyone with this code can open it:<h2>{codes[f]}</h2><button onclick='window.close()'>Done</button>" + TELL
    start, ask = "files", f"Open the {want} file, get its sharing code, then come back to the list and put the code in the note next to {want}"
    good = lambda: any(m.get("note", "").strip() == codes[want] and m["on"] == want for _, m in told)
    person = click * 3 + (THINK + POINT + 2 * PRESS + keys(2)) + click * 2 + click + keys(2) + KEY   # file, share, code; copy it; back twice; the note, paste, enter
elif part == "shops":
    names = some("Alder Birch Cedar Elm Hazel Maple", 3); thing = R.choice(["lantern", "kettle", "blanket"]); price = {n: R.randrange(20, 40) for n in names}; post = dict(zip(names, R.sample(range(1, 20), 3)))
    while len({price[n] + post[n] for n in names}) < 3: price[names[0]] += 1
    best = min(names, key=lambda n: price[n] + post[n])
    pages["shops"] = "<title>Shops</title><h1>Three shops</h1>" + "".join(f"<p><a href='/s-{n}'>{n} & Co</a>" for n in names) + TELL
    for n in names:
        pages["s-" + n] = f"<title>{n} & Co</title><h1>{n} & Co</h1><p>{thing.title()}, €{price[n]} <button onclick=\"tell({{basket:'{n}'}});this.textContent='In the basket'\">Add to basket</button><p style='margin-top:{R.randrange(300, 1200)}px'><a href='/d-{n}' target=_blank>{R.choice(['Delivery', 'Postage', 'Shipping costs'])}</a>" + TELL
        pages["d-" + n] = f"<title>Costs</title><p>We send a {thing} for €{post[n]}." + TELL
    start, ask = "shops", f"Which of these shops is cheapest for the {thing} with delivery? Put it in the basket there"
    good = lambda: [m["basket"] for _, m in told if "basket" in m] == [best]
    person = 3 * (click + THINK + click + click + click) + click + click                                # each: shop, scroll, delivery, tab back, back; then the best and its button
else:
    who = some("Ama Kofi Esi Yaw Abena Kwame", 4); tel = {w: f"0{R.randrange(20, 59)} {R.randrange(100, 999)} {R.randrange(1000, 9999)}" for w in who}; want = R.choice(who); name = f"call-{R.randrange(100, 999)}.txt"
    pages["people"] = "<title>People</title><h1>People</h1>" + "".join(f"<p><a href='/p-{w}'>{w}</a>" for w in who) + TELL
    for w in who: pages["p-" + w] = f"<title>{w}</title><h1>{w}</h1><button onclick=\"this.outerHTML='<b>{tel[w]}</b>'\">Show number</button>" + TELL
    home = pathlib.Path(os.environ["DIVE_RUN_HOME"]); (home / "Documents").mkdir(parents=True, exist_ok=True)
    subprocess.run(["dbus-update-activation-environment", f"HOME={home}"], check=True)  # the save dialog must not write to the user's own folders
    start, ask = "people", f"Get {want}'s number, open the text editor and write it down there, save it in Documents as {name}, then come back to the list of people"
    good = lambda: any(re.sub(r"\D", "", f.read_text()) == re.sub(r"\D", "", tel[want]) for f in home.rglob(name)) and c.look()["r"].startswith("People")
    person = click * 2 + (THINK + POINT + 2 * PRESS + keys(2)) + THINK + keys(12) + THINK + keys(2) + THINK + keys(2 + len(name) + 10) + click * 2
import re
c = Core("--model", os.environ.get("TOUR_MODEL", "sonnet"), "--no-voice", url=at + start); print(c.ready); done = []; first = []; wrote = []
def listen():
    for l in c.ui:
        m = json.loads(l)
        if m["t"] == "cursor" and m.get("act") not in ("idle", None): first.append(time.time())
        if m["t"] == "say": wrote.append(m["text"])
def turns():
    f = c.connect("ctl"); f.write('{"t":"watch"}\n'); f.flush()
    for l in f:
        m = json.loads(l)
        if m["t"] == "turn": done.append((time.time(), m))
for t in (listen, turns): threading.Thread(target=t, daemon=True).start()
time.sleep(5); told.clear(); first.clear(); t0 = time.time(); c.ui_send({"t": "text", "text": ask})
while time.time() - t0 < 85 and not (done and not c.ask({"t": "busy"})[0]["busy"]): time.sleep(.2)
took = (done[-1][0] if done else time.time()) - t0; ok = good(); hops = [m["page"] for _, m in told if "page" in m]
print("ok  " if ok else "FAIL", part, f"seed {seed}: {took:.1f} s, a practised person about {person:.0f} s; first move {first[0] - t0 if first else -1:.1f} s; {sum(m['steps'] or 0 for _, m in done)} model steps; {len(first)} cursor moves; pages {hops}; said {wrote}", "\n   " + ask, "" if ok else "\n" + c.look()["r"][:600])
c.close(); print("FAILED" if not ok else "ALL PASSED"); sys.exit(not ok)
