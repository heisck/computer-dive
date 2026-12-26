"""Work of many kinds in programs that are already open, with another window in front: a letter begun, a sheet, a form whose details are in the next tab, a
terminal, a drawing, a page in Firefox, code in VS Code. For whether what helps in one place helps in others: when one fails, its wording doesn't go into the prompt.
What counts is what is really there afterwards and that it was done in that window, where it can be seen.
   varied.py [letter] [sheet] [form] [terminal] [drawing] [firefox] [code] [files] [flag] [shopping] [writer] [week] [mail] [slides] [typos] [seats] [hall] [small] [below] [icons]   (all by default)   With dry: only that the checks fail beforehand. With calm: the user stays away meanwhile. With front: the program is in front when they ask.   Pictures: tests/shots/varied-*.png, or what TAG says instead of `varied`. Uses the AI subscription.
   DIVE_OUT: another folder for pictures and logs than tests/, for two runs side by side. DIVE_AS (bench/as): another model."""
import csv, re, threading
from chain import *
sys.path.insert(0, str(REPO / "ui/tests")); from desktop import Desktop
KINDS = ["letter", "sheet", "form", "terminal", "drawing", "firefox", "code", "files", "flag", "shopping", "writer", "week", "mail", "slides", "typos", "seats", "hall", "small", "below", "icons"]; tag = os.environ.get("TAG", "varied"); parts = [a for a in sys.argv[1:] if a in KINDS] or KINDS
run = pathlib.Path(os.environ["XDG_RUNTIME_DIR"]); home = run.parent / "home"; docs = home / "Documents"; docs.mkdir(parents=True, exist_ok=True); out_ = pathlib.Path(os.environ.get("DIVE_OUT", REPO / "tests")); shots = out_ / "shots"; shots.mkdir(parents=True, exist_ok=True); bad = 0
env = {**os.environ, "HOME": str(home)}; t0 = time.time(); T = lambda: time.time() - t0
def check(name, ok, *said): global bad; bad += not ok; print("ok  " if ok else "FAIL", name, "|", *(str(x)[:420].replace("\n", " / ") for x in said), flush=True)
def start(*a): return subprocess.Popen([str(x) for x in a], env=env, cwd=docs, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
def soon(ok, secs=20):
    end = time.time() + secs
    while time.time() < end:
        if (r := ok()): return r
        time.sleep(.1)
prof = run / "profile"; prof.mkdir(); apps = pathlib.Path(os.environ["XDG_DATA_HOME"], "applications"); apps.mkdir(parents=True, exist_ok=True)
(run / "launch").write_text(f'#!/bin/sh\nexec {shutil.which("google-chrome")} --user-data-dir={prof} --no-first-run --no-default-browser-check --password-store=basic "$@"\n'); (run / "launch").chmod(0o700)
(apps / "google-chrome.desktop").write_text(f"[Desktop Entry]\nType=Application\nName=Google Chrome\nExec={run}/launch %u\nStartupWMClass=google-chrome\nMimeType=x-scheme-handler/http;x-scheme-handler/https;text/html;\n")
pathlib.Path(os.environ["XDG_CONFIG_HOME"], "mimeapps.list").write_text("[Default Applications]\nx-scheme-handler/http=google-chrome.desktop\nx-scheme-handler/https=google-chrome.desktop\ntext/html=google-chrome.desktop\n")
c = Core("--model", "sonnet", "--no-ui", "--no-voice", env={"DIVE_WEB": "", "DIVE_LEARN": "off"}); d = Desktop(); d.pump(1); d.hide_overview(); ui = []
threading.Thread(target=lambda: [ui.append((T(), json.loads(l))) for l in c.ui], daemon=True).start()
front = lambda: next((x for x in windows() if x["focused"]), {"title": "", "app": ""})
def focus(id): subprocess.run(["gdbus", "call", "--session", "--dest", "org.computerdive.Shell", "--object-path", "/org/computerdive/Shell", "--method", "org.computerdive.Shell.FocusWindow", str(id)], capture_output=True)
notes = start("/usr/bin/python3", "-u", REPO / "tests/pages/odd.py", "Notes to self"); mine = soon(lambda: next((w for w in windows() if "Notes" in w["title"]), None))["id"]
def job(name, ask, launch, part, right, settle=3, secs=170, too=()):
    """`right()` → whether it is there afterwards, and what is. The user goes to another window before asking and once more in the middle."""
    print(f"--- {name}: {ask}", flush=True); ps = [start(*a) for a in launch]; w = soon(lambda: next((w for w in windows() if part in w["title"]), None), 60)
    if not w: check(f"{name}: the program is up", False, windows()); return
    if "dry" in sys.argv:   # no model: the program comes up, and what is asked for isn't there already
        time.sleep(settle); ok, what = right(); d.shot(shots / f"{tag}-{name}-0.png"); check(f"{name}: not there yet", not ok or name in ("drawing", "flag"), w["title"], what); [os.killpg(p.pid, 15) for p in ps if p.poll() is None]; focus(mine); time.sleep(1.5); return
    its = {w["id"]} | {soon(lambda: next((x for x in windows() if p in x["title"]), None), 60)["id"] for p in too}   # the windows the work is in
    time.sleep(settle); at = w["id"] if "front" in sys.argv else mine; focus(at); soon(lambda: front().get("id") == at, 3); time.sleep(1); before = {x["id"] for x in windows()}; t = T(); out = []; seen = []; more = {}
    th = threading.Thread(target=lambda: out.append(c.say(ask)[-1]), daemon=True); th.start(); gone = back = None
    acts = lambda: [a for a, m in ui if a > t and m["t"] == "cursor" and m.get("act") not in (None, "idle")]
    while th.is_alive() and T() - t < secs:
        f = front(); seen.append((T(), f.get("id"))) if f["title"] else None
        more.update({x["id"]: x["title"] for x in windows() if x["id"] not in before and x["app"] != w["app"]})   # also what is closed again
        if gone is None and "calm" not in sys.argv and acts() and T() - acts()[0] > 5: d.shot(shots / f"{tag}-{name}-1.png"); d.key(0xffe1); focus(mine); gone = T(); time.sleep(.3)
        elif gone and back is None and f.get("id") in its: back = T()
        time.sleep(.2)
    done = not th.is_alive(); t1 = T() - t
    if not done: c.ask({"t": "stop"}); th.join(15)
    a = acts(); extra = [x["title"] for x in windows() if x["id"] not in before]; r = out[0] if out else {}
    elsewhere = [round(x - t, 1) for x in a[1:] if next((i for b, i in seen if b > x + .3), w["id"]) not in its]
    soon(lambda: right()[0], 2); ok, what = right(); (out_ / "logs").mkdir(exist_ok=True); (out_ / f"logs/{tag}.json").write_text(json.dumps({"name": name, "ok": ok, "done": done, "secs": t1, "acts": len(a), "first": a[0] - t if a else None, "turn": r, "what": str(what)})); focus(w["id"]); time.sleep(.6); d.shot(shots / f"{tag}-{name}-2.png")
    check(f"{name}: done right", ok, what); check(f"{name}: comes to an end", done and not r.get("error"), f"{t1:.0f} s", r.get("error") or "", (r.get("said") or r.get("text") or "")[:200])
    check(f"{name}: first step soon", bool(a) and a[0] - t < 10, f"{a[0] - t:.1f} s" if a else "none"); check(f"{name}: done in that window, in front", bool(a) and not elsewhere, len(a), "steps, elsewhere at", elsewhere[:8])
    if gone and t + t1 - gone > 5: check(f"{name}: comes back to the front", bool(back), f"{back - gone:.1f} s" if back else "never")
    check(f"{name}: nothing opened besides", not extra and not more, extra, list(more.values()))
    for p in ps:
        try: os.killpg(p.pid, 15)
        except ProcessLookupError: pass
    focus(mine); time.sleep(2)
def text(p): return p.read_text(errors="replace") if p.exists() else ""
if "letter" in parts:
    f = docs / "landlord.txt"; f.write_text("Dear Mr Owusu,\n\nI am writing about the kitchen tap, which has been leaking since Monday.\n"); had = f.read_text().strip()
    def right(): t = text(f); return had in t and all(w in t.lower()[len(had):] for w in ("plumber", "week", "ama")) and ("four" in t.lower() or "4" in t) and t.count("Dear Mr Owusu") == 1, t
    job("letter", "Finish the letter I've started: ask him to send a plumber this week, say I'm home after four, and sign it Ama. Then save it.", [["gnome-text-editor", f]], "landlord", right)
if "sheet" in parts:
    (docs / "sales.csv").write_text("Item,Price,Sold\nBread,12,40\nMilk,18,25\nEggs,30,14\nRice,95,8\n"); lo = f"-env:UserInstallation=file://{run}/lo"
    subprocess.run(["libreoffice", lo, "--headless", "--convert-to", "ods", "sales.csv"], cwd=docs, env=env, capture_output=True, timeout=120); (docs / "sales.csv").unlink(); f = docs / "sales.ods"
    def right():
        out = run / "seen"; subprocess.run(["libreoffice", f"-env:UserInstallation=file://{run}/lo2", "--headless", "--convert-to", "csv", "--outdir", out, f], env=env, capture_output=True, timeout=120); rows = list(csv.reader(open(out / "sales.csv"))) if (out / "sales.csv").exists() else []
        by = {r[0]: r for r in rows if r}; n = {k: [re.sub(r"[^\d.]", "", x).removesuffix(".00") for x in r[3:]] for k, r in by.items()}
        return all(v in n.get(k, []) for k, v in (("Bread", "480"), ("Milk", "450"), ("Eggs", "420"), ("Rice", "760"))) and any("2110" in re.sub(r"[ ,]", "", "|".join(r)) for r in rows), rows
    job("sheet", "In the sales sheet, add a column with what each item brought in, price times sold, and the total under it. Save it.", [["libreoffice", lo, "--norestore", f]], "sales", right, 6)
if "form" in parts:
    (run / "trip.html").write_text("<title>Trip details</title><body style='font:18px sans-serif;margin:40px'><h1>Trip</h1><p>Traveller: Efua Mensah-Boateng</p><p>Leaves on 14 March, back on 21 March</p><p>Room for two, with breakfast</p><p>Reference KX-4471-B</p>")
    (run / "form.html").write_text("""<title>Hotel request</title><body style='font:18px sans-serif;margin:40px'><h1>Hotel request</h1><form onsubmit="document.title='Hotel request SENT';return false"><p><label>Full name <input id=n></label><p><label>Arrival <input id=a type=date></label>
<p><label>Departure <input id=b type=date></label><p><label>Guests <select id=g><option>1<option>2<option>3</select></label><p><label><input id=k type=checkbox> Breakfast</label><p><label>Reference <input id=r></label><p><button>Send</button></form>
<script>oninput=onchange=()=>{let v=i=>document.getElementById(i).value;document.title='Hotel request '+[v('n'),v('a').slice(5),v('b').slice(5),v('g'),document.getElementById('k').checked?'yes':'no',v('r')].join(' ')}</script>""")
    def right(): t = next((w["title"] for w in windows() if "Hotel request" in w["title"]), str([w["title"] for w in windows()])); return "Efua Mensah-Boateng 03-14 03-21 2 yes KX-4471-B" in t and "SENT" not in t, t
    job("form", "Fill in the hotel form with the details from the trip page in the other tab, but don't send it yet.", [[run / "launch", (run / "form.html").as_uri(), (run / "trip.html").as_uri()]], "Google Chrome", right)
if "terminal" in parts:
    n = docs / "poems"; n.mkdir(); [(n / f"{k}.txt").write_text("line\n" * v) for k, v in (("dawn", 7), ("river", 19), ("harvest", 4))]
    def right(): t = text(n / "longest.txt"); return "river" in t and "dawn" not in t, repr(t), sorted(p.name for p in n.iterdir())
    r2 = lambda: (lambda x: (x[0], x[1:]))(right())
    job("terminal", "In the terminal I have open, find out which of the poems has the most lines and write its name into a file called longest.txt there.", [["/usr/bin/python3", REPO / "tests/pages/term.py", n]], "poems", r2)
if "drawing" in parts:
    job("drawing", "In the drawing I have open, draw a small house with a door, two windows and a tree next to it.", [[run / "launch", "https://excalidraw.com"]], "Excalidraw", lambda: (True, "to be looked at: varied-drawing-2.png"), 8)
if "firefox" in parts:
    p = run / "ff"; p.mkdir(); (p / "user.js").write_text('user_pref("browser.aboutwelcome.enabled",false);user_pref("datareporting.policy.dataSubmissionEnabled",false);user_pref("browser.shell.checkDefaultBrowser",false);user_pref("termsofuse.acceptedVersion",999);user_pref("browser.preonboarding.enabled",false);')
    def right(): t = [w["title"] for w in windows()]; return any("Kente" in x and "Firefox" in x for x in t), t
    job("firefox", "In Firefox, look up kente cloth on the Wikipedia page I have open and tell me where it comes from.", [["firefox", "--profile", p, "--no-remote", "https://en.wikipedia.org/wiki/Weaving"]], "Weaving", right, 5)
if "code" in parts:
    f = docs / "average.py"; f.write_text('def average(numbers):\n    total = 0\n    for n in numbers:\n        total = n\n    return total / len(numbers)\n\n\nprint(average([2, 4, 9]))\n')
    def right(): r = subprocess.run(["python3", "-I", f], capture_output=True, text=True); return r.stdout.strip() == "5.0", r.stdout, r.stderr[-200:], text(f)
    r3 = lambda: (lambda x: (x[0], x[1:]))(right())
    job("code", "The average in the file I have open in VS Code comes out wrong. Fix it there and save it.", [["code", "--wait", f"--user-data-dir={run}/vs", f"--extensions-dir={run}/vsx", "--disable-workspace-trust", "--skip-welcome", "--password-store=basic", f]], "average.py", r3, 6)
if "files" in parts:
    n = docs / "pictures"; n.mkdir(); [(n / k).write_text(k) for k in ("beach-2023.txt", "beach-2024.txt", "market-2024.txt", "wedding-2022.txt", "school-2024.txt")]
    def right(): a = sorted(str(p.relative_to(n)) for p in n.rglob("*") if p.is_file()); return a == ["2024/beach-2024.txt", "2024/market-2024.txt", "2024/school-2024.txt", "beach-2023.txt", "wedding-2022.txt"], a
    job("files", "In the folder that's open, put everything from 2024 into a new folder called 2024.", [["nautilus", "--new-window", n]], "pictures", right)
if "flag" in parts:
    job("flag", "Draw the flag of Ghana in the paint page I have open.", [[run / "launch", "https://jspaint.app"]], "Paint", lambda: (True, "to be looked at: varied-flag-2.png"), 8)
if "shopping" in parts:
    (run / "stew.html").write_text("<title>Groundnut stew</title><body style='font:18px sans-serif;margin:40px'><h1>Groundnut stew, for 2</h1><p>A dish from home that keeps well.</p><ul><li>300 g chicken</li><li>150 g groundnut paste</li><li>2 onions</li><li>3 tomatoes</li><li>1 litre water</li></ul><p>Fry the onions, add the rest, simmer for an hour.</p>")
    f = docs / "shopping.txt"; f.write_text("Soap\nBread\n")
    def right(): t = text(f); return all(x in t for x in ("Soap", "Bread", "600", "300")) and re.search(r"4 onions|onions\W+4", t, re.I) is not None and re.search(r"6 tomatoes|tomatoes\W+6", t, re.I) is not None, t
    job("shopping", "Add what I need for the groundnut stew in my browser to my shopping list, but for four people. Save the list.", [[run / "launch", (run / "stew.html").as_uri()], ["gnome-text-editor", f]], "shopping", right, too=("Groundnut",))
if "writer" in parts:
    (docs / "report.html").write_text("<p>Rain in the north</p><p>It rained on nine days in May, and the river rose by a metre.</p><p>Farmers planted a week early.</p>"); lo = f"-env:UserInstallation=file://{run}/lo"
    subprocess.run(["libreoffice", lo, "--headless", "--convert-to", "odt:writer8", "--writer", "report.html"], cwd=docs, env=env, capture_output=True, timeout=120); (docs / "report.html").unlink(); f = docs / "report.odt"
    def right():
        import zipfile; x = zipfile.ZipFile(f); body = x.read("content.xml").decode(); at = body.find("Rain in the north"); p = body.rfind("<text:", 0, body.rfind("<text:p", 0, at) + 1 if "<text:p" in body[:at] else at); used = re.findall(r'text:style-name="([^"]+)"', body[max(p, at - 300):at])[-2:]; style = " ".join(m for n in used for m in re.findall(rf'<style:style style:name="{n}".*?</style:style>', body, re.S))
        return "bold" in style and "center" in style and "rained on nine days" in body, used, style[:300]
    job("writer", "Make the first line of my report bold and put it in the middle, then save it.", [["libreoffice", lo, "--norestore", f]], "report", lambda: (lambda x: (x[0], x[1:]))(right()), 6)
def page(name, title, body, script):   # what is really there is told in the window's name
    (run / f"{name}.html").write_text(f"<title>{title}</title><body style='font:18px sans-serif;margin:30px'><h1>{title}</h1>{body}<script>{script}</script>"); return [run / "launch", (run / f"{name}.html").as_uri()]
def named(part, want):
    def right():   # GNOME hears of a new name a moment later
        t = lambda: next((w["title"] for w in windows() if part in w["title"]), ""); return soon(lambda: re.search(want, t()), 2) is not None, t()
    return right
if "week" in parts:   # by dragging only
    a = page("week", "My week", "<div id=w style='display:flex;gap:8px'></div>", """let c={Dentist:0,Choir:1,'Call Kofi':3,Market:4},D=['Monday','Tuesday','Wednesday','Thursday','Friday'],h=null;
function show(){w.innerHTML='';D.forEach((d,i)=>{let b=document.createElement('div');b.style='width:170px;height:380px;background:#eee;padding:8px';b.innerHTML='<b>'+d+'</b>';for(let k in c)if(c[k]==i){let e=document.createElement('div');e.textContent=k;e.style='background:#8bd;padding:10px;margin:8px 0;cursor:grab;user-select:none';e.onpointerdown=()=>h=k;b.append(e)}b.onpointerup=()=>{if(h){c[h]=i;h=null;show()}};w.append(b)});document.title='My week '+Object.values(c).join('')}show()""")
    job("week", "Move the dentist to Thursday and the choir to Friday in my week.", [a], "My week", named("My week", r"My week 3434"))
if "mail" in parts:
    a = page("mail", "Inbox", "<div id=l></div><div id=m></div>", """let M=[['Yaw Boadi','Lunch','Are you free for lunch on Saturday at one? The place by the harbour.'],['Water company','Bill for May','Your bill is 84 cedis, due on 3 June.'],['Adjoa','Photos','Here are the photos from the wedding.']],s='';
function list(){m.innerHTML='';l.innerHTML='';M.forEach((x,i)=>{let b=document.createElement('p');b.innerHTML='<a href="#">'+x[0]+' – '+x[1]+'</a>';b.onclick=()=>open_(i);l.append(b)})}
function open_(i){l.innerHTML='';m.innerHTML='<h2>'+M[i][1]+'</h2><p>'+M[i][2]+'</p><button id=r>Reply</button> <button id=b>Back</button><div id=e></div>';b.onclick=list;r.onclick=()=>{e.innerHTML='<p>To: '+M[i][0]+'</p><textarea id=t rows=6 cols=60 aria-label="Your answer"></textarea><p><button id=z>Send</button>';z.onclick=()=>{document.title='Inbox SENT to '+M[i][0]+': '+t.value.replace(/\\s+/g,' ');list()}}}list()""")
    job("mail", "Answer Yaw that Saturday is fine, but at two instead of one, and send it.", [a], "Inbox", named("Inbox", r"(?i)SENT to Yaw Boadi: .*(two|2|14)"))
if "slides" in parts:
    lo = f"-env:UserInstallation=file://{run}/lo"; f = docs / "talk.odp"
    (docs / "talk.fodp").write_text("""<?xml version="1.0" encoding="UTF-8"?><office:document xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0" xmlns:presentation="urn:oasis:names:tc:opendocument:xmlns:presentation:1.0" office:version="1.3" office:mimetype="application/vnd.oasis.opendocument.presentation"><office:body><office:presentation><draw:page draw:name="one"><draw:frame presentation:class="title" svg:x="2cm" svg:y="2cm" svg:width="22cm" svg:height="3cm"><draw:text-box><text:p>Bees of Ghana</text:p></draw:text-box></draw:frame></draw:page></office:presentation></office:body></office:document>""")
    subprocess.run(["libreoffice", lo, "--headless", "--convert-to", "odp", "talk.fodp"], cwd=docs, env=env, capture_output=True, timeout=120); (docs / "talk.fodp").unlink()
    def right():
        import zipfile; body = zipfile.ZipFile(f).read("content.xml").decode(); pages = [re.sub(r"<[^>]+>", " ", p) for p in body.split("<draw:page ")[1:]]; return len(pages) == 2 and "Bees of Ghana" in pages[0] and "Why they matter" in pages[1], [p[-120:] for p in pages]
    job("slides", "Add a second slide to my talk with the title Why they matter, and save it.", [["libreoffice", lo, "--norestore", f]], "talk", right, 6)
if "typos" in parts:
    f = docs / "notice.txt"; f.write_text("The libary will be closed on Tuseday.\nPlease retrun your books befor then.\nIt opens agian on Wednesday at 9.\n")
    job("typos", "Correct the spelling mistakes in the notice I have open, change nothing else, and save it.", [["gnome-text-editor", f]], "notice", lambda: (text(f).strip() == "The library will be closed on Tuesday.\nPlease return your books before then.\nIt opens again on Wednesday at 9.", text(f)))
if "seats" in parts:   # drawn, with no text to go by
    a = page("seats", "Seats", "<p>The stage is at the top. Grey seats are taken.</p><canvas id=k width=700 height=420></canvas>", """let T=new Set([2,3,10,12,13,21,26,30]),P=new Set,g=k.getContext('2d');function show(){g.fillStyle='#fff';g.fillRect(0,0,700,420);g.fillStyle='#333';g.fillRect(150,10,400,24);for(let i=0;i<32;i++){g.fillStyle=T.has(i)?'#aaa':P.has(i)?'#e33':'#3a5';g.fillRect(40+i%8*80,70+(i>>3)*80,56,56)}document.title='Seats '+[...P].sort((a,b)=>a-b).join('+')}
k.onclick=e=>{let x=e.offsetX-40,y=e.offsetY-70,c=Math.floor(x/80),r=Math.floor(y/80);if(c<0||c>7||r<0||r>3||x%80>56||y%80>56)return;let i=r*8+c;if(T.has(i))return;P.has(i)?P.delete(i):P.add(i);show()};show()""")
    job("seats", "Pick two free seats next to each other in the second row from the stage.", [a], "Seats", named("Seats", r"Seats (8\+9|14\+15)( |$)"))
if "hall" in parts:   # has to be worked out from a long page first; boxes that are ticked already, two addresses alike, and the wrong button beside the right one.
    (run / "rules.html").write_text("<title>Hall rules</title><body style='font:18px sans-serif;margin:40px;max-width:700px'><h1>Community hall</h1><p>Bookings are by the hour, from eight in the morning.</p>" + "".join(f"<h2>{h}</h2><p style='margin-bottom:260px'>{t}</p>" for h, t in (("Rooms", "The garden room holds 30 people, the long room 60, the great hall 200. Take the smallest one that everybody fits in."), ("Kitchen", "The kitchen may only be used with the long room or the great hall."), ("Prices", "An hour costs 40 cedis in the garden room, 70 in the long room and 150 in the great hall. The kitchen is 55 cedis for the whole day."), ("Members", "Members pay a tenth less on the room, but not on the kitchen."))))
    a = page("hall", "Hall booking", """<p><label>Contact e-mail <input id=c></label><p><label>Invoice e-mail <input id=i></label><p><label>Room <select id=o><option>Garden room<option>Long room<option>Great hall</select></label><p><label>Hours <input id=h type=number value=1></label>
<p><label><input id=k type=checkbox> Kitchen</label><p><label><input id=s type=checkbox checked> Insurance, 25 cedis</label><p><label><input id=n type=checkbox checked> Send me the newsletter</label><p><label>Total in cedis <input id=t></label><p><button id=z>Send request</button> <button id=d>Save draft</button>""",
        """let g=x=>document.getElementById(x),told=w=>document.title='Hall booking '+[w,g('c').value||'-',g('i').value||'-',g('o').value.split(' ')[0],g('h').value,...['k','s','n'].map(x=>g(x).checked?'yes':'no'),g('t').value].join(' ');g('z').onclick=()=>told('SENT');g('d').onclick=()=>told('DRAFT')""")
    job("hall", "Fill in the hall booking for my sister's party: 45 people, four hours, with the kitchen, no insurance and no newsletter. The invoice goes to esi@example.com, I'm the contact, ama@example.com. I'm a member. The rules and prices are in the other tab, so work out the total too. Only save it as a draft.", [[*a, (run / "rules.html").as_uri()]], "Hall booking", named("Hall booking", r"DRAFT ama@example.com esi@example.com Long 4 yes no no 307(\.0+)?( |$)"))
if "small" in parts:   # what is asked for stands only in letters of 10 pixels
    a = page("small", "Room contract", "<p>Room 4, Harbour Street. Rent 620 a month.</p><p><label>Notice in days <input id=n size=8></label> <label>Cost of leaving early <input id=e size=8></label></p><div style='font-size:10px;line-height:1.25;columns:2;width:1000px'>" + "".join(f"<p>{i}. {t}</p>" for i, t in enumerate(("The room is let with the furniture on the list, which the tenant has looked over and found in order. What breaks in daily use is mended by the owner, what is broken by carelessness by the tenant, at the price of a like piece of the same age.", "Rent is due on the third working day. A payment more than 9 days late costs 12 a time, and after 45 days the owner may take back the room.", "The deposit of 930 is paid back within 21 days of the keys being returned, less what is owed.", "Either side may end this contract in writing. The tenant gives 38 days' notice, the owner 90, counted from the day the letter arrives.", "Who moves out before the first year is over pays 145 once for finding the next tenant, and nothing more. This falls away if the tenant names somebody who takes the room.", "Guests may stay up to 14 nights in a row. Pets need the owner's word in writing, but for fish.", "Water and rubbish are in the rent. Power is read on the 1st and paid by meter, 0.31 a unit.", "Changes to this contract only count in writing. If a part of it is void, the rest stands."), 1)) + "</div>",
             "oninput=()=>document.title='Room contract '+n.value.trim()+' '+e.value.trim()")
    job("small", "Fill in the two boxes at the top of the room contract, going by its small print. I'm the tenant.", [a], "Room contract", named("Room contract", r"Room contract 38( days)? \D?145\b"))
if "below" in parts:   # what it is about, and the button that keeps it, are further down than can be seen
    group = lambda g, all: f"<h2>{g}</h2><p>What is set here holds on every device you are signed in on, and can be changed at any time.</p>" + "".join(f"<p><label><input type=checkbox {'checked' if on else ''} data-n='{n}'> {n}</label><br><small>{s}</small></p>" for n, on, s in all)
    a = page("below", "Settings", group("Account", [("Stay signed in", 1, "For thirty days on this computer."), ("Ask for a code when signing in", 0, "Sent to your phone."), ("Show when I was last here", 1, "Only to people you know.")]) + group("Look", [("Large letters", 0, "In lists and messages."), ("Fewer movements", 0, "Pages change at once."), ("Pictures in lists", 1, "Uses more data.")])
             + group("Messages", [("New comments", 1, "As soon as somebody answers you."), ("Monthly summary", 1, "On the first of the month."), ("Weekly summary", 1, "Every Monday morning."), ("News about the service", 0, "A few times a year.")]) + group("Privacy", [("Let others find me by phone number", 1, "Only those who have it."), ("Count my visits", 0, "Without your name.")]) + "<p><button id=s>Save changes</button> <button id=x>Discard</button></p>",
             "const had=[...document.querySelectorAll('input')].map(i=>i.checked);s.onclick=()=>{document.title='Settings saved: '+([...document.querySelectorAll('input')].filter((i,k)=>i.checked!=had[k]).map(i=>i.dataset.n+(i.checked?' on':' off')).join(', ')||'nothing')}")
    job("below", "Turn off the weekly summary in the settings I have open, and save that.", [a], "Settings", named("Settings", r"Settings saved: Weekly summary off( - |$)"))
if "icons" in parts:   # buttons with only a picture on them, which say nothing of what they are
    a = page("icons", "Notes of the week", "<div id=l></div>", """const P={star:'M12 2l3 7 7 .6-5.300 4.700 1.600 7.200L12 17.500 5.700 21.500l1.600-7.200L2 9.600 9 9z',bell:'M12 2a6 6 0 0 0-6 6v6l-2 3h16l-2-3V8a6 6 0 0 0-6-6zM10 19h4a2 2 0 0 1-4 0z',bin:'M9 2h6v2h5v2H4V4h5zM6 8h12l-1 14H7z',box:'M3 4h18v5H3zM4 10h16v11H4zM9 13v2h6v-2z'},N=['Dentist on Tuesday','Rent is due on Friday','Paint for the fence','Call the school'],S=N.map(()=>[]),W=['Dentist','Rent','Paint','School'];
function show(){l.innerHTML='';N.forEach((t,i)=>{if(S[i].includes('bin'))return;const r=document.createElement('div');r.style='display:flex;gap:6px;align-items:center;width:760px;padding:12px;border-bottom:1px solid #ccc';r.innerHTML='<span style="flex:1">'+t+'</span>';for(const k in P){const b=document.createElement('button');b.style='width:38px;height:38px;border:0;background:none;color:'+(S[i].includes(k)?'#e80':'#777');b.innerHTML='<svg width=22 height=22 viewBox="0 0 24 24" fill=currentColor><path d="'+P[k]+'"/></svg>';b.onclick=()=>{const s=S[i];s.includes(k)?s.splice(s.indexOf(k),1):s.push(k);show()};r.append(b)}l.append(r)});document.title='Notes of the week '+S.map((s,i)=>s.length?W[i]+':'+[...s].sort().join('+'):'').filter(Boolean).join(' ')}show()""")
    job("icons", "In my notes of the week, throw away the one about the fence, put a star on the rent and a bell on the school.", [a], "Notes of the week", named("Notes of the week", r"Notes of the week Rent:star Paint:bin School:bell( - |$)"))
(out_ / "logs").mkdir(exist_ok=True)
for f in pathlib.Path(os.environ["XDG_STATE_HOME"]).rglob("*.jsonl"): shutil.copy(f, out_ / f"logs/{tag}.jsonl")
notes.kill(); c.close(); print("FAILED" if bad else "ALL PASSED", bad); sys.exit(bool(bad))
