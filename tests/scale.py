"""One system of coordinates on a screen that is set to 125%: the pointer, pictures, reflexes, free areas and the page all mean the same place.
   SCALE=1.25 SIZE=1920x1080 scripts/headless.sh python3 -u tests/scale.py"""
from lib import *
assert os.environ.get("SCALE") == "1.25" and os.environ["SIZE"] == "1920x1080", "run it with SCALE=1.25 SIZE=1920x1080"
page = pathlib.Path(os.environ["XDG_RUNTIME_DIR"], "scale.html")
page.write_text("""<title>scale</title><body style="margin:0;height:100vh;background:#fff;overflow:hidden"><div id=r style="position:absolute;right:20px;bottom:20px;width:60px;height:40px;background:#e02020"></div>""")
c = Core("--no-model", "--no-ui", "--no-voice", url=page.as_uri()); fails = 0
def check(n, ok, *x): global fails; fails += not ok; print("ok  " if ok else "FAIL", n, "|", *x)
def go(s): return c.ask({"t": "go", "code": s})[0]["r"]
def val(s): r = go(f"log(JSON.stringify({s}))"); print(r) if "FAILED" in r else 0; return json.loads([l for l in r.split("</done>")[0].split("\n") if l[:1] and l[0] in "[{"][-1])
go("page(() => { window.at = []; window.hits = []; addEventListener('mousemove', e => { at = [e.screenX, e.screenY] }); addEventListener('mousedown', e => hits.push([e.screenX, e.screenY, e.target.id])) })")
near = lambda a, b, t=1.5: abs(a[0] - b[0]) <= t and abs(a[1] - b[1]) <= t
check("the screen as pages count it", val("page(() => [screen.width, screen.height])") == [1536, 864])
# The user's own mouse, which pointing and clicking leave where it is.
sys.path.insert(0, str(REPO / "ui/tests")); import desktop
user = desktop.Desktop(); user.move(300 * 1.25, 400 * 1.25); user.pump(.5)
taken = subprocess.Popen(["gdbus", "monitor", "--session", "--dest", "org.computerdive.Shell"], stdout=subprocess.PIPE, text=True); time.sleep(.3)
for p in [(300, 400), (1000, 600), (1530, 858)]: go(f"hover('{p[0]},{p[1]}'); wait(80)"); a = val("page(() => at)"); check(f"the pointer goes to {p}", near(a, p), a)
box = val("page(() => { const b = document.getElementById('r').getBoundingClientRect(), o = __dive.origin(); return [b.x + o[0], b.y + o[1], b.width, b.height] })"); mid = (box[0] + box[2] / 2, box[1] + box[3] / 2)
check("the red box is past where clicks used to end", mid[0] > 1420 and mid[1] > 800, box)
r = go(f"click('{mid[0]},{mid[1]}')"); check("and the user's pointer is where it was", near(val("page(() => at)"), (300, 400)), val("page(() => at)")); check("a click there arrives", val("page(() => hits.at(-1))")[2] == "r"); check("the picture that follows is the screen, one to one", "w=1536 h=864; a place in it is that place on the screen" in r, r[-120:].strip())
area = [int(box[0] - 100), int(box[1] - 60), 170, 110]; r = go(f"picture({area})"); check("a part of the screen", f"x={area[0]} y={area[1]} w=170 h=110" in r and "i640,400" in r, r[-150:].strip())
go("page(() => { hits.length = 0 }); click('i%d,%d')" % (130 * 1.25, 80 * 1.25)); check("a place in that part", near(val("page(() => hits.at(-1))"), mid, 3), val("page(() => hits.at(-1))"))
r = go("page(() => { hits.length = 0 }); log(reflex((s, io) => { const b = s.find('#e02020', {tol: 40, min: 100}); if (b) { io.click(b.cx, b.cy); io.stop([s.x, s.y, s.w, s.h, b.cx, b.cy, b.w].map(Math.round).join()) } }, {seconds: 4}))"); check("a reflex finds and hits it", val("page(() => hits.at(-1))")[2] == "r", r[r.index("reason"):][:80])
r = go(f"page(() => {{ hits.length = 0 }}); log(reflex((s, io) => {{ const b = s.find('#e02020', {{tol: 40, in: {area}}}); if (b) {{ io.click(b.cx, b.cy); io.stop('hit') }} }}, {{seconds: 4, area: {area}}}))"); check("and in an area it is given, by the same places", "hit" in r and val("page(() => hits.at(-1))")[2] == "r")
rooms = val("room()"); check("free areas", rooms and max(q["x"] + q["w"] for q in rooms) <= 1537 and max(q["x"] + q["w"] for q in rooms) > 1300, rooms[:1])
taken.terminate(); moves = [l for l in taken.stdout if "UserInput" in l]; check("none of it taken for the user's hand", not moves, moves[:2])
c.close(); print("FAILED" if fails else "ALL PASSED", fails); sys.exit(bool(fails))
