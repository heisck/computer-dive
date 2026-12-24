"""LibreOffice as text: what stands in a document and in a sheet, and that both can be worked by it, without a model."""
import re
from chain import *
bad = 0; home = pathlib.Path(os.environ["DIVE_RUN_HOME"]); docs = home / "Documents"; docs.mkdir(parents=True, exist_ok=True); env = {**os.environ, "HOME": str(home)}
def check(ok, name, *said): global bad; bad += not ok; print("ok  " if ok else "FAIL", name, "|", *(str(x)[:900 if not ok else 200].replace("\n", " / ") for x in said), flush=True)
def start(name, text): f = docs / name; f.write_text(text); return subprocess.Popen(["libreoffice", f"-env:UserInstallation=file://{os.environ['XDG_RUNTIME_DIR']}/lo", "--norestore", "--nologo", str(f)], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
c = Core("--no-model", "--no-ui", "--no-voice"); go = lambda s: c.ask({"t": "go", "code": s})[0]["r"]; look = lambda: c.look()["r"]
def until(what, limit=12):
    end = time.time() + limit
    while time.time() < end and not re.search(what, r := look()): time.sleep(.3)
    return r
long = "The market opened at six and by noon most of the yam had gone, " * 8 + "ENDMARK"
start("letter.fodt", report(["Dear Mr Owusu", "The tap leaks.", long])); title("letter.fodt", 40); go("window('maximize')"); r = until("The tap leaks")
check(all(w in r for w in ('"Dear Mr Owusu"', '"The tap leaks."', "The market opened at six")), "the text of a document is told", r); check("ENDMARK" not in r and "ENDMARK" in go("log(read('ENDMARK'))"), "a long paragraph is cut short, and read gives all of it")
check(len(re.findall(r'menu "File"', r)) == 1 and len(re.findall(r'"Font Name"', r)) <= 2 and re.search(r'textbox "Font Name" = "', r) and "Font Size" in r, "each menu and list once, a box by its name")
n = re.search(r'(d\d+) textbox "[^"]*" = "The tap leaks\."([^|\n]*)', r); check(n and "disabled" not in n[2], "a paragraph isn't told as disabled", n)
x = go(f"click('{n[1]}'); key('End'); type('', ' Please come.')"); check("The tap leaks. Please come." in look(), "and can be written in", x.split("</done>")[0])
x = go("click('Format')"); check("Paragraph" in x and "Character" in x, "a menu opens", x); go("key('Escape'); key('Escape')")
start("sales.fods", sheet([["Item", "Price", "Sold"], ["Yam", 3, 40], ["Rice", 4.5, 39], [], ["Beans", 6, ""]])); title("sales.fods", 40); go("window('maximize')"); r = until(r"row 2 .*Yam")
check(all(w in r for w in ("Item | Price | Sold", "Yam | 3 | 40", "Rice | 4.5 | 39")) and re.search(r"row 5 .*: Beans \| 6$", r, re.M) and "row 4" not in r and "row 6" not in r, "a sheet is told by its rows, without the empty ones", r)
at = dict(re.findall(r"\b([A-Z]) (\d+)", re.search(r"y of its row: (.*)", r)[1])); y = dict(re.findall(r"row (\d+) \(y (\d+)\)", r)); check(list(at) == list("ABCD"), "with the column after the last", at)
go(f"click('{at['D']},{y['2']}'); type('', '=B2*C2', {{enter: true}})"); check(re.search(r"Yam \| 3 \| 40 \| 120$", look(), re.M), "a cell is worked by its place", look())
go("click('Rice')"); check('= "A3"' in look(), "or by what is in it", look())
check("Bold" in r and "Sum" in r and "Save" in r, "the bars are told as well")
c.close(); print("FAILED" if bad else "ALL PASSED", bad); sys.exit(bool(bad))
