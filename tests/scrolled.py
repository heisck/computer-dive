"""A page with a bar that stays at the top: how far down it stands is told right, it scrolls both ways also where only such bars are in view, and its end is its end. No model."""
from chain import *
PAGE = """<title>Long</title><div style="position:fixed;top:0;left:0;right:0;height:40px;background:#ddd"><button>Menu</button> <button>Basket</button></div><main style="padding-top:60px"><p>It begins here</p><div style="height:2600px"></div><p>It ends here</p></main>"""
run = pathlib.Path(os.environ["XDG_RUNTIME_DIR"]); f = run / "long.html"; f.write_text(PAGE); bad = 0
Core("--no-model", "--no-ui", "--no-voice").close(); p = other(sys.argv[1] if sys.argv[1:] else "chrome-read", f.as_uri()); w = title("Long"); c = Core("--no-model", "--no-ui", "--no-voice", env={"DIVE_WEB": ""})
go = lambda s: c.ask({"t": "go", "code": s}, limit=60)[0]["r"]; go("window('raise', 'Long'); wait('It begins here')")
def at(r): m = re.search(r"\[screen (\S+) of", r); return float(m[1]) if m else 0
def ok(what, good, r):
    global bad; bad += not good; print("ok  " if good else "FAIL", what, "" if good else r[:400].replace("\n", " / "), flush=True)
r = go("scroll(1)"); ok("a screen down", "scrolled" in r and 1.8 <= at(r) <= 2.2, r); r = go("scroll(1)"); ok("another, from where only the bar can be read", "already" not in r and at(r) > 2.5, r)
r = go("scroll(9)"); ok("down to the end", "It ends here" in r, r); r = go("scroll(1)"); ok("the end is told of", "already at the end" in r, r); r = go("scroll(-1)"); ok("up again", "already" not in r, r)
r = go("scroll(-9)"); ok("up to where it begins", "It begins here" in r, r); r = go("scroll(-1)"); ok("so is the top", "already at the top" in r and at(r) == 1, r)
c.close(); p.terminate(); print("FAILED" if bad else "ALL PASSED", bad); sys.exit(bool(bad))
