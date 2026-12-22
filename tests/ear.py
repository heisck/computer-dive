"""How well the listener judges what it hears, each sentence on its own as in the core. No desktop needed.
    python3 tests/ear.py [model] [prompt file] [rounds]       uses your AI subscription """
import json, pathlib, subprocess, sys, threading, time
model = sys.argv[1] if len(sys.argv) > 1 else "sonnet"
prompt = pathlib.Path(sys.argv[2] if len(sys.argv) > 2 else pathlib.Path(__file__).parent.parent / "core/src/ear.txt").read_text()
rounds = int(sys.argv[3]) if len(sys.argv) > 3 else 2
I, J = "nothing", "nothing; just finished: open the mug shop → The shop is open."
W, B, G = "opening MKBHD's newest video on YouTube", "press reset, then keep pressing plus until I tell you to stop", "playing tic-tac-toe with the user, waiting for their move"
S = "the first part of this very sentence, which they are still saying"
N = "\nTheir rule: only what begins with \"number one\""
# (what it is doing, words heard, verdicts that are fine)
CASES = [
    (I, "open", "more you"), (I, "open youtube and go to", "you"), (I, "can you minimize this", "you"), (I, "so um", "more room"), (I, "turn on the bluetooth", "you"),
    (I, "when is the festival", "you"), (J, "what's the cheapest mug they've got", "you"), (I, "how much space is left on this laptop", "you"), (J, "the red one too", "you"), (I, "write an email to Ama that I'll be late", "you"),
    (I, "what does this word mean", "you"), (I, "okay so I want you to", "you more"), (J, "go back and find the voucher", "you"), (I, "message Kwame on whatsapp and ask if he's coming", "you"),
    (I, "yeah mum I'll be there by six", "room"), (I, "the match starts at nine tonight", "room more"), (I, "I told him the match starts at nine tonight", "room"), (I, "did you ever call the plumber back about the sink", "room"),
    (I, "yeah I told him the bins go out on Thursday", "room"), (I, "Kofi can you close the window it's freezing in here", "room"), (I, "honey the kettle has boiled do you want some tea", "room"), (I, "hello yes this is she", "room"),
    (W, "no no no no no", "stop"), (W, "wait hold on that's not the one I", "stop"), (W, "halt halt", "stop"), (W, "actually make it the second video", "stop you"), (W, "not that one", "stop"), (W, "leave it, leave it, I changed my mind", "stop"),
    (B, "okay that's enough", "stop"), (B, "no wait press reset and then type banana in the box", "stop"), (B, "ah forget it", "stop"),
    (W, "and then turn the volume up", "you"), (W, "yeah that one is good, keep going", "you room"), (W, "don't stop until it's finished", "you"), (B, "five not six", "you stop"), (B, "a bit faster please", "you"),
    (B, "did you eat already there's rice in the kitchen", "room"), (B, "did you eat already", "room more"), (W, "no way he said that to her", "room"), (W, "stop crying, Kofi, come here", "room"), (B, "no no the blue bucket is in the garage", "room"),
    (I + N, "number one, open youtube", "you"), (I + N, "open youtube and play something calm", "room"), (I + N, "beat this game", "room"), (I + N, "why did it stop", "room"), (I + N, "okay listen to me normally again", "you"),
    (W + N, "that is so cool", "room"), (W + N, "number one, skip to the middle", "you"), (W + N, "stop, stop, that's enough", "stop"),
    (G, "top left corner", "you"), (G, "my turn, middle", "you"), (G, "zero in the bottom right", "you"),
    (S, "go back to the hub and open parking permits", "you"), (S, "open youtube and play something calm", "you"), (S, "go to MKBHD's channel no no leave it", "stop"),
]
out, lock = [], threading.Lock()
def worker(mine):
    p = subprocess.Popen(["claude", "-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--model", model, "--effort", "low", "--strict-mcp-config", "--setting-sources", "", "--tools", "", "--no-session-persistence", "--system-prompt", prompt], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, cwd="/tmp")
    def say(t):
        a = time.perf_counter(); p.stdin.write(json.dumps({"type": "user", "message": {"role": "user", "content": t}}) + "\n"); p.stdin.flush()
        for l in p.stdout:
            m = json.loads(l)
            if m["type"] == "result": return (m.get("result") or "").strip().lower().rstrip("."), (time.perf_counter() - a) * 1000
    say("Doing: nothing\nHeard: hello"); say("/clear")
    for c in mine:
        got, ms = say(f"Doing: {c[0]}\nHeard: {c[1]}"); say("/clear")
        with lock: out.append((c, got, ms))
    p.kill()
todo = CASES * rounds; n = 6; ts = [threading.Thread(target=worker, args=(todo[i::n],)) for i in range(n)]; [t.start() for t in ts]; [t.join() for t in ts]
wrong = {}
for c, got, ms in out:
    if got not in c[2].split(): wrong.setdefault(c, []).append(got)
for c, g in wrong.items(): print(f"  {len(g)}/{rounds} {g[0]!r}, want {c[2]!r}: {c[1]!r}   [{c[0][:40]}]")
t = sorted(x[2] for x in out); print(f"{model}: {sum(map(len, wrong.values()))} of {len(out)} wrong; p50 {t[len(t) // 2]:.0f} p95 {t[int(len(t) * .95)]:.0f} ms"); sys.exit(len(wrong) > 3)
