"""How well the listener tells whom words are meant for, with what the core gives it along: what it is doing, and the last two minutes of talk and answers.
    python3 tests/hearing.py [model] [prompt file]      uses your AI subscription, about 140 short questions; no desktop needed
The cases of ear.py, and stretches of talk: one thought in several pieces, answers to what it showed, being missed and saying it again, turning from a person to it and back."""
import json, pathlib, re, subprocess, sys, threading, time
R = pathlib.Path(__file__).parent.parent
model = sys.argv[1] if len(sys.argv) > 1 else "sonnet"; prompt = pathlib.Path(sys.argv[2] if len(sys.argv) > 2 else R / "core/src/ear.txt").read_text()
H = lambda *t: [(10 + 6 * i, "heard", x) for i, x in enumerate(reversed(t))][::-1]
S = lambda ago, t: (ago, "showed", t)
# (doing, lately [(seconds ago, what, words)], now, verdicts that are fine)
CASES = [
    ("nothing; just finished: let's play chess against each other", [S(9, "You have white. Say your move.")], "okay so pawn to e four for me", "go you"),
    ("nothing; just finished: open the report", [S(20, "Which one, March or April?")], "the second one", "go you"),
    ("nothing; just finished: find me a flight to Accra", [S(12, "Cheapest: 640, leaves at 6 am.")], "that is way too early for me", "go you"),
    ("nothing; just finished: make a poster for the bake sale", [], "you know what I was thinking the title could be a bit more playful you know like something the kids would laugh at", "go you"),
    ("nothing; just finished: make a poster for the bake sale", H("so what I had in mind is that at the top we have the name of the school"), "and then below that uh the what do you call it", "you go more"),
    ("nothing; just finished: open my calendar", H("move the dentist to Friday"), "I said move the dentist to Friday", "go you"),
    ("nothing; just finished: open my calendar", H("the dentist thing put it on Friday", "Friday not Thursday"), "are you even listening to me", "go you"),
    ("nothing", H("this thing never listens"), "Claude", "you go"),
    ("nothing; just finished: play some jazz", H("so are you coming on Saturday", "I don't know I have to ask my sister"), "skip this song", "go you"),
    ("sorting the holiday photos into folders", H("so are you coming on Saturday", "I don't know I have to ask my sister"), "bring the big pot when you come", "room"),
    ("sorting the holiday photos into folders", H("so are you coming on Saturday", "I don't know I have to ask my sister"), "and put the blurry ones in a folder of their own", "go you"),
    ("sorting the holiday photos into folders", H("my laptop is so slow these days", "did you try to restart it"), "just go to settings and remove the programs you don't use", "room"),
    ("nothing; just finished: check the train times", [S(70, "Next one: 14:10, platform 3."), *H("hi it's me", "no I'm still at home")], "tell your brother to pick me up at three", "room"),
    ("nothing; just finished: check the train times", [S(40, "Next one: 14:10, platform 3.")], "and what about the one after that", "go you"),
    ("filling in the tax form", H("has the baby eaten"), "use my work address not the home one", "go you stop"),
    ("filling in the tax form", H("has the baby eaten"), "she had some porridge this morning", "room"),
    ("filling in the tax form", [], "krasi weh the bam o tuli", "room more"),
    ("what this very sentence asks for, begun while they are still saying it", [], "open the shared folder and look for the budget from last year the one that Esi made", "go you"),
    ("what this very sentence asks for, begun while they are still saying it", [], "open the shared folder oh no leave it", "stop"),
    ("nothing; just finished: write a letter to the bank", [S(15, "Here it is. Shall I send it?")], "yes", "go you"),
    ("nothing; just finished: write a letter to the bank", H("did you feed the dog", "not yet"), "okay do it now please he is hungry", "room"),
    ("translating the menu", H("look at this it is translating the whole menu", "wow how did you get that"), "you just talk to it and it does everything", "room"),
    ("translating the menu", H("look at this it is translating the whole menu", "wow how did you get that"), "do the desserts as well", "go you"),
]
def old(c):
    """A case of ear.py, put the way the core puts it now."""
    d, heard, fine = c; d, _, sure = d.partition(L); d, _, rule = d.partition("\nTheir rule:"); d, _, room = d.partition("\nJust said in the room, not to the assistant: ")
    d = d.replace("the first part of this very sentence, which they are still saying", "what this very sentence asks for, begun while they are still saying it")
    return d + (f"\nTheir rule:{rule}" if rule else "") + (L if sure or c[0].endswith(L) else ""), H(*re.findall(r'"(.*?)"', room)), heard, fine.replace("you", "you go")
src = (R / "tests/ear.py").read_text(); L = re.search(r'const SURE: &str = "(.*?)";', (R / "core/src/ear.rs").read_text())[1].replace("\\n", "\n")
ns = {"pathlib": pathlib, "re": re, "__file__": str(R / "tests/ear.py")}; exec(src[src.index("I, J ="):src.index("out, lock")], ns); CASES += [old(c) for c in ns["CASES"]]
def message(d, lately, now):
    # As `Hub::context` and `Ear::judge` write it.
    rule = re.search(r"\nTheir rule:.*", d); look = L if d.endswith(L) else ""; d = d.replace(look, "") if look else d; d = d.replace(rule[0], "") if rule else d
    lines = "".join(f'\n- {a} s ago, {"it showed" if k == "showed" else "heard"}: "{t}"' for a, k, t in sorted(lately, key=lambda x: -x[0]))
    return f'Doing: {d}{chr(10) + "Lately:" + lines if lines else ""}{rule[0] if rule else ""}{look}\nNow: "{now}"'
if __name__ == "__main__":
    out, lock = [], threading.Lock()
    def worker(mine):
        p = subprocess.Popen(["claude", "-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--model", model, "--effort", "low", "--strict-mcp-config", "--setting-sources", "", "--tools", "", "--no-session-persistence", "--system-prompt", prompt], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, cwd="/tmp")
        def say(t):
            a = time.perf_counter(); p.stdin.write(json.dumps({"type": "user", "message": {"role": "user", "content": t}}) + "\n"); p.stdin.flush()
            for l in p.stdout:
                m = json.loads(l)
                if m["type"] == "result": return (m.get("result") or "").strip().lower().rstrip("."), (time.perf_counter() - a) * 1000
        say('Doing: nothing\nNow: "hello"'); say("/clear")
        for c in mine:
            got, ms = say(message(*c[:3])); say("/clear")
            with lock: out.append((c, got, ms))
        p.kill()
    n = 8; ts = [threading.Thread(target=worker, args=(CASES[i::n],)) for i in range(n)]; [t.start() for t in ts]; [t.join() for t in ts]
    wrong = [(c, got) for c, got, _ in out if got not in c[3].split()]
    for c, got in wrong: print(f"  {got!r}, want {c[3]!r}: {c[2]!r}   [{c[0][:60]!r}]")
    t = sorted(x[2] for x in out); print(f"{model}: {len(wrong)} of {len(out)} wrong, {sum(g == 'room' for _, g in wrong)} of them unheard and {sum(set(c[3].split()) <= {'room', 'more'} for c, _ in wrong)} taken for no reason; p50 {t[len(t) // 2]:.0f} p95 {t[int(len(t) * .95)]:.0f} ms")
    sys.exit(len(wrong) > 6)
