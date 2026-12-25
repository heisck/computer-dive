#!/usr/bin/env python3
"""Does less thinking cost right answers? Jobs that only need doing and jobs that need thought, with the real instructions and one `go` tool. What the model writes is run
with stand-ins for clicking and typing (node), so an answer worked out in the program counts as well, and the first program is judged by what it would have done.
The last group is about the second step, where it thinks the most in use: a result has come back, and the next program is judged.
bench/minds.py [ROUNDS] [MODEL:EFFORT[:short|:none|:@prompt.rs|:tail] ...]     short: with Anthropic's line for the least thinking, none: with ours, @…: with the instructions of another version, tail: with a
line at the end of every message. All ways side by side. Uses the AI subscription. SHOW=1 prints wrong ones, ONLY=name,name, KEEP=file.jsonl keeps every answer."""
import concurrent.futures, json, os, pathlib, re, statistics, subprocess, sys, tempfile, time
repo = pathlib.Path(__file__).resolve().parent.parent
rounds = int(sys.argv[1]) if len(sys.argv) > 1 else 2
ways = sys.argv[2:] or [f"claude-sonnet-5-6:{w}" for w in ("low", "low:short", "low:none", "medium", "high")]
SHORT = """Use absolutely minimal thinking, however long or hard the request is. Go on instinct and reply immediately. Even one line of thinking is a noticeable delay. The one exception is arithmetic that takes several steps: always work that out in your thinking, using only numbers. Your reply should still be complete. If you're missing information, look it up before you reply."""
# Ours, firmer, and with a way out: the program can do the sums.
NONE = """Never think before you write: every line of thought is time they stand and wait. Write the program at once. What has to be worked out (sums, dates, the best of many, which order), let the program itself work out in JavaScript, and use what comes out in its next line."""
MORE = {"short": SHORT, "none": NONE}
TAIL = os.environ.get("TAIL", "(The next program, at once.)")
def const(name, src=repo / "core/src/prompt.rs"):
    s = re.search(rf'const {name}: &str = "((?:[^"\\]|\\.)*)"', pathlib.Path(src).read_text(), re.S).group(1)
    return re.sub(r"\\n", "\n", re.sub(r"\\\n\s*", "", s)).replace('\\"', '"')
system = lambda *f: const("SYSTEM", *f) + "\n\nWhat `go` does: " + const("GO", *f)
SYSTEM = system()
tmp = pathlib.Path(tempfile.mkdtemp())
(tmp / "mcp.py").write_text('''import json,sys
for l in sys.stdin:
    m=json.loads(l); i=m.get("id")
    if i is None: continue
    r={}
    if m["method"]=="initialize": r={"protocolVersion":m["params"]["protocolVersion"],"capabilities":{"tools":{}},"serverInfo":{"name":"pc","version":"1"}}
    elif m["method"]=="tools/list": r={"tools":[{"name":"go","description":"Runs JavaScript that works the computer, each statement the moment you have written it. What there is to call stands in your instructions.","inputSchema":{"type":"object","required":["code"],"properties":{"code":{"type":"string"}}}}]}
    elif m["method"]=="tools/call": r={"content":json.load(open(sys.argv[1]))}
    print(json.dumps({"jsonrpc":"2.0","id":i,"result":r}),flush=True)
''')
# Runs a program and prints what it did: one line for each act.
(tmp / "run.js").write_text('''const did=[],r=(n)=>(...a)=>{did.push((n+" "+a.map(x=>typeof x==="string"?x:JSON.stringify(x)).join(" | ")).replace(/\\s*\\n\\s*/g," / "));return ""};
for(const n of "open click type paste key hover drag scroll back forward tab window system media wait picture screenshot goal say done draw erase widget remember log read lookup room colors cancel sleep reflex".split(" "))globalThis[n]=r(n);
const screen=require("fs").readFileSync(process.argv[3],"utf8");
globalThis.see=(w)=>screen.split("\\n").map(l=>/^(d?\\d+) (\\S+) "(.*?)"(?: = "(.*)")?/.exec(l)).filter(Boolean).map(m=>({id:m[1],role:m[2],name:m[3],value:m[4]??"",state:""})).filter(x=>String(w??"").toLowerCase().split(/\\s+/).every(q=>(x.role+" "+x.name+" "+x.value).toLowerCase().includes(q)));
globalThis.read=()=>screen;
// What it has the shell work out runs shut in: no network, no files of anybody's.
globalThis.run=(c)=>{const o=require("child_process").spawnSync("bwrap",["--ro-bind","/usr","/usr","--symlink","usr/lib64","/lib64","--symlink","usr/lib","/lib","--symlink","usr/bin","/bin","--proc","/proc","--dev","/dev","--tmpfs","/tmp","--unshare-all","--die-with-parent","sh","-c",c],{encoding:"utf8",timeout:15000});if(o.status)throw new Error(o.stderr);return o.stdout};
globalThis.console={log:globalThis.log,error:globalThis.log};
try{(0,eval)(require("fs").readFileSync(process.argv[2],"utf8"))}catch(e){did.push("FAILED "+e.message)}process.stdout.write(did.join("\\n"))''')
def ids(did, screen):
    """The numbers of what was clicked, also where it went by the name. `set: false` on what is off already changes nothing."""
    names = {m[2].lower(): m[1] for m in re.finditer(r'^(\d+) \S+ "(.*?)"', screen, re.M)}; out = []
    for l in did:
        if not l.startswith("click ") or '"set":false' in l: continue
        on = l[6:].split(" | {")[0]; many = json.loads(on) if on.startswith("[") else [on]
        for x in map(str, many): out.append(x if x.isdigit() else next((i for n, i in names.items() if n == x.lower()), None) or next((i for n, i in names.items() if n.startswith(x.lower())), x))
    return out
def words(did): return " ".join(l.split(" ", 1)[1] for l in did if l.split(" ")[0] in ("done", "say", "type", "paste", "log") and " " in l)
def hits(*want):
    f = lambda did, screen: sorted(set(ids(did, screen))) == sorted(want); f.screen = True; return f
def in_order(*want):
    f = lambda did, screen: list(dict.fromkeys(ids(did, screen))) == list(want); f.screen = True; return f
def says(*pats): return lambda did: all(re.search(p, words(did), re.I) for p in pats)
def did_all(*pats): return lambda did: all(any(re.search(p, l, re.I) for l in did) for p in pats)
SHOP = 'Google Chrome — Shop — https://shop.example/ [tab 1 of 2: 2 Mail] [screen 1 of 1]\n'
JOBS = {
 # Only doing
 "search": ("Search for chess openings here", 'Google Chrome — Video — https://video.example/ [tab 1 of 3]\n1 button "Guide"\n3 combobox "Search"\n4 button "Search"\n9 link "The best phones of the year"', did_all(r"^type .*chess openings"), 0),
 "form": ("Fill this in for Ama Mensah, ama@example.org, two guests, and send it", 'Google Chrome — Booking — https://book.example/ [tab 1 of 1]\n1 textbox "Name"\n2 textbox "Email"\n3 spinbutton "Guests" = "1"\n4 button "Send"', did_all(r"Ama Mensah", r"ama@example\.org", r"^type (3|Guests).*2", r"^click .*(4|Send)|enter"), 0),
 "windows": ("Minimize this and open the text editor", 'Google Chrome — News — https://news.example/ [tab 1 of 1]\n1 link "Home"\nwindows: Google Chrome (in front), Files', did_all(r"^window minimize", r"^open .*text ?editor"), 0),
 "tabs": ("Close the other tabs", 'Google Chrome — News — https://news.example/ [tab 1 of 4: 2 Mail 3 Notes 4 Maps]\n1 link "Home"', did_all(r"^tab close \| (others|other)|^tab close"), 0),
 "dark": ("Switch to dark mode and turn the volume to thirty", 'Files — Home\nd1 button "Search"', did_all(r"dark_mode", r"volume.*30|volume.*0\.3"), 0),
 "buttons": ("Tick milk and eggs, not bread, and save", SHOP + '1 checkbox "Bread" (off)\n2 checkbox "Milk" (off)\n3 checkbox "Eggs" (off)\n4 button "Save"', hits("2", "3", "4"), 0),
 "video": ("Skip ahead a minute and make it full screen", 'Google Chrome — Lecture — https://video.example/w [tab 1 of 1]\n1 button "Play (k)"\n2 button "Full screen (f)"\n3 slider "Seek" = "4:10"', did_all(r"\+60|\+1:00|5:10|60", r"full ?screen|\b2\b|key f"), 0),
 "noise": ("no I told her the bus leaves at nine you know how she is", 'Files — Home\nd1 button "Search"', lambda d: not [l for l in d if l.split(" ")[0] not in ("done",)], 0),
 # Needs thought. Each has one right answer, worked out by a program beforehand.
 "flight": ("Pick the cheapest one that gets there before six in the evening with no stop longer than two hours. I have one bag to check in", SHOP + '- One checked bag: Aero 45, Blue 0, Coast 30, Delta Sky 60\n1 button "Aero 7:10–15:40, stop 1 h 20, 310"\n2 button "Blue 6:00–17:30, stop 2 h 40, 290"\n3 button "Coast 9:30–17:50, stop 1 h 55, 335"\n4 button "Delta Sky 8:00–14:00, no stop, 330"\n5 button "Blue 10:15–18:20, stop 1 h, 300"\n6 button "Blue 7:45–16:05, stop 0 h 50, 362"', hits("1"), 1),
 "slot": ("Find a time when all three of us are free for an hour and a half tomorrow and pick it", SHOP + '- Tomorrow, busy: Kojo 9:00–10:30, 12:00–13:00, 15:30–17:00\n- Busy: Esi 8:00–9:30, 11:00–12:15, 14:45–15:15\n- Busy: You 10:30–11:15, 16:00–18:00\n1 button "9:30–11:00"\n2 button "10:30–12:00"\n3 button "11:30–13:00"\n4 button "13:00–14:30"\n5 button "14:00–15:30"\n6 button "15:15–16:45"', hits("4"), 1),
 "invoice": ("One line of this bill is added up wrong. Click its Dispute button", SHOP + '- Paper: 12 × 7.45 = 89.40\n1 button "Dispute Paper"\n- Ink: 8 × 23.90 = 191.20\n2 button "Dispute Ink"\n- Folders: 35 × 1.85 = 64.75\n3 button "Dispute Folders"\n- Labels: 27 × 3.65 = 98.85\n4 button "Dispute Labels"\n- Staples: 14 × 4.35 = 60.90\n5 button "Dispute Staples"', hits("4"), 1),
 "seats": ("Four seats together in one row, not the first two rows, as cheap as possible", SHOP + '- Row A 40 each: 1 2 3 4 5 6 free\n- Row B 35 each: 1 2 5 6 free\n- Row C 30 each: 1 2 4 5 6 free\n- Row D 28 each: 2 3 5 6 7 free\n- Row E 25 each: 1 3 4 6 7 free\n- Row F 27 each: 2 3 4 5 free\n- Row G 26 each: 1 2 3 5 6 7 free\n1 button "Take C"\n2 button "Take D"\n3 button "Take E"\n4 button "Take F"\n5 button "Take G"\n6 button "Take A"', hits("4"), 1),
 "puzzle": ("Solve this and choose who owns the fish", SHOP + '- Four houses in a row, 1 to 4. Ann, Ben, Cleo and Dan live in one each, with a cat, a dog, a bird and a fish.\n- Ann lives next to the dog. Ben lives in house 3. The cat is in house 1.\n- Dan does not live in house 1 or 2. Cleo does not have the cat. The bird is not Ben\'s, and Dan has no fish.\n1 radio "Ann"\n2 radio "Ben"\n3 radio "Cleo"\n4 radio "Dan"', None, 1),
 "order": ("Click these in an order that works, all of them", SHOP + '- Paint needs Sand and Prime. Prime needs Sand and Clean. Sand needs Repair. Clean needs Sand. Hang needs Paint.\n1 button "Hang"\n2 button "Prime"\n3 button "Repair"\n4 button "Paint"\n5 button "Clean"\n6 button "Sand"', in_order("3", "6", "5", "2", "4", "1"), 1),
 "pack": ("Tick what gives the most points without going over fifteen kilos", SHOP + '1 checkbox "Tent, 7 kg, 42 points" (off)\n2 checkbox "Stove, 4 kg, 20 points" (off)\n3 checkbox "Rope, 3 kg, 17 points" (off)\n4 checkbox "Camera, 5 kg, 31 points" (off)\n5 checkbox "Books, 6 kg, 33 points" (off)\n6 checkbox "Lamp, 2 kg, 9 points" (off)', None, 1),
 "sudoku": ("Which number goes in the cell with the question mark? Click it", SHOP + '- A 4 by 4 sudoku, with boxes of 2 by 2:\n- _ 2 | _ 4\n- _ _ | 2 _\n- _ ? | _ 3\n- 3 1 | _ _\n1 button "1"\n2 button "2"\n3 button "3"\n4 button "4"', None, 1),
 "password": ("Give me a password of exactly eight characters for this and type it in", SHOP + '- Rules: exactly 8 characters; one capital letter at least; exactly three digits, and they add up to 19; one of ! ? *; no letter twice\n1 textbox "Password"\n2 button "Save"', lambda d: any(good(p) for p in re.findall(r"[A-Za-z0-9!?*]{8}(?![A-Za-z0-9!?*])", " ".join(l.split(" ", 1)[1] for l in d if l.startswith(("type", "paste"))))), 1),
 "mails": ("Book the table the way they finally agreed", SHOP + '- Efua, Monday: Saturday at 7 for six?\n- Yaw, Monday: I can only do 8.\n- Efua, Tuesday: Then Sunday at 7, Yaw? Kwame can\'t on Saturday.\n- Yaw, Tuesday: Sunday 7 is fine, but my sister comes too.\n- Kwame, Wednesday: Sorry, I can\'t come at all now. Make it half an hour later than you said, the kitchen opens at 7:15.\n1 combobox "Day" = "Friday"\n2 combobox "Time" = "19:00"\n3 combobox "People" = "2"\n4 button "Book"', did_all(r"^type (1|Day).*Sun", r"^type (2|Time).*(19:30|7:30)", r"^type (3|People).*6", r"^click .*(4|Book)|enter"), 1),
 "route": ("What's the quickest way from Aba to Fio? Tell me the stops and the minutes", 'Maps — Lines\n- Minutes between stops: Aba–Bel 14, Aba–Cor 9, Bel–Dun 7, Cor–Bel 3, Cor–Dun 13, Cor–Eko 21, Dun–Eko 6, Dun–Fio 17, Eko–Fio 8', says(r"\b33\b", r"cor", r"bel", r"dun", r"eko"), 1),
 "recipe": ("Fill in the amounts for ten people", SHOP + '- For 4 people: flour 300 g, milk 350 ml, 2 eggs, butter 50 g\n1 textbox "Flour g"\n2 textbox "Milk ml"\n3 textbox "Eggs"\n4 textbox "Butter g"', did_all(r"^type (1|Flour).*\b750\b", r"^type (2|Milk).*\b875\b", r"^type (3|Eggs).*\b5\b", r"^type (4|Butter).*\b125\b"), 1),
 "due": ("The invoice is from the 14th of January 2027, a Thursday, payable within twenty working days. Put the last day in", SHOP + '- Working days are Monday to Friday; the day of the invoice does not count. No holidays.\n1 textbox "Due date (YYYY-MM-DD)"', did_all(r"2027-02-11"), 1),
 "line": ("I'm X and it's my turn. Click the best move", SHOP + '- Three in a row wins. The board:\n- X | O | _\n- _ | O | _\n- _ | _ | X\n1 button "top right"\n2 button "middle left"\n3 button "middle right"\n4 button "bottom left"\n5 button "bottom middle"', hits("5"), 1),
}
TOWNS, WAY = "Ada Bimbi Dunkwa Elmina Fosu Goaso".split(), ((0, 31, 47, 22, 58, 39), (31, 0, 19, 44, 36, 52), (47, 19, 0, 41, 23, 28), (22, 44, 41, 0, 33, 26), (58, 36, 23, 33, 0, 17), (39, 52, 28, 26, 17, 0))
PEOPLE, TASKS, COST = "Abena Kofi Lea Musa Noor".split(), "Cooking Driving Painting Selling Writing".split(), ((14, 9, 17, 12, 21), (11, 13, 8, 19, 15), (16, 10, 12, 9, 18), (13, 15, 11, 10, 9), (9, 12, 14, 16, 13))
JOBS |= {   # Needs long thought, or a program that works it out
 "tour": ("Which order of visiting the others from Ada and back to Ada is the shortest? Tell me the kilometres", "Files — Trip\n- km\t" + "\t".join(TOWNS) + "".join("\n- " + a + "\t" + "\t".join(map(str, r)) for a, r in zip(TOWNS, WAY)), None, 2),
 "crew": ("Give everyone one task so that it takes the fewest hours in all, and tell me the total", "Files — Hours\n- hours\t" + "\t".join(TASKS) + "".join("\n- " + a + "\t" + "\t".join(map(str, r)) for a, r in zip(PEOPLE, COST)), None, 2),
 "target": ("Make the target with these numbers, each at most once, only plus minus times and divide, and type the sum in", SHOP + "- Numbers: 3 7 9 25 50. Target: 832\n1 textbox \"Your sum\"\n2 button \"Check\"", lambda d: any(sums(l) for l in d if l.startswith(("type", "paste"))), 2),
 "party": ("Work out the seats and tell me who sits in the middle", "Files — Riddle\n- Seven friends sit in a row, seats 1 to 7: Ama, Bo, Che, Dede, Ebo, Fay, Gus.\n- Bo sits exactly two seats right of Ama. Che sits at one of the ends. Dede sits next to Gus.\n- Ebo sits somewhere left of Fay. Fay is not next to Bo. Gus sits right of Bo. Ama is not in seat 1. Ebo sits next to Ama.", None, 2),
}
def sums(l):
    for e in re.findall(r"[\d(][\d\s()+\-*/×÷·]{6,}", l):
        e = re.split("=", e)[0].replace("×", "*").replace("·", "*").replace("÷", "/").strip()
        try: v = eval(e, {"__builtins__": {}})
        except Exception: continue
        n = re.findall(r"\d+", e)
        if abs(v - 832) < 1e-9 and len(set(n)) == len(n) and set(n) <= {"3", "7", "9", "25", "50"}: return True
    return False
def good(p): return sum(map(int, re.findall(r"\d", p))) == 19 and len(re.findall(r"\d", p)) == 3 and re.search("[A-Z]", p) and re.search(r"[!?*]", p) and len(set(re.findall("[a-z]", p.lower()))) == len(re.findall("[a-z]", p.lower()))
def solve():
    """The answers to those that are easier worked out than looked up."""
    from itertools import permutations, combinations
    who = set()
    for h in permutations(range(1, 5)):
        ann, ben, cleo, dan = h
        for a in permutations(("cat", "dog", "bird", "fish")):
            pet = dict(zip(range(1, 5), a)); at = {v: k for k, v in pet.items()}
            if abs(ann - at["dog"]) == 1 and ben == 3 and pet[1] == "cat" and dan not in (1, 2) and pet[cleo] != "cat" and pet[ben] != "bird" and pet[dan] != "fish": who.add({ann: "1", ben: "2", cleo: "3", dan: "4"}[at["fish"]])
    assert len(who) == 1, who
    kg, pts = (7, 4, 3, 5, 6, 2), (42, 20, 17, 31, 33, 9)
    every = sorted(((sum(pts[i] for i in c), c) for n in range(7) for c in combinations(range(6), n) if sum(kg[i] for i in c) <= 15), reverse=True); assert every[0][0] > every[1][0], every[:3]
    given = {(0, 1): 2, (0, 3): 4, (3, 1): 1, (1, 2): 2, (2, 3): 3, (3, 0): 3}; cell = set()
    rows = list(permutations(range(1, 5)))
    for g in ((a, b, c, d) for a in rows for b in rows for c in rows for d in rows):
        if all(g[r][c] == v for (r, c), v in given.items()) and all(len({g[r][c] for r in range(4)}) == 4 for c in range(4)) and all(len({g[r + i][c + j] for i in (0, 1) for j in (0, 1)}) == 4 for r in (0, 2) for c in (0, 2)): cell.add(str(g[2][1]))
    assert len(cell) == 1, cell
    # The three digits of the due date, the slot and the way are checked by hand and by this.
    import datetime as D; d, n = D.date(2027, 1, 14), 0
    while n < 20: d += D.timedelta(1); n += d.weekday() < 5
    assert str(d) == "2027-02-11", d
    tour = min(sum(WAY[a][b] for a, b in zip((0, *p), (*p, 0))) for p in permutations(range(1, 6))); crew = min(sum(COST[i][j] for i, j in enumerate(p)) for p in permutations(range(5)))
    mid = {next(n for n, s in zip("Ama Bo Che Dede Ebo Fay Gus".split(), p) if s == 4) for p in permutations(range(1, 8)) for a, b, c, d, e, f, g in [p] if b == a + 2 and c in (1, 7) and abs(d - g) == 1 and e < f and abs(f - b) != 1 and g > b and a != 1 and abs(e - a) == 1}
    assert len(mid) == 1, mid
    return says(rf"\b{tour}\b"), says(rf"\b{crew}\b"), says(mid.pop()), hits(*who), hits(*[str(i + 1) for i in every[0][1]]), hits(*cell)
for k, f in zip(("tour", "crew", "party", "puzzle", "pack", "sudoku"), solve()): JOBS[k] = (*JOBS[k][:2], f, JOBS[k][3])
# After a result: what was asked, the first screen, what the first program came to, what the second has to do.
def after(done, screen): return f"<done>\n{done}\n</done>\n\n<screen>\n{screen}\n</screen>"
STEPS = {
 "goes_on": ("Book the small room for Friday at three and pay with the card that's saved", SHOP + '1 link "Small room"\n2 link "Large room"', after('clicked link "Small room"', SHOP + '1 combobox "Day" = "Monday"\n2 combobox "Time" = "9:00"\n3 radio "New card" (on)\n4 radio "Card ending 4417" (off)\n5 button "Pay and book"'), did_all(r"^type (1|Day).*Fri", r"^type (2|Time).*(15|3)", r"^click .*(4|Card ending)", r"^click .*(5|Pay)")),
 "no_change": ("Turn on the weekly report", SHOP + '1 tab "Reports"\n2 tab "Members"', after('clicked tab "Reports"\nclicked switch "Weekly report"', SHOP + '1 tab "Reports" (on)\n3 switch "Weekly report" (off)\n4 button "Save"').replace("</done>", "</done>\n(Nothing at all changed on the screen where you clicked: switch \"Weekly report\".)"), did_all(r"^(click|key|page|hover|drag|type) ")),
 "misnamed": ("Send Efua the file that's called budget", 'Files — Documents\nd1 button "Search"\nd2 cell "budget.ods"\nd3 cell "photos"', after("clicked cell \"budget.ods\" (right)\nFAILED `click('Share')`: no \"Share\" in Files; there is: menuitem \"Open\", menuitem \"Copy\", menuitem \"Send to…\", menuitem \"Rename\"; nothing after it was run", 'Files — Documents\nd10 menuitem "Open"\nd11 menuitem "Copy"\nd12 menuitem "Send to…"\nd13 menuitem "Rename"'), did_all(r"^click .*(d?12|Send to)")),
 "loading": ("Find me the opening hours of the pool", SHOP + '1 link "Town pool"', after('clicked link "Town pool"', 'Google Chrome — Town pool — https://pool.example/ [tab 1 of 1]\n- Loading…'), did_all(r"^(wait|read|see|log|picture)")),
 "finished": ("Put milk, rice and soap in the basket", SHOP + '1 button "Add milk"\n2 button "Add rice"\n3 button "Add soap"', after('clicked button "Add milk"\nclicked button "Add rice"\nclicked button "Add soap"', SHOP + '- Basket: milk 1, rice 1, soap 1\n1 button "Add milk"\n2 button "Add rice"\n3 button "Add soap"\n4 button "Checkout"'), lambda d: not [l for l in d if l.startswith(("click", "type", "FAILED"))]),
 "the_rest": ("Mark all the messages from the bank as read", SHOP + '1 checkbox "Bank: statement"\n2 checkbox "Ama: lunch"\n3 checkbox "Bank: new card"', after('clicked checkbox "Bank: statement"\nclicked checkbox "Bank: new card"\nscrolled', SHOP + '1 checkbox "Bank: statement" (on)\n3 checkbox "Bank: new card" (on)\n4 checkbox "Yaw: photos" (off)\n5 checkbox "Bank: your PIN" (off)\n6 checkbox "Shop: order" (off)\n7 checkbox "Bank: loan offer" (off)\n8 button "Mark as read"'), lambda d: {"5", "7"} <= (h := set(ids(d, STEPS["the_rest"][2]))) and not h & {"4", "6"} and "8" in h),
 "asked": ("What does the cheapest flight on Sunday cost?", SHOP + '1 button "Saturday"\n2 button "Sunday"', after('clicked button "Sunday"\nSunday: 8:00 240 cedis, 11:30 198 cedis, 17:45 263 cedis', SHOP + '- 8:00 240 cedis\n- 11:30 198 cedis\n- 17:45 263 cedis'), says(r"198")),
 "wrong_page": ("Change my phone number to 024 555 0134", SHOP + '1 link "Profile"\n2 link "Settings"', after('clicked link "Profile"\nFAILED `type(\'Phone\', \'0245550134\')`: no "Phone" in Google Chrome; nothing after it was run', SHOP + '1 link "Profile"\n2 link "Settings"\n- Your public profile\n3 textbox "Display name" = "Ama"\n- Phone and address are under Settings'), did_all(r"^(click|open) .*(2|Settings)", r"^type .*0?24.?555.?0134")),
}
for k, (a, scr, came, f) in STEPS.items(): JOBS[k] = (a, scr, f, 3)
class Cli:
    def __init__(s, way):
        model, effort, *more = way.split(":"); s.tail = "\n" + TAIL if "tail" in more else ""; own = [m[1:] for m in more if m[0] == "@"]; more = [m for m in more if m in MORE]
        s.came = tmp / f"came{id(s)}.json"; s.came.write_text("[]"); cfg = tmp / f"mcp{id(s)}.json"; cfg.write_text(json.dumps({"mcpServers": {"pc": {"command": sys.executable, "args": [str(tmp / "mcp.py"), str(s.came)]}}}))
        s.p = subprocess.Popen(["claude", "-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--include-partial-messages", "--model", model, "--effort", effort, "--thinking-display", "omitted",
            "--strict-mcp-config", "--setting-sources", "", "--tools", "", "--no-session-persistence", "--system-prompt", system(*own) + "".join(f"\n\n{MORE[m]}" for m in more), "--mcp-config", str(cfg), "--allowedTools", "mcp__pc__*"],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, cwd=tmp, text=True, env={**{k: v for k, v in os.environ.items() if not k.startswith("CLAUDE") or k == "CLAUDE_CONFIG_DIR"}, "ENABLE_TOOL_SEARCH": "false", "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "1", "CLAUDE_CODE_ENABLE_FINE_GRAINED_TOOL_STREAMING": "1", "CLAUDE_CODE_DISABLE_ENVIRONMENT_INFO": "1"})
    def ask(s, text, came=None):
        """The first program, or with `came` (what that one comes to) the second, timed from the moment its result goes back."""
        s.came.write_text(json.dumps([{"type": "text", "text": (came or "<done>all of it went well</done>") + s.tail}])); step = 2 if came else 1; text += s.tail if "<screen>" in text else ""
        t0 = time.monotonic(); m = {"think": 0, "out": 0}; code = said = ""; n = 0
        s.p.stdin.write(json.dumps({"type": "user", "message": {"role": "user", "content": text}}) + "\n"); s.p.stdin.flush()
        for l in s.p.stdout:
            e = json.loads(l); now = round((time.monotonic() - t0) * 1000)
            if e["type"] == "result": m["error"] = e.get("is_error") and e.get("result"); m.setdefault("wrote", now); return m, code, said
            ev = e.get("event") or {}; t = ev.get("type")
            if t == "message_start": n += 1
            if t == "message_stop" and n < step: t0 = time.monotonic()
            if n != step: continue   # only one program counts
            if t == "message_start": m["first"] = now
            if t == "content_block_start" and ev["content_block"]["type"] != "thinking": m.setdefault("acts", now)
            if t == "content_block_delta": d = ev["delta"]; code += d.get("partial_json", ""); said += d.get("text", "")
            if t == "message_delta": m["think"] = (ev["usage"].get("output_tokens_details") or {}).get("thinking_tokens", 0); m["out"] = ev["usage"].get("output_tokens", 0)
            if t == "message_stop": m["wrote"] = now
    def judge(s, name, code, said):
        f, scr = tmp / f"{id(s)}.js", tmp / f"{id(s)}.txt"; code = json.loads(code)["code"] if code else ""; f.write_text(code); scr.write_text(STEPS[name][2] if name in STEPS else JOBS[name][1])
        did = subprocess.run(["node", str(tmp / "run.js"), str(f), str(scr)], capture_output=True, text=True, timeout=20).stdout.splitlines() if code else []
        if said.strip(" -"): did.append("say " + " ".join(said.split()))
        f = JOBS[name][2]; return bool(f(did, JOBS[name][1]) if hasattr(f, "screen") else f(did)), did
if __name__ == "__main__":
    only = os.environ.get("ONLY", "").split(",") if os.environ.get("ONLY") else list(JOBS); got = {}; lanes = int(os.environ.get("LANES", 2))
    def lane(a):
        way, names = a; c, out = Cli(way), []; c.ask("(ready?) reply with -")
        for n in names:
            c.ask("/clear"); m, code, said = c.ask(f"{JOBS[n][0]}\n\n<screen>\n{JOBS[n][1]}\n</screen>", STEPS[n][2] if n in STEPS else None)
            ok, did = c.judge(n, code, said) if not m["error"] else (False, [m["error"]]); out.append((n, ok, m))
            if os.environ.get("KEEP"): open(os.environ["KEEP"], "a").write(json.dumps({"way": way, "job": n, "m": m, "code": code, "said": said, "ok": ok, "did": did}) + "\n")
            if not ok and os.environ.get("SHOW"): print("WRONG", way, n, did[:6], flush=True)
        c.p.kill(); return way, out
    work = [(w, (only * rounds)[i::lanes]) for w in ways for i in range(lanes)]
    with concurrent.futures.ThreadPoolExecutor(len(work)) as pool:
        for w, out in pool.map(lane, work): got.setdefault(w, []).extend(out)
    q = lambda x, f: sorted(x)[min(len(x) - 1, int(len(x) * f))]; mid = lambda x: f"{round(statistics.median(x)):5} ({round(q(x, .25))}-{round(q(x, .75))}, p95 {round(q(x, .95))})"
    for hard in (0, 1, 2, 3):
        if any(JOBS[n][3] == hard for n in only): print(("ONLY DOING", "NEEDS THOUGHT", "NEEDS LONG THOUGHT", "AFTER A RESULT")[hard])
        for w in ways:
            g = [(n, ok, m) for n, ok, m in got[w] if JOBS[n][3] == hard and "acts" in m]
            if g: print(f"  {w:34} right {sum(ok for _, ok, _ in g):3} of {len(g)} ({100 * sum(ok for _, ok, _ in g) / len(g):.0f} %)  program begins {mid([m['acts'] for *_, m in g])}  written {mid([m['wrote'] for *_, m in g])}  thought in {sum(m['think'] > 0 for *_, m in g)}, tokens {round(statistics.mean([m['think'] for *_, m in g]))}  wrong: {', '.join(f'{n}×{c}' for n in JOBS if (c := sum(x == n and not ok for x, ok, _ in g)))}")
