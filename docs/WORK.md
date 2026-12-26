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
- **A4.** Families kept in two kinds of file got the one that can't be drawn when a weight between or a narrow one was asked for; a look that came after the words left large letters in a narrow column; `fill: 'none'` filled; names beginning with "hand" were handwritten; drawn text near the right edge was squeezed. `draw` text also takes `at`. All 41 listed fonts differ on pixels from our own, by `draw()` and `say()`: `ui/tests/fonts.py`.
- **A5.** The cursor flies 70 ms to where it acts, starting when the place is known, and the input waits until 100 ms after it left. No wait for the same place again, after the third act of a run, or without windows (`--no-ui`). `tests/arrive.py`, a Rust unit test. On pixels at 125 % while the machine's load was 25-35 (no quiet time to be had): the cursor was seen there 146 ms after the click's own effect at the median with the old build (30 clicks, 20 % within two frames); the new build at that load: 81 ms at the median against the click's time (110 clicks; the old 110 ms). **The "9 of 10 within two frames" is not shown met**: at a light load 6 of 8 were (median 7 ms); `tests/arrive.py 110` on a quiet machine settles it.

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
