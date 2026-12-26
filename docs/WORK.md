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

## D. Time
| | What is wrong | Done when |
|---|---|---|
| D1 | A look with a picture takes 0.36 s, one without 0.02 s. | Known where it goes, and only as much waiting as the screen needs. |
| D2 | Fixed waits: those after `say`, `see` and `read`, first in a program or in a block never end early (up to 11 minutes lost). | They end as the others do. Waiting on purpose (a loop, a time asked for) stays whole. |
| D3 | An app that is open already takes 0.5 s to come up, 0.4 s of it waiting for text that never comes. | It is in front and usable within 0.15 s. |
| D4 | Steps that end in nothing to do (483), half of the sentences only broken off. | Half sentences wait for their end without waking the model, while a stop and a correction are as quick as before. |

## E. Thinking
Sonnet 5.6 can't be told not to think, and has no fast mode (asked for, it ran as `standard`; the documentation names other models, billed as extra credits).
To compare on real jobs, short ones and ones that need thought: low as now, low with the shortest thinking, medium, high.
**The rule:** the short one is kept if it is quicker and at most 4 to 5 points less often right.

## F. Voice
| | What is wrong | Done when |
|---|---|---|
| F1 | Noise behind the speaker ends up in a cloned voice. | The recording is cleaned before it is learnt; measured on speech with fan, street and room noise mixed in: less noise in the copy, the voice as like as before. |

## Not changed, on purpose
- The listener keeps judging every half-heard phrase with the present model: a smaller one could miss what the user says.
- The language of the programs: 100 lines run in 2 ms.

## Where the work runs
To be filled in once it stands.

## Found on the way
