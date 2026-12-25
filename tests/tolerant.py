# What a program writes nearly right is taken, and what it can't know is told it at once. No model runs.
# Run with: scripts/headless.sh python3 tests/tolerant.py
import pathlib, sys
sys.path.insert(0, str(pathlib.Path(__file__).parent))
from lib import Core

c = Core("--no-model", "--no-ui", "--no-voice")
fails = 0

def check(name, code, want):
    global fails
    r = c.ask({"t": "go", "code": code}, limit=60)[0]["r"].split("</done>")[0]
    ok = want in r
    fails += not ok
    print("ok  " if ok else "FAIL", name, "" if ok else r[:300].replace("\n", " / "))

check("waiting gives something to ask about", 'log(wait(() => 1) && wait(5) === undefined, typeof wait(5))', "undefined")
check("a step gives something to ask about", 'log(say("x").valueOf())', "true")
check("a copy", 'const a = {d: new Date(0), m: new Map([[1, [2]]])}; const b = structuredClone(a); log(b.m.get(1)[0], b.d.getTime(), b.m !== a.m)', "2 0 true")
check("an address taken apart", 'const u = new URL("/a/../b?q=two+words#x", "https://Example.org:81/c/d"); log(u.href, u.host, u.searchParams.get("q"))', "https://example.org:81/b?q=two+words#x example.org:81 two words")
check("letters as they are seen", 'log([...new Intl.Segmenter().segment("e\\u0301👍🏽🇬🇭a")].length, [...new Intl.Segmenter("en", {granularity: "word"}).segment("Hi there!")].filter(s => s.isWordLike).length)', "4 2")
check("later", 'let n = 0; setTimeout(() => n++, 10); log(n, new TextDecoder().decode(new TextEncoder().encode("é")), crypto.randomUUID().length)', "1 é 36")
check("a number without quotes", 'log(d42 + "!", d7)', "d42! d7")
check("a name of its own goes over that", 'const d1 = 5; log(d1 + 1)', "6")
check("a reflex knows what is around it", 'const times = 3; function twice(x) { return x * times } log(reflex((s, io) => { log("seen", twice(2)); return io.stop("done " + twice(1)) }, {seconds: 2}))', "done 3")
check("a key called Print", 'key("Print"); key("Menu"); log("pressed")', "pressed\n")
c.close()
print(f"{fails} failed")
sys.exit(1 if fails else 0)
