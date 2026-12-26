"""Addresses open in the user's own browser, and it is worked there: tabs, whole pages, scrolling, typing. No model. A browser with a profile made for this.
   theirs.py chrome|firefox"""
import http.server, signal, threading, urllib.parse
from chain import *
which = sys.argv[1] if len(sys.argv) > 1 else "chrome"; bad = 0; run = pathlib.Path(os.environ["XDG_RUNTIME_DIR"]); home = run.parent / "home"
def check(name, ok, said=""):
    global bad; bad += not ok; print("ok  " if ok else "FAIL", name, "" if ok else f"| {str(said)[:600]}".replace("\n", " / "), flush=True)
got = []
def odd(name):
    """Pages for what goes wrong between a look and a click."""
    filler = "".join(f"<p>Line {i} of much text that goes on and on.</p>" for i in range(80))
    if name == "list": return "".join(f"<p>Person {i} <button onclick=\"(window.g = window.g || []).push({i}); document.title = 'gone ' + g.join(' '); this.parentNode.remove()\">Unfollow</button></p>" for i in range(1, 8))
    if name == "dl1": return "<p><button onclick=\"document.title='got one'\">Download</button></p>"
    if name == "dl2": return "<p><button onclick=\"document.title='got the trap'\">Cancel</button></p><p>a</p><p>b</p><p>c</p><p><button onclick=\"document.title='got two'\">Download</button></p>"
    if name == "pinned": return "<style>p{width:200px}</style>" + filler + "<button style='position:fixed;top:40%;left:35%;width:30%;height:20%'>Stays put</button>"
    if name == "smooth": return "<style>html{scroll-behavior:smooth}</style><script>addEventListener('scroll', () => document.title = (window.done || 'at ') + Math.round(scrollY))</script>" + filler + "<p><button onclick=\"document.title = window.done = 'pressed far down '\">Far down</button></p>" + filler
    if name == "pad": return "<div style='position:fixed;inset:0' onpointerdown='n=0;way=0;last=event' onpointermove='if (event.buttons) for (const e of event.getCoalescedEvents()) n++, way+=Math.hypot(e.x-last.x,e.y-last.y), last=e' onpointerup='document.title=`drew ${n} ${way.toFixed()} pad page`'></div>"
    if name == "drop": return "<style>body{user-select:none}div{position:fixed;width:200px;height:120px;background:#8bd}</style><div id=a style='left:80px;top:120px'>Parcel</div><div id=b style='left:300px;top:260px;width:auto;height:auto;right:0;bottom:0'>Shelf</div><script>let h=0,n=0;a.onpointerdown=()=>h=1;b.onpointerup=()=>{if(h)document.title='drop: dropped '+ ++n;h=0}</script>"
    if name == "hop": return "<script>setTimeout(() => location = '/arrived', 900)</script><p>Moving on.</p>"
    if name == "pay": return "<button onclick=\"alert('Card declined')\">Pay now</button>"
    if name == "twice": return "<div contenteditable role=textbox aria-label=Note><div contenteditable role=textbox aria-label=Note>words</div></div>"
    if name == "bar": return "<button onclick=\"setTimeout(() => history.replaceState(null, '', '#' + 'WM'.repeat(200)), 900); setTimeout(() => document.body.insertAdjacentHTML('afterbegin', '<h1 style=height:300px;background:red>Arrived at last</h1>'), 2700)\">Begin</button>"
    if name == "sound": return "<audio id=a loop src=/tone></audio><button onclick=a.play()>Start the sound</button>"
    return None
class Pages(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        u = urllib.parse.urlparse(self.path); got.append(self.path); name = u.path.strip("/") or "start"
        if name == "tone":
            wav = b"RIFF" + (36 + 320000).to_bytes(4, "little") + b"WAVEfmt " + b"".join(v.to_bytes(n, "little") for v, n in [(16, 4), (1, 2), (1, 2), (8000, 4), (16000, 4), (2, 2), (16, 2)]) + b"data" + (320000).to_bytes(4, "little") + bytes([40, 0, 216, 255]) * 80000
            self.send_response(200); self.send_header("content-type", "audio/wav"); self.send_header("content-length", str(len(wav))); self.end_headers(); self.wfile.write(wav); return
        if name == "late": time.sleep(20)  # not sent for a long while
        body = "".join(f"<h2>Part {i}</h2><p>Words of part {i}, worth {i * 7} coins. <a href='/to{i}'>link {i}</a> <button onclick=\"this.textContent='done {i}'\">Follow</button></p>" for i in range(60)) if name == "long" else "<p>Little to see.</p>"
        body = odd(name) or body
        out = f"<title>{name} page</title><body><h1>{name}</h1><label>Your name <input id=n></label> <label>Remarks <textarea oninput=\"document.title='said '+this.value\"></textarea></label>{body}".encode()
        self.send_response(200); self.send_header("content-type", "text/html"); self.end_headers(); self.wfile.write(out)
    def log_message(self, *a): pass
srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Pages); threading.Thread(target=srv.serve_forever, daemon=True).start(); base = f"http://127.0.0.1:{srv.server_port}"
# The browser's launcher as installed, but with a profile of its own: neither the test nor the core may touch the real one.
prof = run / "profile"; prof.mkdir(); apps = pathlib.Path(os.environ["XDG_DATA_HOME"], "applications"); apps.mkdir(parents=True, exist_ok=True)
if which == "firefox":
    (prof / "user.js").write_text("".join(f'user_pref("{k}",{v});' for k, v in {"browser.aboutwelcome.enabled": "false", "datareporting.policy.dataSubmissionEnabled": "false", "browser.shell.checkDefaultBrowser": "false", "termsofuse.acceptedVersion": "999", "browser.preonboarding.enabled": "false"}.items()))
    entry, name, line = "org.mozilla.firefox.desktop", "Firefox", f"firefox --profile {prof} %u"
else: entry, name, line = "google-chrome.desktop", "Google Chrome", f"{shutil.which('google-chrome')} --user-data-dir={prof} --no-first-run --no-default-browser-check --password-store=basic %U"
(run / "launch").write_text(f'#!/bin/sh\n[ -e {run}/slow ] && sleep 1.5\nexec {line.rsplit(" ", 1)[0]} "$@"\n'); (run / "launch").chmod(0o700)
(apps / entry).write_text(f"[Desktop Entry]\nType=Application\nName={name}\nExec={run}/launch %u\nStartupWMClass={'org.mozilla.firefox' if which == 'firefox' else 'google-chrome'}\nMimeType=x-scheme-handler/http;x-scheme-handler/https;text/html;\n")
pathlib.Path(os.environ["XDG_CONFIG_HOME"], "mimeapps.list").write_text(f"[Default Applications]\nx-scheme-handler/http={entry}\nx-scheme-handler/https={entry}\ntext/html={entry}\n")
c = Core("--no-model", "--no-ui", "--no-voice", env={"DIVE_WEB": "", "HOME": str(home), "MOZ_ENABLE_WAYLAND": "1"})
def go(code):
    t = time.time(); r = c.ask({"t": "go", "code": code}, limit=40)[0]["r"]; go.ms = (time.time() - t) * 1000; return r
def step(name, code, want, no="FAILED"):
    r = go(code); check(f"{name} ({go.ms:.0f} ms)", want in r and no not in r, r); return r
def head(): return c.look()["r"].split("\n")[0]
def title_of(): return next((w["title"] for w in windows() if w["focused"]), "")
def soon(ok, secs=8):
    end = time.time() + secs
    while not ok() and time.time() < end: time.sleep(.1)
    return ok()
own = lambda: [w["title"] for w in windows() if "Testing" in w["app"] or "Chromium" in w["app"]]
step("an address opens in the user's browser, started for it", f"open('{base}/one')", f"in the user's {name}"); check("not in ours", not own(), own())
r = step("what is there is told, with its address", "log(read(''))", "Little to see"); check("the head says where", f"{base}/one" in c.look()["r"], c.look()["r"][:300])
r = step("the next one, in the same tab", f"open('{base}/two')", "two page"); check("just one tab", "[tab" not in c.look()["r"].split("\n")[0], c.look()["r"][:200])
step("one more tab when asked for", f"open('{base}/long', {{new: true}})", "[tab 2 of 2")
step("the whole page is read, not only what shows", "log(read('part 47'))", "worth 329 coins")
step("waiting for words further down", "wait('Words of part 58')", "")
r = step("a control further down is brought into view and clicked", "click('link 40')", "to40 page"); step("back", "back()", "long page")
step("everything on the page, with where links lead", "log(see('link 33', {all: true}))", "/to33" if which == "chrome" else "link 33")
step("scrolling", "scroll(2)", "scrolled 2"); step("to words", "scroll('Part 30')", "in view"); step("and to the top", "scroll('top')", "")
step("filling a field by name", "type('Remarks', 'hello there')", "typed into"); step("and it arrived", "wait(100)", "said hello there")
step("what a field holds is told with it", "log('it holds', see('Remarks', {all: true})[0].value)", "it holds hello there")
r = go(f"key('ctrl+t'); type('{base}/typed'); key('Delete'); key('Enter'); wait('Little to see')"); check("typing without a field goes to what has the keyboard", "/typed" in got, r)
step("a tab by its words", "tab('two page')", "two page"); step("closing one by its words", "tab('close', 'typed page')", "closed 1 tab")
step("no such tab", "tab('nothing like it')", "no tab matches", "\0")
import socket as so; free = so.socket(); free.bind(('127.0.0.1', 0)); shut = free.getsockname()[1]; free.close()
r = go(f"open('http://127.0.0.1:{shut}/')"); check("a page that doesn't load is told of", "did not load" in r or "has not come up" in r, r)
r = go(f"open('{base}/pad', {{new: true}}); tab('said hello'); open('{base}/pad')"); check("a page that is open already is gone on with there, not opened again", "was open already" in r and head().count("pad page") == 2, (r[:400], head()))
go("drag([[300,500],[360,440],[420,520],[480,440],[600,560]])"); check("a line drawn freehand arrives whole", soon(lambda: "drew " in title_of(), 3) and int(title_of().split()[1]) >= 8 and float(title_of().split()[2]) > 370, title_of()); go("tab('close', 'pad page')")
go(f"open('{base}/drop', {{new: true}}); wait('Parcel')"); r = go("try { drag('Parcel', 'NaN,NaN') } catch (e) { log('refused', e) } drag('Parcel', '640,560')")
check("a thing is dragged by its name to a place", soon(lambda: "dropped 1" in title_of(), 3) and "refused" in r, (title_of(), r[:300])); go("tab('close', 'drop')")
r = go(f"open('{base}/ours', {{own: true}})"); check("our own only when asked for", "FAILED" not in r and "ours page" in r and own(), (r, own()))
r = step("and the user's again without saying so", f"open('{base}/three')", f"in the user's {name}")

# What the page calls out stays for the model, also after the core has looked for itself.
go(f"open('{base}/pay', {{own: true}})"); c.say("click pay now"); time.sleep(2.5); r = c.look()["r"]
check("a message box is still told after the core's own look", "Card declined" in r, r[-400:])
# A list that shifts under numbers from one look.
step("a list", f"open('{base}/list')", f"in the user's {name}")
r = go("for (const x of see('Unfollow').slice(0, 3)) click(x)"); check(f"numbers from one look, clicked while the list shifts ({go.ms:.0f} ms)", soon(lambda: "gone 1 2 3 " in title_of() + " ", 3), (title_of(), r[:300]))
r = go(f"open('{base}/dl1'); log(read('')); open('{base}/dl2'); wait(500); click('download')"); check("a name that starts with d is looked for in the page there is", soon(lambda: "got two" in title_of(), 3), (title_of(), r[:300]))
step("scrolling past what stays put", f"open('{base}/pinned'); scroll(1)", "scrolled 1.0")
r = go(f"open('{base}/smooth'); click('far down')"); check(f"a click after a smooth scroll lands ({go.ms:.0f} ms)", soon(lambda: "pressed far down" in title_of(), 3), (title_of(), r[:300]))
# The page scrolls smoothly: once the scrolling is told of, it is over.
r = go("scroll(-2)"); was = title_of(); time.sleep(1.2); check(f"a scroll is over when it says so ({go.ms:.0f} ms)", "scrolled -2.0" in r and was == title_of(), (was, title_of(), r[:120]))
# The new tab is slow to come, and the old one moves on by itself meanwhile.
(run / "slow").touch()
r = go(f"open('{base}/hop'); open('{base}/slowly', {{new: true}})"); (run / "slow").unlink(); h = head()
check("the new tab, not the old one that moved on", "slowly page" in h, (r[:300], h))

# A second window of the same browser.
argv = [str(run / "launch")]; env = {**os.environ, "HOME": str(home), "MOZ_ENABLE_WAYLAND": "1"}
def browser(*a): subprocess.Popen([*argv, *a], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
def window(part): return next((w for w in windows() if part in w["title"] and "Testing" not in w["app"] and "Chromium" not in w["app"]), None)
def raise_(part):
    subprocess.run(["gdbus", "call", "--session", "--dest", "org.computerdive.Shell", "--object-path", "/org/computerdive/Shell", "--method", "org.computerdive.Shell.FocusWindow", str(window(part)["id"])], capture_output=True)
    soon(lambda: part in title_of()); time.sleep(.5)
browser("--new-window", base + "/left"); assert soon(lambda: window("left page"), 20), windows()
time.sleep(.5); browser(base + "/right"); assert soon(lambda: window("right page"), 20), windows()
raise_("slowly page"); go("log(read(''))"); raise_("right page")
r = go("tab('close')"); ok = soon(lambda: window("left page") and window("slowly page"), 3)
check(f"closing closes a tab of the window in use, not of the one looked at before ({go.ms:.0f} ms)", "closed 1 tab" in r and ok, (r, [w["title"] for w in windows()]))
raise_("slowly page"); go("log(read(''))"); raise_("left page")
r = go("tab('slowly page')"); check(f"a tab in the other window comes to the front ({go.ms:.0f} ms)", "switched to slowly page" in r and soon(lambda: "slowly page" in title_of(), 3), (r, title_of()))

# A window that can't be read comes to the front, where the browser goes on saying its window is the active one.
said = []; p = subprocess.Popen([sys.executable, str(REPO / "tests/pages/unreadable.py")], env={**env, "GTK_A11Y": "none"}, stdout=subprocess.PIPE, text=True)
threading.Thread(target=lambda: said.extend(p.stdout), daemon=True).start()
assert soon(lambda: "unreadable" in title_of(), 20), windows(); time.sleep(.5)
r = go("hover('640,400'); scroll(2)"); check("what can't be read is scrolled with the wheel", "FAILED" not in r and soon(lambda: any(l.startswith("at ") and int(l[3:]) > 0 for l in said), 3), (r, said[-3:]))
r = go("tab('close')"); time.sleep(.5); keys = [l for l in said if l.startswith("key")]
check("a browser shortcut is not typed into another window", not keys and "closed 1 tab" in r, (r, keys))
p.kill()

# Players: one that says nothing of its position moving, and one that hangs.
def player(*a):
    q = subprocess.Popen([sys.executable, str(REPO / "tests/pages/player.py"), *a], stdout=subprocess.PIPE, text=True); assert q.stdout.readline() == "ready\n"; return q
song = player("song"); vols = []; threading.Thread(target=lambda: vols.extend(song.stdout), daemon=True).start()
step("seeking in a player", "media('seek', '+30')", "", "stayed at"); step("twice, from where it is now", "media('seek', '+30')", "", "stayed at")
r = go("media('volume', 30); media('mute'); media('unmute')"); check("unmuting goes back to the level it had", soon(lambda: vols[-1:] == ["volume 0.3\n"], 2), (r, vols))
hung = player("aaa"); hung.send_signal(signal.SIGSTOP)
r = go("media('pause')"); check(f"a player that hangs does not hold up another ({go.ms:.0f} ms)", "FAILED" not in r and go.ms < 6000, r)
song.kill(); song.wait()
r = go("media('play')"); check(f"and alone it is told of ({go.ms:.0f} ms)", "does not answer" in r and go.ms < 6000, r)
hung.kill(); hung.wait()
# A field inside a field of the same name is one field.
go(f"open('{base}/twice')"); r = go("log('fields ' + see('Note').filter(e => e.role === 'textbox').length)"); check("a field within a field is listed once", "fields 1" in r, r[:400])
# Tabs by a name that is a number, and by the title of the window they were shown in.
go(f"open('{base}/2048', {{new: true}})"); go(f"open('{base}/other', {{new: true}})")
r = go("tab('2048')"); check("a tab by a name that is a number", "switched to 2048 page" in r, r[:300])
r = go(f"tab('other page - {name}')"); check("a tab by its window's title", "switched to other page" in r, r[:300])
# What plays in the user's browser is paused from our own, which plays nothing.
go(f"open('{base}/sound', {{new: true}})"); go("click('Start the sound'); wait(1500)"); go(f"open('{base}/quiet', {{own: true}})")
r = go("media('pause'); log('asked')"); check("what plays in the user's browser is reached from ours", "FAILED" not in r and "asked" in r, r[:400])
r = go("media('pause'); log('again')"); check("and pausing what has stopped is fine", "FAILED" not in r, r[:400])
# And the other way round: what plays in our own browser, asked for while the user's is in front.
go(f"open('{base}/sound', {{own: true}})"); go("click('Start the sound'); wait(1500)"); go(f"open('{base}/quiet')")
step("what plays in ours is reached from the user's browser", "media('pause')", ", paused")
go(f"open('{base}/start')")
# A guessed wait isn't over because an address came to stand in the browser's bar.
go(f"open('{base}/bar')"); go("click('Begin')"); r = go("see(''); wait(5000)"); check(f"the browser's own bar doesn't end a wait ({go.ms:.0f} ms)", 1500 < go.ms < 4500, r)
# A page may change its own address just as another is opened: that is written anew then, and the old page isn't the new one.
wrong = []
for n in range(12):
    go(f"open('{base}/bar')"); go("click('Begin')"); time.sleep(.3 + n % 6 * .12); r = go(f"open('{base}/p{n}')")
    if "opened" not in r or "WMWM" in r.split("[tab")[0] or "/barhttp" in r: wrong.append((n, r[:200]))
check("a page that changes its address meanwhile isn't mixed up with the next", not wrong, (len(wrong), wrong[:2]))
# Loading still when the time is up: said as it is, not that it never came.
r = go(f"open('{base}/late')"); check("a page still on its way is not said to have missed", "still loading" in r and "FAILED" not in r, r[:300])
c.close(); srv.shutdown(); print("FAILED" if bad else "ALL PASSED", bad); sys.exit(bool(bad))
