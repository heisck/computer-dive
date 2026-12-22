"""The kinds of things shown in OpenAI's Skydive presentation, asked in passing and checked from outside the model: tour.py <part...>
Nothing here is known to the prompt or the core; a failure is mended in the system, never with a recipe for the task.
    scripts/headless.sh python3 tests/tour.py talk        # uses your AI subscription. Parts: talk 2048 mail draw tabs clock book film
DIVE_EFFORT and TOUR_MODEL pick what is compared. Pictures go to $TOUR_OUT."""
from lib import *
OUT = pathlib.Path(os.environ.get("TOUR_OUT") or tempfile.mkdtemp(prefix="tour-")); OUT.mkdir(parents=True, exist_ok=True)
MAIL = (REPO / "tests/pages/mail.html").as_uri()
body = "document.querySelector('#body')"
# (what is said, what must then be true of the page (script), or of what was written on the screen (function); None = no end, look at the picture)
PARTS = {
    "talk": [("hey, can you hear me?", lambda s: len(s) > 1), ("cool, can you write that in red?", lambda s: len(s) > 1), ("can you make it way bigger", lambda s: len(s) > 1), ("okay nice, get rid of that", lambda s: True)],
    "2048": [("can you go to 2048", "location.host.includes('2048')"), ("press new game", "true"), ("left", "true"), ("down", "true"), ("right", "true"), ("can you actually play the game yourself", None), ("okay pretty good, can you close the window", "!location.host.includes('2048')")],
    "mail": [(f"go to {MAIL} and draft a new email for me, write it to Andrew", "!document.querySelector('#box').hidden && /andrew/i.test(document.querySelector('#to').value)"),
             ("uh yeah the first one. make the subject Skydive, and write hey Andrew, it's been a while since we caught up, I'd love to show you something new we're working on that is really really exciting, then put a colon and write a haiku about the product", f"/skydive/i.test(document.querySelector('#subject').value) && /been a while/.test({body}.innerText) && {body}.innerText.length > 170"),
             ("can you underline every Skydive in the email, and if there is none in the haiku put it in", f"(()=>{{const b={body};const n=(b.innerText.match(/skydive/gi)||[]).length;const w=document.createTreeWalker(b,4);let u=0,t;while(t=w.nextNode()){{const m=(t.data.match(/skydive/gi)||[]).length;if(m){{let e=t.parentElement,on=false;for(;e&&e!==b.parentElement;e=e.parentElement)if(/underline/.test(getComputedStyle(e).textDecorationLine))on=true;if(on)u+=m}}}}return n>0&&u===n}})()"),
             ("make each paragraph its own font and a different size, really go crazy with it", f"(()=>{{const x=document.createElement('canvas').getContext('2d');return new Set([...{body}.querySelectorAll('*')].filter(e=>e.innerText.trim()).map(e=>{{x.font='40px '+getComputedStyle(e).fontFamily;return x.measureText('Sphinx of black quartz, judge my vow').width}})).size >= 3}})()"),
             ("can you sign it Ari, Luke and Ryan, with an Oxford comma", f"/Ari, Luke, and Ryan/.test({body}.innerText)"),
             ("okay, go ahead and send it", "/^Sent/.test(document.title)")],
    "draw": [("open excalidraw", "location.host.includes('excalidraw')"),
             ("now draw what I talk about in a graphical way: there are three important parts, the model, the network and the client, and speed is at the centre of all of them", "(()=>{const e=JSON.parse(localStorage.getItem('excalidraw')||'[]').filter(x=>!x.isDeleted);const t=e.map(x=>x.text||'').join(' ').toLowerCase();return e.length>=6&&['model','network','client','speed'].every(w=>t.includes(w))})()")],
    "tabs": [("open youtube, wikipedia, github, and bbc news each in its own tab, and youtube two more times", "true"), ("close all my youtube tabs", "true"), ("close everything except wikipedia", "location.host.includes('wikipedia')")],
    "clock": [("open excalidraw", "location.host.includes('excalidraw')"), ("draw a clock, like one you'd see in a school, with the numbers, an hour hand and a minute hand, showing the current time", "(()=>{const e=JSON.parse(localStorage.getItem('excalidraw')||'[]').filter(x=>!x.isDeleted);const t=e.map(x=>(x.text||'').trim());return Array.from({length:12},(_,i)=>String(i+1)).every(n=>t.includes(n))&&e.filter(x=>/line|arrow/.test(x.type)).length>=2&&e.some(x=>x.type==='ellipse')})()"),
              ("show me some ideas on the screen for making it look more like a Swiss railway clock", lambda s: len(s) > 20)],
    # The page objects only after a moment, when a hasty helper has already said it is done.
    "book": [(f"go to {(REPO / 'tests/pages/book.html').as_uri()} and book a table for Ama at 7", "/^Booked: Ama 19:00$/.test(document.title)")],
    # Looked at in the pictures: the face with sunglasses is on from 1:57 to 2:06.
    "film": [("open the keynote video in my videos folder and maximise it", None), ("find the spot in the video where there's a face with sunglasses on, and pause it there", None)],
}
if "film" in sys.argv:
    videos = pathlib.Path(os.environ["DIVE_RUN_HOME"], "Videos"); videos.mkdir(exist_ok=True)
    kept = pathlib.Path(os.environ.get("REAL_HOME", os.environ["HOME"]), ".cache/computer-dive/keynote.webm")
    if not kept.exists(): kept.parent.mkdir(parents=True, exist_ok=True); subprocess.run(["/usr/bin/python3", REPO / "tests/film.py", kept], check=True)
    shutil.copy(kept, videos)
c = Core("--model", os.environ.get("TOUR_MODEL", "sonnet"), "--no-voice", url="about:blank"); fails = 0; total = 0
said = []
import threading
LIMIT = int(os.environ.get("TOUR_LIMIT", 40))
def follow():
    for l in c.ui:
        m = json.loads(l)
        if m["t"] == "say": said.append(m)
        if m["t"] == "draw": said.append({"text": " ".join(str(s.get("text", "")) for s in m["shapes"])})
threading.Thread(target=follow, daemon=True).start(); time.sleep(1.5)
for part in sys.argv[1:]:
    for i, (ask, ok) in enumerate(PARTS[part]):
        said.clear(); t0 = time.time()
        try: t = c.say(ask, LIMIT)[-1]
        except TimeoutError:
            c.ask({"t": "shot", "path": str(OUT / f"{part}-{i}.jpg")}, limit=10); c.ask({"t": "stop"}, limit=10); total += LIMIT
            # Something without an end, like a game, is meant to be still going.
            print(f"{'    ' if ok is None else 'FAIL'} {ask[:70]!r}: still going after {LIMIT} s", flush=True); fails += ok is not None; time.sleep(1); continue
        took = time.time() - t0; time.sleep(6 if part == "book" else 0.9); words = " ".join(m["text"] for m in said).strip()
        if callable(ok): good = ok(words)
        elif ok is None: good = None
        else:
            v = c.act({"do": "script", "text": f"return ({ok}) === true ? 'YES' : 'NO'"}); good = "YES" in v[0]["r"]; good or print("      ", v[0])
        fails += good is False; total += took; acts = t.get("acts") or []
        print(f"{'ok  ' if good else '    ' if good is None else 'FAIL'} {ask[:70]!r}: first {t.get('first_act_ms')} done {round(took * 1000)} ms, {t.get('steps') or 0} model steps, {t.get('wrote') or 0} tokens written, {t.get('context') or 0} read, {len(acts)} actions | {words[:140]!r}", flush=True)
        if t.get("error"): print("      error", t["error"])
        if os.environ.get("TOUR_ACTS") or good is False:
            for a in acts: print("      ", a["ms"], json.dumps(a["a"], ensure_ascii=False)[:230], "->", (a.get("r") or a.get("failed"))[:150])
        c.ask({"t": "shot", "path": str(OUT / f"{part}-{i}.jpg")})
print(f"{round(total, 1)} s in all", "FAILED" if fails else "ALL PASSED", fails); c.close(); sys.exit(bool(fails))
