"""Many clicks in one program, on places alone, in a browser that isn't ours and says nothing about its page: how fast, and whether each lands.
   chain.py [firefox | chrome]   Run it at SCALE=1.25 too."""
from lib import *
import re
which = sys.argv[1] if len(sys.argv) > 1 else "chrome"
def windows():
    import ast
    # A desktop that is starting or busy may not answer the first time.
    for _ in range(10):
        r = subprocess.run("gdbus call --session --dest org.computerdive.Shell --object-path /org/computerdive/Shell --method org.computerdive.Shell.GetWindows", shell=True, capture_output=True, text=True)
        if r.stdout: return json.loads(ast.literal_eval(r.stdout)[0])
        time.sleep(.5)
    raise SystemExit(f"FAIL the desktop doesn't say which windows there are: {r.stderr}")
def other(which, url):
    """The user's own browser, as it is without us: a profile of its own, no debugging. chrome-read: started so that it can be read, as when we open it."""
    d = tempfile.mkdtemp(dir=os.environ["XDG_RUNTIME_DIR"])
    if which == "firefox":
        open(d + "/user.js", "w").write('user_pref("browser.aboutwelcome.enabled",false);user_pref("datareporting.policy.dataSubmissionEnabled",false);user_pref("browser.shell.checkDefaultBrowser",false);user_pref("termsofuse.acceptedVersion",999);user_pref("browser.preonboarding.enabled",false);')
        cmd = ["firefox", "--profile", d, "--no-remote", url]
    else:
        cmd = [shutil.which("google-chrome"), f"--user-data-dir={d}", "--no-first-run", "--no-default-browser-check", "--password-store=basic", *["--force-renderer-accessibility"] * (which == "chrome-read"), url]
    return subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, env={**os.environ, "MOZ_ENABLE_WAYLAND": "1"})
def title(part, limit=25):
    end = time.time() + limit
    while time.time() < end:
        for w in windows():
            if part in w["title"]: return w
        time.sleep(.1)
    raise SystemExit(f"FAIL no window with {part!r}: {windows()}")
if __name__ == "__main__":
    c = Core("--no-model", "--no-ui", "--no-voice"); p = other(which, (REPO / "tests/pages/board.html").as_uri()); title("board 1"); fails = 0
    def go(s): t = time.time(); r = c.ask({"t": "go", "code": s})[0]["r"]; return r, (time.time() - t) * 1000
    def check(ok, *what): global fails; fails += not ok; print("ok  " if ok else "FAIL", *what)
    taken = subprocess.Popen(["gdbus", "monitor", "--session", "--dest", "org.computerdive.Shell"], stdout=subprocess.PIPE, text=True)
    go("window('maximize', 'board 1')"); time.sleep(1.2); w = title("board 1"); vh = int(re.search(r"vh (\d+)", w["title"])[1]); top = w["y"] + w["h"] - vh; print(w)
    tile = lambda i: f"{40 + i % 6 * 78 + 37},{top + 60 + i // 6 * 78 + 37}"
    verify = f"{w['x'] + w['w'] - 80},{w['y'] + w['h'] - 45}"
    want = lambda b: [i for i in range(36) if (i * 7 + b * 5) % 36 % 5 == 0]
    r, ms = go(f"click({json.dumps([tile(i) for i in want(0)])})"); n = len(want(0)); time.sleep(.3); t = title("board 1")["title"]
    check(f"clicks {n} " in t and f"on {n}" in t, f"{n} tiles in one go: {ms:.0f} ms with the look afterwards |", t); check("Nothing at all" not in r, "each did something |", r[:200].replace("\n", " "))
    r, ms = go(f"click('{verify}'); wait(3000)"); check(ms < 2500, f"a guessed wait of 3 s ends once the next board is there: {ms:.0f} ms"); t = title("board 2")
    # Two boards in one program: the rest is predicted, without a look between.
    a, b = ([tile(i) for i in want(k)] for k in (1, 2))
    r, ms = go(f"click({json.dumps(a + [verify])}); wait(600); click({json.dumps(b + [verify])})"); w = title("won", 5); check("wrong 0" in w["title"], f"two boards in one program: {ms:.0f} ms |", w["title"])
    r, _ = go(f"click(['200,{top + 300}', '700,{top + 200}'])"); check("Nothing at all changed" in r and f"200,{top + 300}" in r, "clicks that do nothing are told of, with their places |", r[:260].replace("\n", " "))
    taken.terminate(); moves = [l for l in taken.stdout if "UserInput" in l]; check(not moves, "none of it taken for the user's hand", moves[:3])
    p.terminate(); c.close(); print("FAILED" if fails else "ALL PASSED", fails); sys.exit(bool(fails))
