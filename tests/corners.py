"""A line drawn through many places reaches every corner, for an app that hears of the pointer once a frame, as drawing pages do. No model."""
import math
from chain import *
page = pathlib.Path(os.environ["XDG_RUNTIME_DIR"], "draw.html"); page.write_text("""<title>draw</title><body style='margin:0;height:100vh;background:#fff'><script>
let p=[];onpointerdown=e=>{p=[[e.screenX,e.screenY]]};onpointermove=e=>{if(e.buttons)p.push([e.screenX,e.screenY])};
onpointerup=e=>{p.push([e.screenX,e.screenY]);document.title='drawn '+p.map(q=>q.map(Math.round).join(',')).join(' ')}</script>""")
c = Core("--no-model", "--no-ui", "--no-voice", url=page.as_uri()); title("draw"); time.sleep(1); bad = 0
star = [(400 + r * math.sin(i * math.pi / 5), 420 - r * math.cos(i * math.pi / 5)) for i in range(11) for r in [(60, 25)[i % 2]]]; box = [(200, 300), (330, 300), (330, 400), (200, 400), (200, 300)]; zig = [(500 + 14 * i, 300 + 40 * (i % 2)) for i in range(16)]
for name, way in (("a star", star), ("a box", box), ("a tight zigzag", zig)) * 3:
    way = [(round(x), round(y)) for x, y in way]; t = time.time(); r = c.ask({"t": "go", "code": f"drag({json.dumps([f'{x},{y}' for x, y in way])})"})[0]["r"]; ms = (time.time() - t) * 1000
    time.sleep(.2); w = title("drawn", 5); got = [tuple(map(int, q.split(","))) for q in re.findall(r"\d+,\d+", w["title"])]
    off = [min(math.dist(a, b) for b in got) for a in way]; ok = max(off) <= 2; bad += not ok; print("ok  " if ok else "FAIL", f"{name}: every corner is reached | furthest off {max(off):.0f} px, {sum(o > 2 for o in off)} of {len(off)} cut, {len(got)} places heard, {ms:.0f} ms", flush=True)
c.close(); print("FAILED" if bad else "ALL PASSED", bad); sys.exit(bool(bad))
