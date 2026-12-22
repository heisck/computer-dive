"""The first click right after a start arrives, though the window has only just come up. Half a minute of fresh starts, no model."""
from lib import *
end = time.time() + 30; n = lost = 0
while time.time() < end:
    c = Core("--no-model", "--no-ui", "--no-voice", url=FIXTURE); n += 1
    lost += "- sub" not in c.ask({"t": "go", "code": 'click("Subscribe")'})[0]["r"].split("<screen>")[1]; c.close()
print(f"{n} starts, {lost} lost"); print("FAILED" if lost else "ALL PASSED", lost); sys.exit(bool(lost))
