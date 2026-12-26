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

## C. Programs that fail
119 of 2,420 failed; 71 of them through our code (4 corrected before). The table of causes is in the section "Causes" below.
| | What is wrong | Done when |
|---|---|---|
| C1 | `open`, `tab` and `window` refuse names that Dive itself has shown. | A name it has shown is always taken, by one common way of comparing names. |
| C2 | "has not come up" though the page is in front (5 times, 10 s each). | Reproduced, the cause known, corrected. |
| C3 | Numbers, bare names and old ids are refused; `read` fails when it finds nothing; programs for games lose what is around them; things missing from the language. | Each has a check that failed before. |
| C4 | Controls that are there but can't be reached, off for a moment, or listed twice. | Each has a check that failed before. |
| C5 | By name or by place? Names say when they miss, places don't. | One way through: a name where there is one, and a place is turned into the control under it at no cost that can be measured; a place that hit nothing is said so. |

## D. Time
| | What is wrong | Done when |
|---|---|---|
| D1 | A look with a picture takes 0.36 s, one without 0.02 s. | Known where it goes, and only as much waiting as the screen needs. |
| D2 | Fixed waits: those after `say`, `see` and `read`, first in a program or in a block never end early (up to 11 minutes lost). | They end as the others do. Waiting on purpose (a loop, a time asked for) stays whole. |
| D3 | An app that is open already takes 0.5 s to come up, 0.4 s of it waiting for text that never comes. | It is in front and usable within 0.15 s. |
| D4 | Steps that end in nothing to do (483), half of the sentences only broken off. | Half sentences wait for their end without waking the model, while a stop and a correction are as quick as before. |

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

## F. Voice
| | What is wrong | Done when |
|---|---|---|
| F1 | Noise behind the speaker ends up in a cloned voice. | The recording is cleaned before it is learnt; measured on speech with fan, street and room noise mixed in: less noise in the copy, the voice as like as before. |

## G. Every step from the screen to the act
Asked for on the 25th in the evening: everything around the model in milliseconds, always the same, on a busy laptop too, and from the picture to the act within a second where the model allows it. It goes on until the job is done.
| | Part | Done when |
|---|---|---|
| G1 | **Before the model**: seeing that something changed, the picture, the text, the message | A list of every step with its time, quiet and under load. What is sent is ready beforehand: 10 ms at the median from "the program is over" to "sent", p95 close to it, and nothing sent that is older than the last change. |
| G2 | **The model**: how much it is sent, how long until the first sign, why it asks and looks again, when it gives up | Fewer and shorter steps for the same jobs; it stops only when the job is done or can't be done by anybody. |
| G3 | **After the model**: from the first letter it writes to the act on the screen | Each kind of act with its time; what is ours in single milliseconds; nothing waits that needn't. |

**Result of G1 and D1 (`bench/before.py`, 1920×1080 at 125 %, load about 10 to 35, two runs a cell, old and new by turns; ms, median/p95 over eleven pages). Not all of the goal is reached.**

| | Old, quiet | New, quiet | Old, busy | New, busy |
|---|--:|--:|--:|--:|
| From the words to "sent" | 153/586 | 14/434 | 243/676 | 25/664 |
| Program ends with a wait and a picture | 297/1657 | 285/678 | 438/1314 | 457/2910 |
| Program ends with a click and a picture | 707/1467 | 750/1240 | 1008/1622 | 883/1617 |
| Program ends with a click, text only | 686/912 | 713/1221 | 775/1077 | 805/1250 |

- **Where it went:** encoding and shrinking 30 to 120 ms, reading the window 10 to 150, `still()` 700 on anything that moves, waiting for rest 200 to 500. JSON, base64 and the pipe: under 2.
- **Done:** picture and text are made as soon as the screen is at rest and are only sent if every square of the screen is still the same and nothing was done since; squares that move by themselves (film, spinner, caret) don't count; what never rests is taken again shortly before a wait ends; the picture asked for by a program that outlived the turn is sent with its result.
- **Right:** looks that told the state on the way. Old 22 of 108, without Firefox and native (`pieces` 11 of 12, `waits` 8 of 12), new 0 of 108. That is what the new one waits longer for: `pieces` 387 -> 657, `waits` 792 -> 1243 after a click. Firefox is marked wrong in both for its scroll bar that fades away, not for what is sent.
- **Native, afterwards:** GTK lights a button up first and acts 250 ms later; the look went out in between (old 5 of 12 wrong, new 2 of 12). Corrected, then 0 of 24. Queued pictures cost up to 3.9 s once; corrected, p95 of a wait with a sign that turns then 253 to 521. Both corrections came after the table and are not in it.
- **Not reached:** 10 ms after a program. Only a screen that had been at rest is there in 0 to 40 ms. The rest is waiting: 150 ms of rest after a change, 450 where nothing changed at all, plus reading the window again (30 to 150, more when busy). A film or a game is taken anew: 200 to 600.
- **Not done:** more processor for the core under load (`system::first` is only used for the voice); reading only what changed of a window; runs with the real model.
- **CPU** (`bench/eyes.py`, core, once): still 1.2 -> 0.8 %, film 5.5 -> 6.4 % while somebody speaks, 0 at rest. Not measured while a job runs.
- **Follow-up looks:** of 637 results with a picture asked for on the 25th, 50 were followed by nothing but another picture, 41 of them after a further wait: the page wasn't ready. 208 of 262 pictures asked for and not given were programs told of while they still ran.
- **Held by:** `bench/before.py` (`ONLY=new … 2 quiet pieces waits fade native` fails on a wrong look), `tests/sight.py`, unit tests in `change.rs` and `place.rs`.

## Not changed, on purpose
- The listener keeps judging every half-heard phrase with the present model: a smaller one could miss what the user says.
- The language of the programs: 100 lines run in 2 ms.

## Where the work runs
To be filled in once it stands.

## Found on the way
