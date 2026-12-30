"""Does it get better by doing? The same kind of job twice, with other words and in a new session, using the real model (your AI allowance).
learning.py form|game|wish|repair [model]. What was kept is printed."""
from lib import *
import http.server, threading
class Pages(http.server.SimpleHTTPRequestHandler):
    def __init__(self, *a): super().__init__(*a, directory=str(REPO / "tests/pages"))
    def do_POST(self): self.rfile.read(int(self.headers["Content-Length"])); self.send_response(204); self.end_headers()
    def log_message(self, *a): pass
web = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Pages); threading.Thread(target=web.serve_forever, daemon=True).start()
what = sys.argv[1]; model = sys.argv[2] if len(sys.argv) > 2 else "sonnet"; fails = 0
def check(n, good, *x): global fails; fails += not good; print("ok  " if good else "FAIL", n, *x, flush=True)
data = pathlib.Path(os.environ["XDG_DATA_HOME"], "computer-dive"); book = data / "learned.json"
def core(page): return Core("--model", model, "--no-ui", "--no-voice", url=f"http://127.0.0.1:{web.server_port}/{page}")
def job(c, text):
    t0 = time.time(); r = c.say(text)[-1]; time.sleep(.3); head = c.look()["r"]
    print(f"   {text!r}: first {r.get('first_act_ms')} done {r.get('done_ms')} ms, steps {r.get('steps', 0)} ({r.get('how') or 'model'}) {r.get('ran', '')} {r.get('reply', '')!r} {r.get('error') or ''}", *[f"\n      {x['a']} -> {x.get('r') or x.get('failed')}" for x in r.get('acts') or [] if what == 'form'], flush=True)
    return r, head, time.time() - t0
def watch(logs):
    """What the lookout and the coach said, and what they read and wrote in tokens."""
    for l in max(logs.glob("*.jsonl")).read_text().splitlines():
        v = json.loads(l); w = v["what"]
        if v["from"] == "trace" and isinstance(w, str) and w.startswith("go: "): print(f"   {v['ms'] / 1000:6.1f} s ran: {' '.join(w[4:].split())[:260]}", flush=True)
        if v["from"] in ("lookout", "learned"):
            u = w.get("usage") or {}; print(f"   {v['ms'] / 1000:6.1f} s {v['from']}: {w.get('says') or ('stuck: ' if w.get('stuck') else '') + w.get('why', '')} ({w['ms']} ms; new {(u.get('input_tokens') or 0) + (u.get('cache_creation_input_tokens') or 0)}, cached {u.get('cache_read_input_tokens')}, wrote {u.get('output_tokens')})" + (f"\n          advice: {w['what'].get('advice')}" if v["from"] == "learned" and w["what"].get("advice") else ""), flush=True)
def learned(c, limit=75):
    """Waits for the look back, which comes once it has been quiet for a while."""
    logs = pathlib.Path(os.environ["XDG_STATE_HOME"], "computer-dive/sessions"); end = time.time() + limit; got = []
    while time.time() < end and not got: time.sleep(.5); got = [l for l in max(logs.glob("*.jsonl")).read_text().splitlines() if '"from":"learned"' in l]
    watch(logs); print("  ", (json.loads(got[-1])["what"] if got else "nothing learned in time"))
    b = json.loads(book.read_text()) if book.exists() else {"programs": {}, "notes": []}
    for n, p in b["programs"].items(): print(f"   kept {n} [{p['at']}] {p['say']} worked {p['worked']} failed {p['failed']}\n      " + p["code"].replace("\n", "\n      "))
    for n in b["notes"]: print("   note", n)
    return b
if what == "form":
    c = core("booking.html"); r, p, a = job(c, "book a table here for three people on the 14th of January at seven in the evening, outdoors, for Ama Mensah, no newsletter")
    check("booked", "Ama Mensah, 3 guests, 2027-01-14 at 19:00, Outdoor" in p, p); b = learned(c); check("a program was kept", b["programs"]); check("and nobody's name in it", "Mensah" not in json.dumps(b)); c.close()
    c = core("booking.html"); r, p, a2 = job(c, "book a table here for five on the 2nd of February at half past six, indoors, for Kojo Asante, and no newsletter")
    check("booked again", "Kojo Asante, 5 guests, 2027-02-02 at 18:30, Indoor" in p, p); print(f"   {a:.1f} s, then {a2:.1f} s"); c.close()
elif what == "repair":
    # Two kept programs that no longer do: one goes by names the form hasn't got (any more), one does it and then says that it failed.
    old = {"book_table": {"does": "books a table", "say": ["book a table for {guests} on {date} at {time} for {name}"], "at": "Book a table — The Lantern", "worked": 3, "code": "function book_table(guests, date, time, name) { type('Full name of guest', name); type('Day of visit', date); type('Hour', time); type('Party size', guests); click('Confirm reservation'); }"},
           "put_in_basket": {"does": "puts something in the basket", "say": ["put the {thing} in my basket"], "at": "Kettle and Co — shop", "worked": 1, "code": "function put_in_basket(thing) { click('Add to basket near ' + thing); wait('Added to your bag', {ms: 1500}); }"}}
    data.mkdir(parents=True, exist_ok=True); book.write_text(json.dumps({"programs": old}))
    for name, page, asks in (("book_table", "booking.html", [("book a table for 4 on the 9th of March at eight in the evening for Esi Badu, outdoors, no newsletter", "Esi Badu, 4 guests, 2027-03-09 at 20:00"), ("book a table for 2 on the 3rd of April at seven in the evening for Yaw Darko, indoors, no newsletter", "Yaw Darko, 2 guests, 2027-04-03 at 19:00")]),
                             ("put_in_basket", "shop.html", [("put the red kettle in my basket", "Total £22.00"), ("put the oak tray in my basket", "Total £14.00")])):
        c = core(page); r, p, a = job(c, asks[0][0]); check(f"{name}: done although its program is broken, and once", asks[0][1] in p, p); b = learned(c); c.close()
        now = b["programs"].get(name); mended = [n for n, x in b["programs"].items() if n not in old or x["code"] != old[n]["code"]]
        check(f"{name}: made anew, or counted and on its way out", not now or now["code"] != old[name]["code"] or now["failed"], mended)
        c = core(page); r, p, a2 = job(c, asks[1][0]); check(f"{name}: done again", asks[1][1] in p, p); print(f"   {a:.1f} s, then {a2:.1f} s; ran {r.get('ran')}, steps {r.get('steps')}"); watch(pathlib.Path(os.environ["XDG_STATE_HOME"], "computer-dive/sessions")); c.close()
elif what == "game":
    best = lambda p: float(p.split("best ")[1].split(" s")[0]); runs = lambda p: int(p.split("run ")[1].split(",")[0])
    c = core("dash.html"); r, p, a = job(c, "play this game until you get past twenty seconds in one run"); check("got past 20 s", best(p) > 20, "best", best(p), "in", runs(p), "runs"); n = runs(p); b = learned(c); check("something was kept", b["programs"] or b["notes"]); c.close()
    c = core("dash.html"); r, p, a2 = job(c, "play the dash game, I want to see twenty five seconds in one run"); check("got past 25 s", best(p) > 25, "best", best(p), "in", runs(p), "runs"); check("in no more runs than before", runs(p) <= n); print(f"   {a:.1f} s, then {a2:.1f} s"); learned(c, 40); c.close()
else:
    c = core("index.html"); r, p, _ = job(c, "from now on whenever you show me an answer put it in the bottom left corner of the screen"); f = data / "preferences.md"
    for _ in range(80):
        if f.exists(): break
        time.sleep(.5)
    t = f.read_text() if f.exists() else ""; print("   " + t.replace("\n", "\n   ")); check("kept for good", "left" in t); c.close()
    c = core("index.html"); r, p, _ = job(c, "what is seventeen times twenty three"); at = [a["a"].get("at") for a in r.get("acts") or [] if a["a"]["do"] == "say"]; check("and done in the next session", "left" in json.dumps(at), at); c.close()
print("FAILED" if fails else "ALL PASSED", fails); sys.exit(bool(fails))
