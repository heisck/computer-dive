"""Programs in the live engine, without a model: each statement works the page, and what it reads is used by the next."""
from lib import *
import threading
os.environ["DIVE_RUN_WAIT"] = "2"  # for the long command
c = Core("--no-model", "--no-ui", "--no-voice", url=FIXTURE); fails = 0
def go(name, code, *want, no=()):
    global fails
    r = c.ask({"t": "go", "code": code})[0]; bad = [w for w in want if w not in r["r"]] + [f"not {w}" for w in no if w in r["r"].split("<screen>")[0]]
    fails += bool(bad); print("ok  " if not bad else "FAIL", name, r["ms"], "ms", (str(bad) + "\n" + r["r"][:900]) if bad else "", flush=True); return r["r"]
go("click", 'click("Subscribe")', "- sub")
go("typing", 'type("Your name", "Ada");\ntype("Search", "volta", {enter: true})', "- search=volta", '"Ada"')
go("reads and acts on it", 'const cards = see("card");\nfor (const x of cards) log(x.name);\nif (cards.length == 2) click(cards[1].name)', "First card", "- card2")
go("by number", 'const b = see("button subscribe")[0]; click(b.id); return b', "- sub", '"role":"button"')
go("names stay", 'let n = 3; const twice = (x) => x * 2;')
go("and are used later", 'const n = 4; log("is", twice(n))', "is 8")
go("functions and loops", 'function f(a) { return a + 1 }\nlet t = 0;\nfor (let i = 0; i < 1000; i++) t = f(t);\nreturn t', "1000")
go("the last value", '[1, 2].map(x => x * 2)', "[2,4]")
go("await does no harm", 'await click("Subscribe"); const s = await see("subscribe"); log(await s.length)', "clicked", "1")
go("the page itself", 'const t = page((a) => document.querySelectorAll("button").length + a, 1000); log(t > 1005); page("document.title")', "true", "Dive fixture")
go("shell", 'const r = run("echo $((6*7))"); type("Your name", "it is " + r)', "it is 42")
go("a shell error", 'run("ls /nothing"); click("Subscribe")', "FAILED", "No such file", no=["clicked"])
r = go("a long command goes on, and what it printed is kept", 'run("echo first; sleep 3; echo last")', "So far:\nfirst\n", no=["first\nlast"])
import re; go("and the rest of it is there later", f'wait(1800); log(run("cat {re.search(r"goes on in (.*?)[.] So", r)[1]}"))', "first", "last", "exit 0")
# The screen says nothing of how far a command is, so a wait for one isn't cut short by what comes up there; and nothing it printed last is lost.
r = go("another one goes on", 'run("sleep 4; (sleep .1; echo very late) &")', "still running")
go("a wait for it isn't ended by the screen", f'page(() => {{ setTimeout(() => {{ const e = document.body.insertBefore(document.createElement("h1"), document.body.firstChild); e.style.cssText = "height:300px;background:#c33"; e.textContent = "Something else"; }}, 200) }});\nwait(4000); log(run("cat {re.search(r"goes on in (.*?)[.] So", r)[1]}"))', "very late", "exit 0")
go("an error ends it", 'click("Subscribe");\nclick("No such thing", {ms: 200});\nclick("Close dialog")', "- sub", "FAILED", "nothing after it was run")
go("caught", 'try { click("No such thing", {ms: 200}) } catch (e) { log("caught", e); click("Close dialog") }', "caught", "- closed", no=["FAILED"])
go("bad code", 'click("Subscribe");\nlet = = 4;\nclick("Close dialog")', "- sub", "FAILED")
go("no end", 'while (true) {}', "ran for over 3 s")
go("alive after that", 'click("Close dialog")', "- closed")
go("waits for a condition", 'click("Load more"); wait(() => see("arrived").length); click("Arrived late")', "- late ok")
go("reads", 'const t = read("deep"); log(t.length > 5, t.includes("Deep button"))', "true")
t = time.time(); go("reading what isn't there ends soon", 'log(read("zebra crossing") === "")', "nothing about"); took = time.time() - t; print("ok  " if took < 2 else "FAIL", f"it took {took:.2f} s"); fails += took >= 2
go("a window by name", 'try { see("", {window: "nothing like it"}) } catch (e) { log("none", e) }', "none")
go("picture", 'click("Subscribe"); picture()', "- sub", "screen area")
go("the whole page's controls", 'const all = see("", {all: true}); log(all.length >= see().filter(x => /\\d/.test(x.id)).length, see({all: true}).length === all.length, all.filter(x => x.role === "link" && x.to).length > 0, all.every(x => /^\\d+$/.test(x.id)))', "true true true true")
go("the page's own names", 'log(location.pathname.endsWith("fixture.html"), document.title, document.readyState, (1234567.5).toLocaleString("en-US"), new Date(0).toLocaleDateString("en-GB", {timeZone: "UTC", day: "numeric", month: "long", year: "numeric"}), new Intl.NumberFormat("en-US", {style: "currency", currency: "USD"}).format(12), `${location}`.startsWith("file:"))', "true Dive fixture complete 1,234,567.5 1 January 1970 $12.00 true")
shown = []; threading.Thread(target=lambda: [shown.append(json.loads(l)) for l in c.ui], daemon=True).start(); time.sleep(.3); shown.clear()
go("what a script presses", 'page(() => { [...document.querySelectorAll("button")].find((b) => b.innerText === "Subscribe").click(); })'); time.sleep(.3); seen = [m for m in shown if m["t"] == "cursor" and m.get("act") == "click"]
good = len(seen) == 1 and seen[0]["y"] > 100; fails += not good; print("ok  " if good else "FAIL", "the cursor goes there too", seen)
def paced(name, code, low, high):
    global fails
    t = time.time(); go(name, code, no=["FAILED"]); took = time.time() - t; good = low <= took <= high; fails += not good; print("ok  " if good else "FAIL", f"   {took:.2f} s, wanted {low} to {high}")
go("a missing value isn't passed off as one", 'const nobody = {}; done(`${nobody.name} is the best`)', "was not found", no=["shown"]); go("nor opened", 'open("https://example.com/" + nobody.name)', "was not found")
go("the word itself may be said", 'say("typeof x is undefined")', no=["FAILED"])
late = lambda label, style="": f'page(() => setTimeout(() => {{ const b = document.body.appendChild(document.createElement("button")); b.textContent = "x"; b.ariaLabel = "{label}"; b.style = "{style}" }}, 300)); '
go("waits for a control by the name it is told with", late("Take off the tray") + 'wait("Take off the tray"); log("came")', "came", no=["FAILED"])
go("not for one nobody can see", late("Nobody sees me", "visibility:hidden") + 'wait("Nobody sees me", {ms: 700}); log("came")', "did not appear", no=["came\n"])
go("a condition that never comes", 'try { wait(() => false, {ms: 300}) } catch (e) { log(e.message) }', "still not so after 300 ms")
paced("a guessed wait ends when the page is at rest", 'click("Subscribe"); wait(3000)', 0, 1)
paced("not while the page still moves", 'page(() => { document.getElementById("spin")?.remove(); const b = document.createElement("button"); b.id = "spin"; b.textContent = "Spin"; b.onclick = () => b.animate([{opacity: 1}, {opacity: .3}], {duration: 200, iterations: 6}); document.body.prepend(b); }); click("Spin"); wait(3000)', 1.1, 2.4)
paced("nor one that is not about the page", 'log(1); wait(1200)', 1.2, 2)
go("from page to page without a wait", 'const a = page("location.href"), b = a.replace("fixture", "counter"); for (let i = 0; i < 12; i++) { const to = i % 2 ? a : b; page((u) => { setTimeout(() => location.href = u, 5) }, to); wait(() => page("document.title") === (i % 2 ? "Dive fixture" : "Counter")); } log("back on", page("document.title"))', "back on Dive fixture", no=["went away"])
go("a small window and back", 'page(() => { document.body.insertAdjacentHTML("beforeend", "<button id=pop>Little window</button>"); document.getElementById("pop").addEventListener("click", () => { const w = window.open("", "", "width=420,height=300"); w.document.write("<title>Code</title><h2>K-123</h2><button onclick=\\"window.close()\\">Done</button>"); w.document.close(); }); }); click("Little window"); log(see().map(x => x.name).join(), page(() => innerWidth)); click("Done"); wait(() => document.title === "Dive fixture"); log("back on", document.title)', "K-123,Done 420", "back on Dive fixture")
go("a window that closes itself while it is waited on", 'for (let i = 0; i < 60; i++) { click("Little window"); wait(() => page("document.title") === "Code"); page((ms) => { setTimeout(() => window.close(), ms) }, i % 4 * 3); wait(() => page("document.title") === "Dive fixture"); } log("back every time")', "back every time", no=["FAILED"])
go("tabs by the titles they have now", 'open("about:blank", {new: true}); page(() => { document.title = "Plan B" }); tab("fixture"); tab("Plan B"); log(document.title); tab("close")', "Plan B", no=["FAILED"])
go("a message box is heard", 'page(() => { alert("Pick a day first"); });', "message box", "Pick a day first")
shut = pathlib.Path(os.environ["HOME"], "a note.html"); shut.write_text("<title>A note</title><canvas width=1200 height=700></canvas><button>Pen</button><p id=o>empty<script>addEventListener('paste', e => { if (over) o.textContent = 'got ' + e.clipboardData.getData('text/plain') }); let over = 0; addEventListener('pointermove', e => over = e.target.localName == 'canvas')</script>")
go("a file by its path", 'open("~/a note.html"); click("Pen"); paste("a drawing"); wait("got a drawing")', "A note", no=["FAILED"])
go("a missing file", 'open("/nothing/here.txt")', "FAILED"); go("back", 'back(); wait("Fixture")', "Dive fixture", no=["FAILED"])
go("drawing", 'const id = draw({k: "circle", around: "Subscribe"}); draw([{k: "grid", rows: 3, cols: 3}, {k: "x", cell: [2, 2]}], {id: "g"}); log(id); erase()', no=["FAILED"])
go("reflex", 'const r = reflex((s, io, mem) => { mem.n = (mem.n ?? 0) + 1; if (mem.n == 5) io.stop("five of " + s.w) }, {seconds: 5}); return r', "five of")
v = c.connect("voice"); hear = lambda s: (v.write(json.dumps({"t": "sound", "sound": s}) + "\n"), v.flush(), time.sleep(.3)); reset = lambda: go("reset", 'page(() => { document.title = "Fixture"; window.n = 0; window.counts ??= addEventListener("click", () => { document.title = "clicks " + ++n; }, true) ?? 1 })')
reset(); go("waits for a sound", 'when("a finger snap", () => click("Subscribe"))', no=["FAILED"]); hear("finger snap"); hear("clap"); hear("finger snap"); go("each snap clicks, a clap doesn't", 'log(page("document.title"))', "clicks 2")
reset(); threading.Timer(.4, lambda: hear("finger snap")).start(); go("a snap in the middle of a program that waits", 'wait(1500); log(page("document.title")); click("Close dialog"); log(page("document.title"))', "clicks 1", "clicks 2")
go("one that fails", 'when("knock", () => { missing() })', no=["FAILED"]); hear("knock"); go("breaks nothing", 'click("Subscribe")', "- sub", no=["missing"]); go("and ends", 'when("knock", null)')
go("no longer", 'when("finger snap", null)', no=["FAILED"]); reset(); hear("finger snap"); go("no more clicks", 'log(page("document.title"))', no=["clicks"]); go("a sound it can't tell", 'when("a sneeze", () => {})', "only these sounds")
want = []; [want.append(json.loads(l)) for l in (v.readline() for _ in range(6))]; ok = [m["want"] for m in want if m["t"] == "sounds"] == [[], ["finger snap"], ["finger snap", "knock"], ["finger snap"], []]; fails += not ok; print("ok  " if ok else "FAIL", "the voice part knows what to listen for", want)
r = go("done", 'click("Subscribe"); done("There you are.")', "clicked", "shown"); fails += "<screen>" in r
go("a name again, after a comment", '// the first\nconst k = 1;'); go("and again", '/* the second */ const k = 2; log("k", k)', "k 2")
go("a long log hides no failure", 'for (let i = 0; i < 4; i++) log("x".repeat(5000)); click("No such thing", {ms: 100})', "FAILED")
f = pathlib.Path(os.environ["XDG_RUNTIME_DIR"], "left"); threading.Timer(.7, lambda: c.ask({"t": "stop"})).start(); go("a command is stopped too", f'run("(sleep 1.5; touch {f}) & sleep 9")', "stopped by the user"); time.sleep(1.2); fails += f.exists(); print("FAIL" if f.exists() else "ok  ", "with all it started")
go("not done after a failure", 'click("No such thing", {ms: 100}); done("There")', "FAILED", "<screen>")
t = time.time(); threading.Timer(.5, lambda: c.ask({"t": "stop"})).start()
go("stopped", 'try { wait(8000) } catch {}\nfor (;;) { try { click("Subscribe") } catch {} }', "stopped by the user"); fails += time.time() - t > 2; print("   after", round(time.time() - t, 2), "s")
c.close(); print("FAILED" if fails else "ALL PASSED", fails); sys.exit(bool(fails))
