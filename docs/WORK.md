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

### Result (A)
- **A1.** Our windows are override-redirect X windows, whose moves only their actors report: the Shell extension follows those (before the redraw). Glass left behind at 125 %: 12 of 12 → 0 of 12. Words no longer depend on the glass: every bubble and card has a dark tint of its own under them, words without a bubble a dark or light edge, and no bubble edge lies behind letters. `ui/tests/host_test.py` checks contrast on pixels, with the glass, without it and without the extension.
- **A2.** The place is chosen for the whole text (the first letter waits up to 300 ms for it, within which 594 of 600 logged answers were whole), and for a slow stream with room to grow downwards. What comes up under finished words only gives them a bubble; "move it there" still moves. `web.test.mjs` "once a letter of it can be seen…", `tests/place.py`.
- **A3.** Reading time, the same in core and page, without a ceiling: 1.2 s + 0.3 s a plain word; longer words, numbers, paths, code, unspaced scripts and new lines count more (40 words 13.2 s, 200 words 61 s). It stays that long and up to 12 s more. **The rule for who may replace an unread answer:** an answer to something the user has said since the last one, or a question to them, takes its place at once and drops what still waited; the same words restyled change where they stand; anything else waits its turn on the screen, never in the program; the work's own `erase()` leaves unread words; the user's "clear" and a click wipe it. `web.test.mjs`, `tests/place.py`, a Rust unit test.
- **A4.** Families kept in two kinds of file got the one that can't be drawn when a weight between or a narrow one was asked for; a look that came after the words left large letters in a narrow column; `fill: 'none'` filled; names beginning with "hand" were handwritten; drawn text near the right edge was squeezed. `draw` text also takes `at`. Old Type 1 families (3 here) can't be drawn at all: the system puts another in their place, so the model is no longer told of them. All 38 listed fonts differ on pixels from our own and from the stand-in, by `draw()` and `say()`, at 100 and 125 %: `ui/tests/fonts.py`.
- **A5.** The cursor flies 70 ms to where it acts, starting when the place is known, and the input waits until 75 ms after it left. No wait for the same place again, after the third act of a run, or without windows (`--no-ui`). After the join it was seen on time in only 54 % of 80 clicks (125 %: 72 to 87 %): a click that landed inside the animation tick started another animation loop, one more for every click, and each sent the host every picture again (84 pictures of the click's rings in 12 frames; `web.test.mjs` "however many clicks"). With one loop, on pixels, 80 clicks: within two frames 100 % (125 %: 99 %); p95 16 ms late (21); a click takes 111 / 125 ms at the median / p95 (125 / 140). The old build: 2 %, a click 61 / 110 ms. A second act at nearly the same place no longer makes the one after it wait. `tests/arrive.py`, a Rust unit test.
- **The buttons of the voice panel** were sometimes dead at 125 %, in the old build too: the area that takes clicks was told to the desktop before it had seen the panel grow, and was cut to the old size. It is told again when the window has its new size. `ui/tests/clone.py`, without the fix 2 of 10 runs failed, with it 0 of 14.
- **The user's pointer** could wear the shape of the place that was clicked: see "Found on the way".
- **The screen tests** wait for what they look for instead of a fixed time, and `clone.py`, `host_test.py`, `fonts.py` and `place.py` now also pass on a screen at 125 %.

## B. What it does to the computer
| | What is wrong | Done when |
|---|---|---|
| B1 | The old clipboard is pasted when the app is slow (40 of 40 at 300 ms). | The right text at 0, 50, 100, 300, 600 and 1000 ms, with and without a clipboard history, and the old content is back afterwards. |
| B2 | `cancel()` doesn't stop a running game program (up to 76 s). | It ends within 100 ms, shown in a run, and the program after it starts at once. |
| B3 | It can't press buttons in its own panels: its clicks pass through. | It can press them by name; clicks by position still go to what lies underneath. |
| B4 | A job for a certain time lived in a running program and was lost. | Kept on disk, not in its memory. It runs once at its time. If that has passed while it was off, it says so when it is back and asks whether to do it now. It can be listed and taken back. |

### Result (B)
- **B1** (`tests/clipboard.py`, 41 of 41). Cause: the old content went back 60 ms after *any* transfer. Now it goes back from the side: once the text is seen in the field, else 20 s after the key (a field that can be read) or 30 s (one that can't, which the answer says); not at all if something else was copied meanwhile. 0 to 2000 ms busy, with a history, three in a row: right text each time (before: the old one, 40 of 40 at 300 ms). Before Dive clicks or presses a paste key, and when it ends, the old content goes back at once: without that a paste of the user's own words right after found Dive's text (`tests/apps.py` failed on it). Three in a row: a history that reads late was taken for the app, so the next paste replaced the text (`three pastes with a history that reads late`); that this was what happened once at load 30 to 50 is not shown, it did not come again. Open: an app that can't be read and is busy for over 30 s, or one that asks more than half a second after a slow history, still gets the old text.
- **B2** (`tests/cancel.py`). The next program starts 4 to 7 ms after `cancel()` (game, one that never yields, wait, wait for text, page script, command, loop, and what a sound set off), a long drag lets go after 9 ms (before: a 20 s game program ran on). "screen capture failed": the main checkout's `core/target/release/dive` is older than its `eyes/dive_eyes.py`, which ends silently without an input pipe; rebuild it before comparing. The error now says how the helper ended. A long drag through the extension needs the new extension (next login).
- **B3** (`tests/own_panels.py`, also at 125 %). Widgets and the recording panel send their controls with their bounds; they are listed as `p1 button "…"` and `click` presses them by number or name; clicks by place pass through as before. A name an app has too means our own while the panel is up. The recording panel reported its buttons as they stood while it unfolded (Record 22 x 14 and 100 px off), and pressing by name missed them; they are now reported where they end up (`ui/tests/web.test.mjs`).
- **B4** (`tests/timed.py` with the stand-in model, `timed.rs` unit tests with the clock given). `later()`/`unplan()`, kept in `timed.json` in the data folder. A job due while another runs waits up to a minute, then goes along beside it; while the screen is locked it is kept and then asked about; a clock that jumps over the time asks.
- **Also found**: raising a window that is not yet drawn said "raise did nothing" after 0.8 s, and the click after it was refused (`tests/apps.py`, now 3 s). A minimised window was reported before the focus had left it (`tests/front.py`). `tests/apps.py` went on after its own raise had failed, in the old build too: the test was wrong there. A game program sent while the one before it was ending went into a queue nobody read and was refused with "run it again" (20 of 40 back to back, since the play is kept between programs); it now gets a new play (`tests/reflex.py`).
- **Measured**: `tests/reflex.py` alone on the machine, old and new by turns, three each, all passed: clicks in 5 s 539, 540, 539 old and 540, 545, 538 new; reaction 65.8 to 66.4 ms old, 65.4 to 66.8 ms new; no ball lost. `ui/tests/host_test.py` 70 and, without the extension, 57 checks.
- **Not checked**: no run with the real model; a real suspend (only a clock that jumps). Dive has to be on and the computer awake at the time (it does not wake it).

## C. Programs that fail
119 of 2,420 failed; 71 of them through our code (4 corrected before).
| | What is wrong | Done when |
|---|---|---|
| C1 | `open`, `tab` and `window` refuse names that Dive itself has shown. | A name it has shown is always taken, by one common way of comparing names. |
| C2 | "has not come up" though the page is in front (5 times, 10 s each). | Reproduced, the cause known, corrected. |
| C3 | Numbers, bare names and old ids are refused; `read` fails when it finds nothing; programs for games lose what is around them; things missing from the language. | Each has a check that failed before. |
| C4 | Controls that are there but can't be reached, off for a moment, or listed twice. | Each has a check that failed before. |
| C5 | By name or by place? Names say when they miss, places don't. | One way through: a name where there is one, and a place is turned into the control under it at no cost that can be measured; a place that hit nothing is said so. |

**Result (branch work/names).** Held by `tests/tolerant.py` (old build fails 17 of 26, now 0), `tests/places.py` (13 of 18, now 0; both
also at 125 %), `tests/theirs.py` (Chrome 51 of 51, also at 125 %) and `matching.rs` `both_sides` (one table of cases, `tests/matching.json`,
for the core's rules and the pages' `matching.js`).
- **C1.** Windows, apps and tabs are compared one way (`matching::title`, `matching::window`): names a program calls itself, commands and
  window classes count, a window's title ends in the browser's name, a number no tab stands at is part of a name.
- **C2.** While a page is being sent the browser tells no address for it, so it goes by the address field and says "still loading". Firefox
  gave nothing for that field, being asked for more text than there is: 10 of 10 opens of a slow page said "has not come up" after 10 to 12 s,
  before this work and with half of it. The same fault kept a field's text from `see(…, {all: true})`.
- **C3, C4.** Loose names that still can't press the wrong thing (ties are told), closest names in errors, old and bare numbers, the missing
  parts of the language, a control that is off for a moment or far below, a field listed twice, a dialog that has closed, media in both browsers.
- **C5.** A click by place says what it was on and goes onto a small control it only just misses, on the desktop and in our own browser; a
  name that changed its count is found where it was; a control without a name has a number. 60 clicks a run by place, old and new by turns:
  median 12.9 and 10.1 ms before, 8.1 and 7.9 now (p95 18.2 and 15.3 -> 14.7 and 12.5); in our browser 34.7 and 28.4 -> 29.8 and 24.7.
- **Found in the joined version and corrected.** A click by name on a GTK button in a window that had just opened could go to the window
  under it while GNOME was still growing it (seen 1 of 16 at normal speed): for 3 s after a window comes its buttons are pressed by their
  action. A minimized window could still pass for the one in front for a moment.
- **Seen once under load, not traced:** `tests/chain.py` 1 of 3 runs (its browser window was not in front); `tests/theirs.py firefox` 2 of 4
  runs failed in tab and scroll steps at load 29 (51 of 51 in the other two).
- **Not run:** the real model.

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
- D1: its result is under G1.
- After the joining, each found by a check that failed first: a wait ended while a waiting sign was still going round, since the screen watch leaves out what moves by itself (first statement: 1.3 s, with nothing there yet); a wait for a command left running ended at what came up on the screen (523 ms of 4 s); the last thing such a command printed could be missing from its file; the list of windows to compare with came back empty on a busy desktop, so another app was reported as the one opened (2 of 4 with the desktop held up by a throwaway change to the extension, 0 of 4 after; the check reads what is said but doesn't hold the desktop up); a file opened in an app that takes over 3 s was reported before its window was there (the limit is 8 s now, and a window that already had the file is brought forward after 3 s: 8.1 s before that); on a busy page the user's mouse was not known to be theirs, as its moves arrive several at a time (stalls of 60 to 250 ms: 3 of 3 missed). `tests/waits.py`, `tests/live.py`, `tests/opening.py`, `tests/this.py`.
- The checks that failed in the old build too. `live.py` "the rest of it is there later": Dive, the command's file said `exit 0` before its last line was read. `looking.py` "a whole one is as before": the test, which wanted 1280 where a whole picture is as wide as the screen. `this.py` (3): the test, at 125 % it pointed in window places where the screen counts 1.25 times as many, so they failed there and passed at 100 %; the missed hand on a busy page above was found beside it. `snap.py`: the test, a worktree has neither the venv nor the recordings (`local()` in `tests/lib.py`, also for `voice.py` and `over_video.py`).
- At the end `waits`, `live`, `looking`, `this`, `snap`, `opening`, `halves` and `holding` passed at 100 % and at 125 % (1920×1080), one run each, load 4 to 15. Under load 6 to 34 one plain `wait(1200)` in `live.py` once ended at 1.14 s; 16 traced repeats waited in full and the cause is not found. `voice.py` and `over_video.py` were changed only in where they look and were not run. No run with the real model.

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

So more effort is no better here and slower. The third line does not hold in whole jobs:

**Whole jobs** (`tests/varied.py`, 17 jobs, 1920×1080 at 125 %, both wordings at the same moment, load 5 to 56; two builds of the joined state that differ only in the paragraph on thinking; the new one had been put into that paragraph in our own words and also said not to write down what came of the last step). 47 pairs: three rounds, but "sheet", "writer", "slides" and "terminal" only two, since the allowance had reached its limit.

| 47 jobs each | Time to done, median (p95), mean | Right | Turns a job | Pictures asked for | Turns with a thought | A program begins, median (p95) |
|---|--:|--:|--:|--:|--:|--:|
| low, as before: think only after a failure | 7 s (28), 9.4 | 44 | 2.60 | 44 | 61 of 122 | 1632 ms (3155) |
| low, never think, let the program do the sums | 7 s (27), 10.5 | 43 | 2.74 | 53 | 60 of 129 | 2056 ms (3138) |

- Pair by pair the new one took 1.1 s longer on average (95 %: 0.6 s shorter to 2.8 s longer), quicker in 18, the same in 10, slower in 19. Right: 2 points less often (95 %: 11 less to 4 more), so the runs can't tell whether it keeps within the 4 to 5 points.
- It thinks as often as before. What it saves in the few requests that need long thought doesn't show in jobs like these, where few do.
- With the new one a clear request was answered twice with nothing but `-`, and nothing was done; with the old one never.
- **Kept: the old wording**, since the new one isn't quicker.
- "typos" was wrong in 5 of 6 runs. In four of them, with both wordings, it was our own fault: see "Found on the way". The two builds were left as they were for the comparison, so it is in both columns. One "shopping" of the new wording counts as wrong although its program was right: the file may have been read before the editor had written it (it does so 16 to 143 ms after the key, 50 tries, none lost). `varied.py` now waits up to 2 s for it; no job in the table was judged that way that writes a file.

## F. Voice
| | What is wrong | Done when |
|---|---|---|
| F1 | Noise behind the speaker ends up in a cloned voice. | The recording is cleaned before it is learnt; measured on speech with fan, street and room noise mixed in: less noise in the copy, the voice as like as before. |

**Result** (MEASUREMENTS.md §29). Cause: what was read was learnt as it was; only very loud noise was refused. Now DPDFNet-2 (10 MB, fetched with the voice)
cleans the recording while it is read, before the checks and the learning; what is heard while Dive is used is untouched. Same 116 recordings both ways, as it was /
cleaned: copy floor at 20 to 5 dB -43..-32 / -61..-59 dB, likeness 0.69..0.57 / 0.70..0.64, echo -31 / -47 dB, without noise 0.74 / 0.73; words wrong 1 / 0 of 2,668.
Wait after the last word on the laptop 0.07 to 0.16 s (nothing else of ours running). Noise about as loud as the voice is refused with the same line as before. A
voice learnt before is cleaned once, the old recording kept as `mine.before.wav`. Held by `voice/tests/test_speak.py` and `tests/clone_panel.py`.
Settled: **no stretch of the reading is picked out.** After cleaning, the copy's floor at 20 to 5 dB (-59 to -61 dB) is that of a reading without noise (-58), so
there is no background left for a better stretch to lose, and a part of the sentence would need its words cut to match. **A real microphone in a real room:** public
recordings made with an iPad and an iPhone in an office, a conference room and a living room, 19 learnt both ways: background in the recording -30 -> -69 dB, in the copy
-28 -> -35, likeness of the copy 0.59 -> 0.62, none refused, 3 and 3 words of 285 wrong. A studio recording gives -49 dB and 0.71: the room's echo stays, noise is what
is taken out. The user's own microphone and voice were not touched. **`tests/talk_to_me.py`** needs the real model; for its runs see
"Found on the way". The call that opens the panel, `clone()`, is also made in `tests/clone_panel.py`. On the joined version: `voice/tests` 187 of 187,
`tests/clone_panel.py` and `tests/own_voice.py` (load 10 to 18; at 40 its last two interruptions were not heard) all passed.

## G. Every step from the screen to the act
Asked for on the 25th in the evening: everything around the model in milliseconds, always the same, on a busy laptop too, and from the picture to the act within a second where the model allows it. It goes on until the job is done.
| | Part | Done when |
|---|---|---|
| G1 | **Before the model**: seeing that something changed, the picture, the text, the message | A list of every step with its time, quiet and under load. What is sent is ready beforehand: 10 ms at the median from "the program is over" to "sent", p95 close to it, and nothing sent that is older than the last change. |
| G2 | **The model**: how much it is sent, how long until the first sign, why it asks and looks again, when it gives up | Fewer and shorter steps for the same jobs; it stops only when the job is done or can't be done by anybody. |
| G3 | **After the model**: from the first letter it writes to the act on the screen | Each kind of act with its time; what is ours in single milliseconds; nothing waits that needn't. |

### Result, G1
**Result of G1 and D1 (`bench/before.py`, 1920×1080 at 125 %, load about 10 to 35, two runs a cell, old and new by turns; ms, median/p95 over eleven pages). Not all of the goal is reached.**

| | Old, quiet | New, quiet | Old, busy | New, busy |
|---|--:|--:|--:|--:|
| From the words to "sent" | 153/586 | 14/434 | 243/676 | 25/664 |
| Program ends with a wait and a picture | 297/1657 | 285/678 | 438/1314 | 457/2910 |
| Program ends with a click and a picture | 707/1467 | 750/1240 | 1008/1622 | 883/1617 |
| Program ends with a click, text only | 686/912 | 713/1221 | 775/1077 | 805/1250 |

- **Where it went:** encoding and shrinking 30 to 120 ms, reading the window 10 to 150, `still()` 700 on anything that moves, waiting for rest 200 to 500. JSON, base64 and the pipe: under 2.
- **Done:** picture and text are made as soon as the screen is at rest and are only sent if every square of the screen is still the same and nothing was done since; squares that move by themselves (film, spinner, caret) don't count; what never rests is taken again shortly before a wait ends; the picture asked for by a program that outlived the turn is sent with its result.
- **Right:** looks that told the state on the way. Old 22 of 108, without Firefox and native (`pieces` 11 of 12, `waits` 8 of 12), new 0 of 108. That is what the new one waits longer for: `pieces` 387 -> 657, `waits` 792 -> 1243 after a click. Firefox is marked wrong in both: in the new one for its scroll bar that fades away, not for what is sent; in the old one the cause was not looked into.
- **Native, afterwards:** GTK lights a button up first and acts 250 ms later; the look went out in between (old 5 of 12 wrong, new 2 of 12). Corrected, then 0 of 24. Queued pictures cost up to 3.9 s once; corrected, p95 of a wait with a sign that turns then 253 to 521. Both corrections came after the table and are not in it.
- **Not reached:** 10 ms after a program. Only a screen that had been at rest is there in 0 to 40 ms. The rest is waiting: 150 ms of rest after a change, 450 where nothing changed at all, plus reading the window again (30 to 150, more when busy). A film or a game is taken anew: 200 to 600.
- **Not done:** more processor for the core under load (`system::first` is only used for the voice); reading only what changed of a window; runs with the real model.
- **CPU** (`bench/eyes.py`, core, once): still 1.2 -> 0.8 %, film 5.5 -> 6.4 % while somebody speaks, 0 at rest. Not measured while a job runs.
- **Follow-up looks:** of 637 results with a picture asked for on the 25th, 49 were followed by nothing but another picture, 41 of them after a further wait: the page wasn't ready. 208 of 262 pictures asked for and not given were programs told of while they still ran.
- **Held by:** `bench/before.py` (`ONLY=new … 2 quiet pieces waits fade native` fails on a wrong look), `tests/sight.py`, unit tests in `change.rs` and `place.rs`.

### Result, G2
| What was wrong | Now | Before → after | Held by |
|---|---|---|---|
| No program ever ran while it was being written: the service handed it over whole. In 137 first programs of real use the first act came 1 to 14 ms after the whole program. | The service is asked to hand it over piece by piece. | A program of about 1000 letters, from the start of the tool call to its first line: 2282 → 98 ms (2 runs each) | `tests/streamed.py`: old 3 checks wrong, now none |
| The start of a program waited for a summary of the thinking, which nobody reads. | Asked for only with `DIVE_THOUGHTS`. | From the first sign to the program: 1756 and 1650 → 930 and 936 ms (medians of two rounds, 24 each) | the same |
| Started from a Claude session, a plugin of that session held the program back. | The CLI is started without that session's settings. | | the same |
| What the model was told while its program ran had no picture, so it looked first: 153 of the 303 programs of real use that did nothing but look. | The picture comes along. | | `tests/goes_on.py`: old 5 wrong, now none |
| Advice broke into running programs after 4 s and hardly ever ended one: 2 of 46 within 8 s, 10 of 29 later. | It waits for 8 s. | | `tests/coaching.py`: old 1 wrong, now none |
| When the service failed the job was dropped, also when it was only for a moment (4 of the 12 failures in real use; the other 8 were a used-up limit). | Asked again after 3 and 15 s, unless something was said or stopped, or it is a limit or a wrong key. | | `tests/goes_on.py` |
| "No, only the other one" at the end of a sentence could come too late: what waits for the end of the sentence went off in the same moment as it was cancelled, or while the screen was being looked at. | The cancelling comes first in all three places. | `tests/holding.py` wrong in 5 of 30 busy runs → 0 of 28 | `tests/holding.py` |

**What a look at the logs did not show.** Of 928 turns 614 ended silently, and in none of those was the last act one that had failed; 59 had a failed step before. Whether the goal was really reached the logs don't say, so jobs given up without a word may be among them.

**The floor.** First sign of an almost empty request: 746 ms (696 to 811, 10 runs); with our instructions 1193, with about 3000 new tokens besides 1399, with a long conversation behind it 1444. So under a second from picture to act is out of reach with requests of our size;
about 0.45 s of it is ours. Of all that is sent nearly everything is read from the cache (160.9 million tokens read, 6.1 written, 0.01 neither). From the end of an answer to the next request: 82 ms at the median, 30 to 404, on a busy laptop.

### Result, G3
**`bench/after.py`, 1920×1080 at 125 %, own browser, 20 rounds a cell; "busy" is as many loops as there are processors; ms, median/p95. Both sides ran with the new shell extension, so this is the core alone. "Ours" is the time until the place is known, before the cursor sets off; "app has it" is from the statement to the event in the app.**

| | Ours, quiet | busy | App has it, quiet | busy |
|---|--:|--:|--:|--:|
| Click by name | 9.1/17.0 → 2.8/13.1 | 11.3/32.0 → 5.2/16.6 | 112/120 → 81/92 | 117/133 → 87/96 |
| Click by number | 8.6/46.6 → 2.0/3.4 | 9.2/15.4 → 4.0/9.5 | 112/150 → 80/82 | 113/122 → 84/88 |
| Click by place | 11.6/32.0 → 0.1/0.2 | 20.0/39.5 → 0.1/0.3 | 128/154 → 87/104 | 142/169 → 112/154 |
| Typing into a field | 18.7/39.0 → 5.5/12.0 | 41.8/70.0 → 15.7/32.5 | 121/143 → 85/93 | 145/174 → 99/121 |
| Paste | 24.3/43.1 → 4.8/16.6 | 37.8/56.3 → 8.6/13.6 | 139/165 → 100/116 | 200/213 → 142/182 |
| Drag | 20.7/86.8 → 3.3/68.4 | 15.5/80.6 → 2.8/95.0 | 94/272 → 78/236 | 93/279 → 76/269 |
| Key | | | 12.7/26.4 → 1.1/11.5 | 27.6/39.4 → 2.1/30.1 |
| Scroll | | | 12.4/17.7 → 2.0/18.2 | 20.2/98.2 → 4.6/13.5 |
| Window to the front | | | 12.1/34.7 → 11.0/17.9 | 20.0/29.2 → 24.3/32.3 |
| Tab | | | 14.9/20.2 → 10.5/15.3 | 25.0/53.4 → 23.4/34.0 |
| Words on the screen | | | 17.4/29.5 → 14.8/20.6 | 38.4/53.5 → 27.6/34.2 |
| GTK app, click by name (10 rounds) | | | 375/385 → 90/104 | 383/408 → 106/129 |
| GTK app, click by number (10 rounds) | | | 470/479 → 194/200, then 92/96 | 492/515 → 207/215 |

- **Of a click 75 ms is the cursor's flight**, on purpose; it was 100 before, so about 25 ms of each gain is that. Without the panel there is no flight.
- **10 ms, always the same: reached quiet at the median, not at p95 and not for all when busy** (typing 15.7, drag p95 68 to 95). What stays: reading a GTK window, finding room for words (about 15), opening things, the browser's own answer.
- **GTK by number:** the last figure is one quiet run after the 100 ms of watching fell away; not measured busy.
- **Asking what lies at a place costs a click nothing measurable** (alone, before → after asking while the cursor flies): own browser 103.9/124.8 → 107.1/114.3, GTK 104.5/122.0 → 107.6/115.9; with 12 loops 132.4/187.2 → 135.9/238.9 and 127.9/186.5 → 130.8/175.6. The answer takes 1.7 to 2.7 ms, with load 7.0, p95 33.

**Against v0.1.0 as it was let out** (the same measurement, 12 rounds, quiet, load 6 to 10, each with the extension of the joined state; the old build with only the marks added; at c6a7c0f, what was corrected after it doesn't touch these). ms at the median, "ours" and "app has it"; plain Chrome's scroll and typing measured again after the page of the test was corrected.

| | Own browser: ours | app has it | GTK app: app has it | The user's Chrome: app has it |
|---|--:|--:|--:|--:|
| Click by name | 14.4 → 5.4 | 19.5 → 87.5 | 288 → 136 | 79 → 163 |
| Click by number | 15.8 → 3.7 | 18.5 → 84.0 | 387 → 121 | 174 → 137 |
| Click by place | 41.5 → 0.2 | 62.1 → 98.8 | 81 → 108 | 100 → 113 |
| Typing into a field | 36.4 → 15.8 | 43.4 → 98.3 | 75 → 148 | 42 → 127 |
| Paste | 31.1 → 11.2 | 55.7 → 140 | 96 → 174 | 233 → 253 |
| Key | | 31.0 → 3.1 | 76 → 33 | 55 → 16 |
| Scroll | | 20.5 → 5.1 | 93 → 35 | 37 → 37 |
| Drag | 30.9 → 5.4 | 120 → 99 | 129 → 94 | 129 → 88 |
| Window to the front | | 20.9 → 22.0 | 43 → 22 | 38 → 21 |
| `see()` until the next statement | | 23.7 → 9.9 | 86 → 62 | 54 → 37 |

A single click or word comes about 40 to 85 ms later than in v0.1.0 in many cells: that is A5, it now waits until the cursor is seen there (70 ms of flight); the old one clicked while the cursor was still on its way. In whole jobs this is more than made up for. Words on the screen are left out: there one message came right after another, and v0.1.0 held the next back until the one before had been read.

**Is it the JSON, the script, the screen or the cursor?** Not JSON: 1 to 5 µs; taking a program of 651 letters apart as it comes 14 to 22 µs. Not the script: 100 statements in 2 ms. A program's first piece comes about 52 ms after its block opens and already holds 16 to 33 letters, so another format would not start sooner. What did cost was the end: the closing `"}` comes 86 ms (p95 139) after the last real letters; a call now starts at its bracket. The largest part of a click is the cursor.

| What was wrong | Before → after | Held by |
|---|---|---|
| A click by place gave up on hearing what is there | 125 %, 6 loops: 20 of 112 → 0 of 112, later 1 of 112; runs that failed 6 of 8 → 0 of 8, twice | `tests/places.py` |
| A fade in the browser's own bar ended a guessed wait | 8 of 80 → 0 of 80 | `tests/waits.py`, `tests/theirs.py` |
| A guessed wait ended while the old page was gone and the new one not there | with 6 loops 3 of 14 wrong → 0 of 24 | `tests/front.py`, `tests/chain.py` |
| A window acted on before it was drawn was left for the one before it | about 1 run in 5 when busy → none seen in 24 | `tests/front.py` |
| A tab that closed itself was still taken for the one in use | 34 of 40 failed → 0 of 40 | `tests/live.py` |
| Firefox at 125 %: "2 screens" were 1.7 | failed 6 of 6 → 0 of 4 | `tests/theirs.py firefox`, `tests/desk_control.py` |
| The pointer in a game while the user moves elsewhere | 9 misses in 842 → 0 in 1230 | `tests/pointer.py` |
| GTK buttons pressed in the order 1, 3, 2 when the list moved meanwhile; came with G3 itself, by clicking some at once and others by their own action | 61 of 84 → 0 of 72 (before G3 0 of 36); no neighbour hit in any | `tests/shifts.py` |

**Tried and left out:** following a button that moves with the cursor and clicking it there: kept the order better, but hit the neighbour 3 times in 48.

**Open or unsteady**
- Under X11 clicks were lost when the user, over another window, moved in that very moment (179 of 600, still 170 after G3): such an app looks where the pointer is only when it gets to the click, and the user's motion had taken it away. A left click there now holds the pointer for 16 ms as a drag does. `tests/x11_click.py`: 9 of 160 → 2 of 240; with their clicks as well 23 of 300 → 0 of 300. Price: while they move, their pointer shows another picture in about 23 % of the frames of those clicks instead of 6 % (X11 apps only). Double and right clicks go as before.
- Firefox, numbers from one look clicked while the list shifts: hit the neighbour now and then (old 2 of 11, new alike). Corrected since, see the last part.
- `tests/arrive.py`: on the last version, with the computer busy (load 18 to 23), 94 % seen within two frames and 97 % at 125 %; it wants 90. Busier still it can fall below that (88 % once).
- `tests/pointer.py` can miss its least number of hits when very busy (5 hits, no miss).
- GTK click by place and drag have no figures: the bench pressed beside its pad in half the rounds. Corrected, not run again.

## H. Looking without waiting
Asked for on the 26th: a fixed clock ("150 ms still", "450 ms nothing changed") is too slow for pages that are ready and no use for screens that never rest.
| | Part | Done when |
|---|---|---|
| H1 | When what is needed is there, and when we look | Known for each kind of page, in our own browser, Chrome and Firefox, and on public sites. |
| H2 | Something quicker than the clock | Kept if it is quicker with no more wrong acts; the rest thrown out. |
| H3 | Screens that never rest | A play tells how it went, its program is replaced without a gap, a thing is followed by its looks, a picture says what moves. |

### Result, H1
Fourteen kinds of pages of our own (`bench/kinds.py`; each click tells when what it brings is there), 1920×1080 at 125 %, two runs a cell. "Good": what the model needs was in what was sent. "Late": from its being there to "sent", ms, median of the good ones.

| | Good, old | Good, new | Late, old | Late, new |
|---|--:|--:|--:|--:|
| Own browser, click then text or picture | 32 of 52 | **48 of 52** | 192 | 202 |
| Chrome, the same | 44 of 52 | 44 of 52 | 283 | 258 |
| Firefox, the same | 44 of 52 | 44 of 52 | 401 | 371 |
| Ending with `wait(1500)`, own / Chrome / Firefox | 24 of 26 each | 24 of 26 each | 301 / 286 / 328 | 317 / 313 / 325 |

- **What is still sent too early:** answers that take 2 s (own browser, which now says `[still loading]`), and in Chrome and Firefox those that take 0.8 s or 2 s with nothing on the screen to show for it. Nothing tells those from a click that does nothing, which is told after about 450 ms.
- **Eleven public sites** (two steps each, three loads; read by polling beside it, which slows them): in Chrome 80 % of the new text was there after 1267 ms at the median, the last movement came at 2406, we looked at 2256; Firefox 2426, 4122, 2014. The look had 80 % of the text in 44 of 57 and 30 of 53 steps.

### Result, H2
**Can an early answer be taken back? Yes, but it costs more than it saves.** A message written while a request is out is only sent after that answer. An interrupt is through in 4 to 22 ms (once 142). With the real model (12 rounds) the first sign then came 2976 ms after the corrected message at the median, against 2112 for an ordinary step, with twice the new tokens (about 4500 against 2250). All 12 answers were right.

Each rule was played over the recorded steps on the public sites; a wrong look costs one more step (mean ms from the click to the next right act):

| | Chrome | Firefox | |
|---|--:|--:|---|
| As it was | 4107 | 4637 | |
| Sent at once | 4317 | 4766 | thrown out |
| Sent at once, taken back if more comes | 4505 | 5319 | thrown out |
| As it was, taken back if more comes | 4337 | 5340 | thrown out |
| Waiting for the page's own "busy" | 4107 | 4643 to 4660 | thrown out |
| Small movements waited for as well, up to 0.9 / 2 s | 4123 / 4131 | 4656 / 4684 | thrown out |
| A perfect clock | 3823 | 4484 | can't be had |

So even a perfect clock would save 0.15 to 0.3 s a step there; the rest is the model and the page. What was kept:
- **Own browser: what the page asked for because of the act is waited for,** up to 1.2 s, instead of 45 ms of quiet. What it asks for over and over is not. That is the 32 -> 48 above. Pages that were ready are as quick as before (98 -> 94 ms). A look that was too early before now comes later: that is what the median "sent" of 236 -> 504 ms is.
- **The window's text is read ahead after 100 ms of rest instead of 150.** At once 545 -> 410 ms, in pieces 782 -> 647, slow answer 686 -> 514; 0 wrong in 50. After 60 ms: 2 wrong in 60 against 1, thrown out.
- **What never rests is taken after 200 ms at most.** Film, click and picture 913 -> 374 ms, game 689 -> 452 (busy laptop, 6 runs). Again at the end, against a version that had part of it: film 321 -> 291, game 489 -> 302, turning sign 402 -> 328 (p95 719 -> 1416), after a wait 22 -> 10, 83 -> 21, 33 -> 19; 0 wrong. **Longer:** from the user's words to "sent" on such screens, 72 -> 82, 73 -> 105, 13 -> 20.

### Result, H3
- **How a play went comes with its report:** up to six small pictures of the seconds before the last movement, and what the program did last.
- **The next program takes over between two frames,** with what the first one kept in `mem`: 34 to 123 ms between their frames under load. With `tell: 6` it reports and plays on; a bare `-` leaves the play to it, and the model hears when it ends.
- **A thing is followed by its looks** (`s.cut`), 3 to 4 ms for the whole screen on a quiet laptop: found on its way in every frame, 351 of 351 with every processor busy.
- **A picture of what moves says what, where and how fast,** worked out beside the encoding and waited for 100 ms at most. With 40 ms it was left out of 12 of 112 pictures on a busy laptop, with 150 of none of 103; half came within 25 ms, 95 % within 65.
- **From the frame to the act** (nothing else running, one run of 6 s each, ms, median/p95), old -> new: ball 9.7/13.0 -> 10.4/13.1, running 6.2/8.3 -> 6.0/7.2, maze 4.4/4.7 -> 4.3/6.4, pieces 4.5/5.7 -> 4.3/5.2, wandering figure 8.1/11.0 -> 8.9/12.6. No quicker, as good as no dearer.

**With the real model it is not shown to be better.** Four plays each of at most 100 s, old and new in turn (the new one was still being worked on between them):

| | Old: how far | New: how far | Old: turns | New: turns |
|---|---|---|---|---|
| Running, m | 455, 431, 17, 315 | 200, 151, 24, 127 | 3, 3, 2, 6 | 7, 4, 6, 3 |
| Ball, hits | 19, 39, 48, 37 | 12, 50, 10, 4 | 2, 3, 3, 2 | 9, 3, 4, 4 |
| Maze, dots of 39 | 39, 13, 39, 17 | 3, 39, 39, 39 | 5, 5, 4, 3 | 3, 4, 5, 5 |
| Pieces, rows (3 plays) | 0, 5, 2 | 17, 3, 4 | 3, 2, 2 | 5, 5, 4 |

Better in the maze and with the pieces, worse in the two games that begin by themselves. In the plays read, those were over before the first program came, and it went by whether that program loaded the page anew. They now begin with the first key (`&ready`), but only one old play was made that way (37 hits) before half of the allowance was used. The new one takes more turns and is sent more pictures. Pictures asked for: old 10, new 6.

From reading those plays:
- A program played on for up to 40 s in a game that was over. Now it is told after 5 s when nothing moves any more, or nothing comes of its keys; the latter also ends it if nobody looks.
- `io.log('ball', x, y)` told only "ball". Now all of it.

**Held by:** `tests/plays.py` (old: at least 5 checks wrong), `tests/waits.py` (old: 4 more wrong), `bench/kinds.py`, `bench/games.py`, unit tests in `looks.rs`.
**Unsteady on a busy laptop, in the old build too:** `tests/waits.py` (a wait now and then ends just before what it was for), `tests/reflex.py`, `tests/arrive.py` (72 to 84 % within two frames, wanted 90; old 80), `tests/theirs.py firefox`. One run of `waits.py` in six on the last build saw no movement at all; not found out why.

## I. Fewer rounds
Asked for on the 26th: fewer look → write → look → write rounds and less time until a program starts, over whole jobs, with no more wrong clicks. Measured with the real model on 29 whole jobs that cross several pages (`tests/journeys`: 17 to work on, 12 kept aside and only run at the end), old and new at the same moment on a desktop each (`bench/rounds.py`): heavy web pages in Chrome and Firefox, phone width, a page that is only drawn, GTK, Qt, LibreOffice, VS Code.

### Result, whole jobs
Old is work/after as it was (a5cc1bf), new the same with this section's changes, before the review's corrections. The 13 requests of the jobs kept aside, 3 rounds:

| | Old | New |
|---|---|---|
| Right | 39 of 39 | 39 of 39 |
| Wrong clicks | 6 | 0 |
| Seconds a job: median, p95, mean | 18.9, 37.4, 20.6 | 17.2, 31.1, 18.6 |
| Rounds a job | 7.28 | 6.69 |
| Pictures asked for a job | 3.56 | 1.97 |
| Rounds with a thought, a job; thinking tokens | 3.56; 198 | 3.03; 183 |

Pair by pair the time is 8 % less (95 %: 15 to 0), rounds 10 % (17 to 2). In all 802 → 727 s (−9 %); without the pair that differs most 738 → 692 s (−6 %). Of the 13 medians 8 are lower, 4 higher and 1 about the same (median of the changes −6 %).
Six of the jobs worked on, 3 rounds: 467 → 376 s (−20 %), but without the job with dates in Firefox (median 40 → 12 s) 336 → 335 s; wrong clicks 10 → 0, right 17 → 18 of 18. **So the gain lies where a date, a drop-down or a dialog is in the way; elsewhere a job takes as long as before.**

After the review's corrections, against work/after at 1f7c33a, one round of all 29 jobs (30 requests): 624 → 554 s (−11 %; without the job that differs most 577 → 533 s, −8 %), wrong clicks 16 → 2, right 29 → 30 of 30. Pair by pair −9 %, but with one round that is −20 to +3 %: the gain is of the same size as before, not proved anew by this run alone. The median job changes by 3 %, 15 are quicker and 11 slower.

The wrong clicks of these two were first counted as 13 → 7 and 19 → 5: the phone shop's job took a click on a dish for wrong when its name was told with the price. Counted anew from the same runs; the job is corrected.

### Where a round's time goes
Of 224 rounds (median ms): until the model's first sign 1848, thinking 513, writing 134, running and looking 1021. From "sent" to the first statement 2385 at the median over 557 rounds, 2020 with neither picture nor thought; a picture adds about 300, a thought about 300, the size (from 7 500–19 000 tokens to 47 000–70 000) 480. Nothing we send makes a round much shorter, so **the only big lever is not needing it**. Below is what made the model look, or try again, in the logs.

### What was wrong, what is now
| Cause of the extra round | Now | Test |
|---|---|---|
| A date or a time was told as three to six fields and filled in one by one | One field, `date "Due" (empty, like 2027-01-31)`, filled in one step, also as it is said ("2:15 pm") | `rounds.py` chrome, firefox |
| A drop-down needed opening, looking, choosing | `type('Role', 'Editor')` chooses, in pages, GTK and Qt; what it hasn't got is answered with what it has | all four |
| A click on what a dialog covers went to the dialog, or was told as "not there" | `"Save" is covered by "Rename file" (it has: Cancel \| Apply)`; while the dialog is closing it is waited for | chrome, firefox |
| A name that isn't there cost the full 4 s | Given up once all is loaded and at rest (2.2 s at the soonest), not while there is a sign that says to wait | all four |
| `see()` and `read()` right after a click read the screen from before it | They wait until what the click began is at rest | chrome, firefox |
| `see()` never found a field with a line break in it, so programs that check such a text failed | Found | chrome, firefox |
| The next click came before the last letters were in, which were lost or went elsewhere: a reply was sent half and then a second one | Waited for, 1 s at most | chrome, firefox |
| A link that has gone under a bar at the top was told as there, and the click met the bar | The browser is asked what a click there meets; if it is another part of the page, the page is scrolled first | chrome, firefox |
| `click('Close')` for a dialog on its way closed the browser's window | The window's own Close is never taken for a name | chrome, firefox |
| The heading of a dialog that is just closing was taken for the button of the same name behind it, and the next entry written over the last | Headings and sentences only once all is at rest | chrome, firefox |
| A browser tab with the word in its title was taken before the word on the page | The page comes first | chrome, firefox |
| What a page only fetches as it is scrolled was "not there" | It is gone down to its end, and back if it isn't there (that costs up to 4 s more where the name was wrong) | chrome, firefox |
| `open('…#other')` left the tab as it was, though that is another page in many web apps | Gone to | unit test |
| What a program answered with `done(…)` was missing from what the next conversation is told: every job before looked unanswered, and the model answered 3 of 17 new requests with a report ("not yet done") and no program | It is there | `fresh.py` |

### Tried and thrown out
| Idea | Whole jobs | |
|---|---|---|
| Told in the instructions to go on over pages seen before, by name or place | 34 pairs: time +9 % (−6 to +32), rounds +7 % (−7 to +27), wrong clicks 1.00 both | no gain |
| Told so only at the moment it applies | 16 pairs: time +12 % (−9 to +55), in all 0 %; rounds +8 % (−15 to +49) | no gain |
| Text only, a picture when asked for | 15 pairs: time +26 % (−9 to +94), rounds +28 % (+1 to +77); pictures asked for 1.9 → 5.6 | worse |
| Both text and picture always, the picture alone, or other last words in the instructions | Not run with the real model | open |
| Checking a remembered place before the click | Not built: of 1230 clicks in 85 jobs 272 were by place, and the 88 wrong ones were mostly by name or under a dialog | little to win |

### After a review
| What could go wrong | Now | Test |
|---|---|---|
| In a list that looks for what is typed, its offer `Create "…"` was pressed as if it were an entry | Only what was listed before, or begins with the text | `rounds.py`, second page |
| Of two names that differ only in brackets the first was taken | Asked which, as for all that fit alike, in our own browser too | `matching.json`, chrome, firefox |
| `14:30:45` lost its seconds, `14:30:99` and `2027-02-31` were taken | Seconds are written and told, the others refused | unit test, chrome, firefox |
| What stays covered was clicked all the same with the right button, or where it couldn't be scrolled free | "is covered by …" | chrome, firefox |
| After a wait it was pressed in a window that the user had gone to meanwhile | Asked right before the press | chrome, firefox |
| "Österreich" was pasted into a shut drop-down | The list is opened and stepped through | all but GTK |
| Enter in an open Qt list without seeing where it stood: "Large" took "Large (old)" | Only once the list says it is at that entry | qt |
| Two number fields for hours and minutes were taken for a time | What can be written in is a field by itself: browsers' own parts can't | chrome, firefox |
| An hour from 1 to 12 was known by its English name only | By what stands beside it; morning and afternoon by their number | unit test |
| A choice in a list that takes several was made twice, and so taken back | Not where the entry says that it is chosen | chrome, firefox |
| A control that is gone cost 2.2 to 4 s; Firefox goes on answering for it | Told within 300 ms, by its state "defunct" | chrome, firefox |

Two more were found on the way. Firefox takes a number set from outside without telling the page: it is typed now. **GTK's lists lost 14 of 34 first clicks, because our hand presses and is gone within a frame:** the pointer now stands on the entry for 60 ms first. Even with a second try 16 of 84 choices failed before, none of 42 after.

### Left
- Twice in all the runs (once old, once new) the model answered a whole request with a lone `-`, shortly after a fresh conversation. That is also the right answer to what isn't meant for it, so it isn't asked again.
- A GTK row with a number to turn up and down (`AdwSpinRow`) isn't told of by the toolkit; only the picture shows it.
- At a load above 30 a menu can come after `see()` has given up on it (1 of 8 runs of `rounds.py` at the large size).
- `scene.py` at the small size fails in 3 to 4 places (what is told of "Pin", a picture's words, a tab), with these changes and without them.
- Hours in another language, and lists of an app that take several, are only checked by unit tests or in pages.
- Not checked: Android (no emulator here), Safari, public web sites, more than one screen.

## Not changed, on purpose
- The listener keeps judging every half-heard phrase with the present model: a smaller one could miss what the user says.
- The language of the programs: 100 lines run in 2 ms.

## Where the work runs
- **On the laptop:** everything with a desktop, and the Rust builds. `scripts/turn.sh desk|build|alone CMD` takes turns, so that tests run side by side without upsetting each other's times. Each piece of work has its own worktree and its own `core/target`.
- **On Google Colab (2 cores, no GPU):** long work on numbers and sound. A copy of Fedora 45 stands there with the same tools as the laptop. Its two cores are slow for builds (the first took 42 minutes beside the voice work; all 83 of the core's own tests passed there), and it refuses what GNOME needs to run at a usable speed (over 90 seconds just to start), so desktop tests stay here.
- **Never on Colab:** session logs, the user's voice, sign-ins.

## Found on the way
- **Text pasted over a selection stood beside it.** Long text goes in through the accessibility interface, which puts it at the caret and leaves what is selected: "select all, paste" left the old text behind the new one, and saved both. Now such text is pasted when something is selected. `tests/over_selection.py`: old 3 of 3 wrong, now none.
- `tests/goes_on.py` failed in 5 of 6 runs on the joined state without a fault in the core: it counted the listener's requests as the model's. Now it counts only the model's.
- **The user's pointer showed another picture for some frames while they moved it and Dive clicked** (up to about 0.2 s, a text cursor). In the old build too
  (4 of 48 trials, new 9 of 46, at a load of 14 to 18). The picture that stands in for the pointer was taken away 60 ms after the last change, though a busy app had
  not yet given the real one its own back. It now waits up to 300 ms while the two differ: 15 of 50 without, 1 of 50 with it side by side, then 1 of 100 (one frame).
  Price: a pointer that the user takes onto something with another picture during a click changes up to 0.3 s late.
- `tests/goes_on.py` still passed for the wrong reason: the stand-in never answered the listener, so nothing said during a program reached it, and the first request was counted instead. The stand-in answers now; old and new pass.
- **A date could not be filled in by its field's name** in a browser that splits it into day, month and year (Chrome): all three fitted and none was taken. Broken by the stricter rule for names; the parts of one date now count as one field. `tests/unasked.py`, at both sizes.
- **Every step took 24 s when the screen could not be captured** (3 tries of 8 s; the desktop's video service stood still or was started anew). In the old code too. It is waited for once, for 3 s, then tried again at the side while the work goes on without pictures. `tests/unseeing.py`: a step 24.2 to 28.0 s before, 0.14 to 0.19 s now.
- **Tests that were wrong themselves:** `speech.py` played a tone as the reading, which the cleaner rightly takes for noise; `talk_to_me.py` played the user as a sound of the computer, so the listener was told not to trust the words (2 of 3 runs were ignored for it, now 0 of 3); `pointer.py` asked for a number of clicks that a very busy computer has no frames for.
- **Known and left:** at a load near 27, a drag that the user begins at the moment Dive holds the pointer elsewhere can begin 10 pixels late (1 of 8 runs): GNOME makes one of the way back and the first step. When the listening service fails for a moment, "Saying stop doesn't work right now" is shown, also if it is back at once.
- **An address could land beside the old one in the browser's field, or the old page be taken for the new one,** when a page changes its own address just as another is opened. In the old build too (Firefox, 125 %, two loops: 9 of 48 at least). The field is read before Enter, and once more filled if it holds something else; the same page under another address isn't the new one. 0 of 48; opening takes as long as before (Firefox 473 → 469 ms, Chrome 413 → 446, medians of 20, quiet). A page that fails to load is waited for until its tab has a name. `tests/theirs.py`, 8 of 8 runs at both sizes.

## What the last reviews found
Four readings of the whole change, each of one part, before it is let out. Every one of these is corrected. `tests/mistaken.py` holds those that made something happen that nobody asked for: 9 of its 11 checks fail on the version before.
| What was wrong | Since |
|---|---|
| The number of a button that went with its row pressed the next row's button of the same name. | this work |
| A line below `if (…)` ran whatever the condition said, when it was the last of a program. An `if` and `else` on lines of their own ended a program. | this work |
| Text for a name that fits two things went into the only field there is. "Add button" took "Add to cart" for sure. | this work |
| Closing a tab by a number that isn't there closed every tab with that number in its name or address. | this work |
| "In 20 min, every day" was done over and over; "at 18:00, every 30 min" began at once; a job was struck off when the AI had failed over it. "tomorrow 18:00" was refused and "5:00pm" taken for five in the morning. | this work |
| Installed copies could not speak: a file was missing in the package. It now takes all of them. | this work |
| A stop in the middle of a paste lost what the user had copied. | this work |
| With our own windows open every click was made the long way that only X11 apps need. | this work |
| After a failure of the service the request before was repeated, and what a cut-off program had done already wasn't told. | this work |
| A long answer that was given another colour could be cut off. A `reflex` of a function called `play` failed. Two dates side by side could be mixed. | this work |
| The page closing while many are clicked or something is pasted: the same was done in the next tab. | before |
| `click` of all things of one name could go on for ever where each press makes another. | before |
| `open('booking.com')` was content with a page of that name in the browser. | before |
| Two buttons of a list pressed one after the other while it moves up: the second press hit the neighbour, in Firefox and, on a very busy computer, in GTK. The next one of a list is now pressed by its own action, which can't miss (`follows` in `app.rs`): 28 of 28 lists right in Firefox and Chrome. In GTK that comes 250 ms later, so any other button still gets the mouse. | before, and this work |
| Dragging a thing by its name to a place wasn't possible: "not found", and the AI needed two or three more programs. | before |
| A drag to a place that is no number ("NaN,NaN") left the pointer such that no later click arrived. Refused now, in all four places it could come from. | before |
| A click by place followed by typing failed where the click had brought up another window. | this work |
| A window told to go to a side in the moment it was being made stayed where it opened, and was said to have gone. It is placed once it is drawn. `tests/arrange.py`: wrong 7 of 10 → 0 of 10. | before |
| Ctrl+A and Backspace right after a press that hands over to another program's window could reach that window and take the user's text: the input method gives a key to whatever has the keyboard once it is done with it. Such a key of ours is dropped now (`shell-extension/keys.js`); the user's own never are, nor those for a new window. `tests/unmeant.py`. | before |

Then two more readings, of these corrections and of the joined whole:

| What was wrong | Since |
|---|---|
| "Remove 1, Remove 2, Save": Save came before the second Remove, which was pressed by its own action and that comes 250 ms later. What follows such a press now comes after it. `tests/after_own.py`. | this work |
| A click by place whose window didn't come up at once: if the user went to a window of theirs that covers that place, the text went into it. | this work |
| A button that had moved out of sight was clicked where it had been. | before |
| Dragging between a name and a place: bringing the named end into view moves the page, and the place is another one then. It is refused and said. | this work |

And from reading every run of the last comparison that was slower, and every act that failed in the last timings:

| What was wrong | Since |
|---|---|
| A page that makes its whole list anew after each click ended the program at the second button told of before ("has moved out of sight"), which cost the AI another two rounds: 2 of 3 runs with buttons that have only a picture. If the page says the very same in the same places, the numbers stay as they were; where a row went, nothing is pressed. `tests/redrawn.py`: before, 8 of 12 wrong. | before, for numbers |
| In such a page the next button of a list could be pressed in the moment it was replaced: the press was lost and said to be done. What follows in a list of a page now comes 280 ms after the press before. | this work |
| A key made just after the user's window had come up, and before that was known to us, went into it: one Backspace took a letter of theirs, seen once in the full check (`tests/unmeant.py`), not in 4 repeats. The desktop is now told which window our keys are for and drops them where another program's is in front (`KeysFor` in `shell-extension/extension.js`): not seen again in 8 runs. | before |
| **In Firefox a click or a word typed on a page that had only just come was lost:** it drops all input for the first 100 ms and three frames of a page (`dom.input_events.security`). What is for such a page now waits until it is 200 ms old, while the cursor flies. `tests/fresh_page.py`: 14 of 24 lost before, 0 of 72 now; Chrome does no such thing. | before |
| Words and buttons were given up after 4 s though the page was still loading. As long as the browser says it is loading they are waited for up to 6 s more, unless the program said how long. `tests/slow_page.py`: 3 of 4 wrong before in both browsers. Chrome doesn't say so while a server hasn't answered at all; there it stays 4 s. | before; it showed more since Enter comes sooner |
| When the user went to a window of their own while words were waited for, they were looked for in that one: never found, or taken for there if the user's window said them. They are now looked for in the window the work is in (`desk_has`). `tests/wait_away.py`: 3 of 3 wrong before, none now. | before |
| The user left for a window of their own just as a cell in LibreOffice was clicked: the paste after it was refused with "nothing has the keyboard and there are 4 fields; say which", and the AI needed another round. LibreOffice says late who has the keyboard. After our own click into a field, with no key since, it goes on now; if the user is in their window, that is what is said. `tests/cell_away.py`: 5 and 6 of 24 refused before, 0 of 48 now, nothing in the user's window in any. | before |
| **The user went to their own window in the very moment something was typed in another, and letters or the whole word landed in theirs, said to be done.** Four causes: only the first key of a word or chord was protected, as each key counts as an act of ours; the click by place didn't look again who is in front once the cursor had arrived; back at the work's window, the list was read a second time and could be the user's by then; and keys the input method had given back wait a few ms in GNOME's queue. For 50 ms after such a switch nothing gets any keys now, and the AI is told that the last ones may not all have arrived (`_catch` in `shell-extension/keys.js`). `tests/cell_away.py`, which switches at 16 moments from 0.1 to 0.5 s around the paste: before, text in the user's window in about 4 of 12 runs, now in none of 12. The program goes on in its own window, only an Enter isn't pressed any more, as it could send off half a text. Such a switch costs the AI another look. | before |
| A page with a bar that stays at the top was always "screen 1.0", and where only that bar could be read it didn't scroll: "already at the end, nothing moved". `tests/scrolled.py`: before, 5 of 7 wrong, now none in Chrome and Firefox. | before |

**Left as it is:** on a computer with three times the work it can do, an address typed into a tab that Firefox was still opening arrived cut short once in 24 times. `open(…)`, which is what the AI is told to use, doesn't type.

**Left as it is:** double, right and middle clicks into X11 apps can still be lost while the user moves the mouse in that very moment; a single left click no longer is.

## Reported on 2026-12-29
| What was wrong | Cause, and what was done |
|---|---|
| The glass box came before its words, and the last word came late. | The compositor draws the glass and the page the words, never in one picture, and the glass was laid 48 px at a time. The page now draws the box itself until all is written; the glass comes under it then. An answer the work went on after never got its end. `ui/tests/together.py`, `tests/silent.py`. |
| It wrote something between two steps and wiped it. | Nobody knows whether more work follows until it does. In the middle of a job words wait for that. `tests/silent.py`. |
| Windows were placed by hand (one example of many). | It was never told which desktop this is, and pressed the shortcuts of others: a key that did nothing passed for done. It now knows the desktop and its extras, `desktop()` lists what it can do, and a key of the desktop says what it does here or fails with those there are. What else is open is told with everything said during work. `tests/shortcuts.py`, `tests/own_ways.py`. |
| With the overview, a menu or a dialog of the desktop open, keys went on to the page under it. | Keys went by where the work was, not by who had the keyboard. The extension tells that now for every view of the desktop's own, keys go there, and the AI is told that one is open. `tests/shortcuts.py`. |
| "Ctrl+C" did what Ctrl+Shift+C does. | The capital was sent as such. In a shortcut a letter is its key now; shift counts where it is written. |
| Text could land in the user's window when they changed windows at that very moment. | The window in front was checked and then asked for again for the keys, by which time it could be theirs. The one that was checked is the one the keys are for. `tests/cell_away.py`. |
| Waiting for a control by the name it was told with could fail. | Only what is written on the page was looked for; the names of controls count now too. `tests/live.py`. |
| Open: after a row of clicks in Firefox at 125 % it was said that nothing changed at 4 of 8 places, though all 8 had been hit. | Seen once in 4 runs of `tests/chain.py firefox`, on the busy computer; the cause isn't known. |
| A screenshot taken in a test landed in the real home. | `scripts/headless.sh` now has folders of its own for the desktop, too. |

## The whole of it against v0.1.0
Twenty kinds of jobs with the real AI, both versions side by side under the same load, the user going to another window in the middle; three comparisons of three rounds, each with the version of that hour.

| Version | Pairs | Before, all together | Now | Saved (95 %) | Right before | Right now |
|---|--:|--:|--:|--:|--:|--:|
| c6a7c0f | 60 | 690 s | 537 s | 22 % (11 to 31) | 60 | 60 |
| 09487cd | 59 | 835 s | 611 s | 27 % (15 to 37) | 59 | 59 |
| 7a3ae78 | 59 | 611 s | 596 s | 3 % (−10 to 14) | 58 | 59 |
| **All three** | **178** | **2137 s** | **1744 s** | **18 % (11 to 25)** | **177** | **178** |

Without the flag, which gained most: 15 % (9 to 22). Half of the jobs were done within 8.4 s before and 7.1 s now. The AI was asked 527 times before and 493 now. The three differ mostly by how the AI went about it that time; one of them alone says little. Middle one of nine, in s: files 14.4 → 5.6, flag 44.6 → 26.0, slides 25.5 → 18.0, sheet 29.4 → 26.0, Firefox 13.2 → 11.1, typing errors 6.4 → 4.8, document 12.8 → 11.4; the same or a little slower: small buttons 5.3 → 5.3, week 4.9 → 5.0, mail 5.7 → 5.9, icons 6.8 → 7.4.

Ball game, two goes each: 29 and 5 hits before, 79 and 53 now.
