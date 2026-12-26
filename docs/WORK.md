# The work agreed on 2026-12-25

The one list of what is being done. An item is done when its check has passed, not when its code is written. Whoever finds something else that is wrong
adds it at the end and corrects it too. Nothing is handed back as "not looked at": what can't be settled stays open here, with the reason.

Rules for all of it
- **In general, never for a case.** No name of an app, page, person or test from the logs may stand in the code, the prompt or a saved note.
- Reproduce first, correct then, and leave the check in `tests/`. Old build and new build are compared under the same load.
- Nothing in the prompt where code can do it. No new approval questions. The user's own mouse and sound are never touched.
- Tests that use a desktop only through `scripts/headless.sh` (see "Where the work runs").

## A. What it writes on the screen
| | What is wrong | Done when |
|---|---|---|
| A1 | The dark box stays behind when an answer moves (12 of 12), so white words stand on a white page. | Box and words are together after every move, at 100 % and 125 %, and the words can be read on a white page. |
| A2 | Finished text moves (92 of 600 answers) and text moves while it is written (85 of 600), 320 pixels at the median. | Once the first letter is there it stays there. The place is chosen for the whole text. What comes up under it changes only its ground. |
| A3 | Reading time stops at 27 s, and a later answer wipes one that hasn't been read (85 of 581). | It follows from the length of the text, without a limit; an answer is only replaced once it could be read, unless the user speaks or it is about the same thing. |
| A4 | A font that was asked for came out as handwriting, and wide text was squeezed into a column (23 December). | The font asked for is the one drawn, checked on the pixels; text given a width uses it. |
| A5 | The click lands about 0.22 s before the cursor gets there (2,221 clicks). | The cursor is there when the click lands, 9 of 10 within one or two frames, at the price of at most 0.1 s a click; games and repeated clicks lose nothing. |

## B. What it does to the computer
| | What is wrong | Done when |
|---|---|---|
| B1 | The old clipboard is pasted when the app is slow (40 of 40 at 300 ms). | The right text at 0, 50, 100, 300, 600 and 1000 ms, with and without a clipboard history, and the old content is back afterwards. |
| B2 | `cancel()` doesn't stop a running game program (up to 76 s). | It ends within 100 ms, shown in a run, and the program after it starts at once. |
| B3 | It can't press buttons in its own panels: its clicks pass through. | It can press them by name; clicks by position still go to what lies underneath. |
| B4 | A job for a certain time lived in a running program and was lost. | Kept on disk, not in its memory. It runs once at its time. If that has passed while it was off, it says so when it is back and asks whether to do it now. It can be listed and taken back. |

### Result (B)
- **B1** (`tests/clipboard.py`, 36 of 36). Cause: the old content went back 60 ms after *any* transfer. Now it goes back from the side: once the text is seen in the field, else 20 s after the key (a field that can be read) or 10 s (one that can't, which the answer says); not at all if something else was copied meanwhile. 0 to 2000 ms busy, with a history, three in a row: right text each time (before: the old one, 40 of 40 at 300 ms). With a clipboard-reading GNOME extension, at load 30 to 50: 35 of 36, the three in a row once came short within 8 s (not seen again in two runs that allowed 20 s; cause not found). Open limit: an app that can't be read and is busy for over 10 s still gets the old text; if Dive ends inside those seconds the old content is lost.
- **B2** (`tests/cancel.py`). The next program starts 4 to 7 ms after `cancel()` (game, one that never yields, wait, wait for text, page script, command, loop), a long drag lets go after 9 ms (before: a 20 s game program ran on). "screen capture failed": the main checkout's `core/target/release/dive` is older than its `eyes/dive_eyes.py`, which ends silently without an input pipe; rebuild it before comparing. The error now says how the helper ended. A long drag through the extension needs the new extension (next login).
- **B3** (`tests/own_panels.py`, also at 125 %). Widgets and the recording panel send their controls with their bounds; they are listed as `p1 button "…"` and `click` presses them by number or name; clicks by place pass through as before. A name an app has too means our own while the panel is up.
- **B4** (`tests/timed.py` with the stand-in model, `timed.rs` unit tests with the clock given). `later()`/`unplan()`, kept in `timed.json` in the data folder.
- **Not checked**: no run with the real model (the shared allowance was low); a job falling due while another is running; a real suspend or locked screen. Dive has to be on and the computer awake at the time (it does not wake it). `tests/reflex.py` "clicking as fast as it goes" failed at load 15 to 25 (161 and 248 of 300), and as much with the build before these changes (185): to be run again on a quiet machine.

## C. Programs that fail
119 of 2,420 failed; 71 of them through our code (4 corrected before). The table of causes is in the section "Causes" below.
| | What is wrong | Done when |
|---|---|---|
| C1 | `open`, `tab` and `window` refuse names that Dive itself has shown. | A name it has shown is always taken, by one common way of comparing names. |
| C2 | "has not come up" though the page is in front (5 times, 10 s each). | Reproduced, the cause known, corrected. |
| C3 | Numbers, bare names and old ids are refused; `read` fails when it finds nothing; programs for games lose what is around them; things missing from the language. | Each has a check that failed before. |
| C4 | Controls that are there but can't be reached, off for a moment, or listed twice. | Each has a check that failed before. |
| C5 | By name or by place? Names say when they miss, places don't. | One way through: a name where there is one, and a place is turned into the control under it at no cost that can be measured; a place that hit nothing is said so. |

**Result (branch work/names).** C1: windows, apps and tabs are compared one way (`matching::title`, `matching::window`); app
names a program calls itself, commands and window classes count. No test of its own yet. C2: while a page is still being sent
Chrome tells no address for it, so `open` waited 10 s and said it had not come; it now goes by the address field and says
"still loading" (check in `tests/theirs.py`). C3, C4: `tests/tolerant.py`, old build failed 16 of 21 and new 0 (then one mislabelled check was dropped: 20 now). C5: a click
by place on the desktop says which control it was, or that none was seen; looked up in the last look, so no further question to
an app; the added time was not measured and no test holds it. Still to do: the same for place clicks in our own browser; checks for C1, the file
dialog, `media` and doubled fields; measured timing; runs with the real model.

## D. Time
| | What is wrong | Done when |
|---|---|---|
| D1 | A look with a picture takes 0.36 s, one without 0.02 s. | Known where it goes, and only as much waiting as the screen needs. |
| D2 | Fixed waits: those after `say`, `see` and `read`, first in a program or in a block never end early (up to 11 minutes lost). | They end as the others do. Waiting on purpose (a loop, a time asked for) stays whole. |
| D3 | An app that is open already takes 0.5 s to come up, 0.4 s of it waiting for text that never comes. | It is in front and usable within 0.15 s. |
| D4 | Steps that end in nothing to do (483), half of the sentences only broken off. | Half sentences wait for their end without waking the model, while a stop and a correction are as quick as before. |

Result (D2 to D4; D1 was handed to the helper on what comes before the model):

- D2: only a bare `wait(n)` straight after an action ended early. Now any wait up to 5 s does, as the first statement, after a look, in a block or a helper; loops, a second turn of one call site, and waits where nothing new comes stay whole. Over 5 s it ends only once the screen was at work for 2 s and then still for 3 s, and nothing plays; a time the user named stays whole. Test pages, content at 1.5 s: 5.1 s -> 1.6 to 1.75 s; `click; say; wait(3000)` 3.15 -> 0.35 s; after a condition wait 4.6 -> 0.95 s; a 20 s wait for a job of 3.5 s -> 5.8 s. `tests/waits.py`.
- D3: an app with nothing to read was waited for every time; now once per process: reopen 440-540 ms -> 29-42 ms. A file opened in a slow app was reported before its window was there; now it returns when shown (already shown: 640-845 -> 94 ms). `tests/opening.py`.
- D4: half sentences said during a job now wait for their rest (1.5 s pause, 4 s at most); a job said to be done isn't reminded of. Replay of the logged sessions: 1194 messages during work -> 730, 0 lost, 0 of 539 whole sentences delayed; halves delayed 2.1 s median. Idle speech is left as it was: holding it would delay real requests. `tests/halves.py`.

## E. Thinking
Sonnet 5.6 can't be told not to think, and has no fast mode (asked for, it ran as `standard`; the documentation names other models, billed as extra credits).
**The rule:** the shorter one is kept if it is quicker and at most 4 to 5 points less often right.

**A cap does nothing.** Three jobs that need long thought, thinking tokens: as now 181, 556, 213; `MAX_THINKING_TOKENS` 1024: 155, 547, 210; 500: 166, 714, 182; 100: 221, 654, 201; 0: 158, 717, 82. A budget of 1024 sent past the CLI: 126, 725, 178.
A budget of 100, `disabled` and an effort `minimal` are refused by the service (400). What is left is the wording.

**One request at a time** (`bench/minds.py 4`, 26 jobs, four rounds, all ways at the same moment; right by what the program would have done; ms, median, p95):

| | Only doing (8 jobs): begins | Needs thought (14): begins, written | Needs long thought (4): begins, written | Right, of 104 |
|---|--:|--:|--:|--:|
| low, as now | 1184 | 2078, 2420 | 3684 (11544), 3886 (14357) | 104 |
| low, Anthropic's line for the least thinking | 1180 | 2081, 2392 | 4066 (13244), 4338 (15124) | 104 |
| low, "never think before you write, let the program do the sums" | 1234 | 1962, 2373 | **1400 (2117), 3262 (4565)** | 103 |
| medium (208 runs) | 1190 | 2202, 2546 | 3705 (11175), 4608 (13361) | 206 of 208 |
| high | 1154 | 2656, 2936 | 4648 (11342), 5734 (14870) | 104 |

So more effort is no better here and slower. Whether the third line holds in whole jobs on a real desktop is measured below.
## E. Thinking
Sonnet 5.6 can't be told not to think, and has no fast mode (asked for, it ran as `standard`; the documentation names other models, billed as extra credits).
To compare on real jobs, short ones and ones that need thought: low as now, low with the shortest thinking, medium, high.
**The rule:** the short one is kept if it is quicker and at most 4 to 5 points less often right.

## F. Voice
| | What is wrong | Done when |
|---|---|---|
| F1 | Noise behind the speaker ends up in a cloned voice. | The recording is cleaned before it is learnt; measured on speech with fan, street and room noise mixed in: less noise in the copy, the voice as like as before. |

**Result** (MEASUREMENTS.md §29). Cause: what was read was learnt as it was; only very loud noise was refused. Now DPDFNet-2 (10 MB, fetched with the voice)
cleans the recording before the checks and the learning; what is heard while Dive is used is untouched. Copies from noisy recordings (19): floor -38 to -59 dB,
likeness 0.62 to 0.64; echo (8): -32 to -47 dB, 0.65 to 0.65; clean (4): likeness 0.74 to 0.73, within the spread. Noise about as loud as the voice is refused with
the same line as before. A voice learnt before is cleaned once, the old recording kept as `mine.before.wav`. Held by `voice/tests/test_speak.py`.
Not done: picking the cleanest stretch of a reading, since the model needs exactly the words of the whole sentence; a reading with too little left of it asks again.
Open: the panel flow with a real microphone and `tests/talk_to_me.py` (uses the subscription) were not run; no timing on a laptop at rest.
## G. Every step from the screen to the act
Asked for on the 25th in the evening: everything around the model in milliseconds, always the same, on a busy laptop too, and from the picture to the act within a second where the model allows it. It goes on until the job is done.
| | Part | Done when |
|---|---|---|
| G1 | **Before the model**: seeing that something changed, the picture, the text, the message | A list of every step with its time, quiet and under load. What is sent is ready beforehand: 10 ms at the median from "the program is over" to "sent", p95 close to it, and nothing sent that is older than the last change. |
| G2 | **The model**: how much it is sent, how long until the first sign, why it asks and looks again, when it gives up | Fewer and shorter steps for the same jobs; it stops only when the job is done or can't be done by anybody. |
| G3 | **After the model**: from the first letter it writes to the act on the screen | Each kind of act with its time; what is ours in single milliseconds; nothing waits that needn't. |

## Not changed, on purpose
- The listener keeps judging every half-heard phrase with the present model: a smaller one could miss what the user says.
- The language of the programs: 100 lines run in 2 ms.

## Where the work runs
- **On the laptop:** everything with a desktop, and the Rust builds. `scripts/turn.sh desk|build|alone CMD` takes turns, so that tests run side by side without upsetting each other's times. Each piece of work has its own worktree and its own `core/target`.
- **On Google Colab (2 cores, no GPU):** long work on numbers and sound. A copy of Fedora 45 stands there with the same tools as the laptop. Its two cores are slow for builds (the first took 42 minutes beside the voice work; all 83 of the core's own tests passed there), and it refuses what GNOME needs to run at a usable speed (over 90 seconds just to start), so desktop tests stay here.
- **Never on Colab:** session logs, the user's voice, sign-ins.
To be filled in once it stands.

## Found on the way
