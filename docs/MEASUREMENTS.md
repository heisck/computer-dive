# Measurements (phase 0)

Measured 2026-12-19 on the dev machine: Fedora 45, GNOME Shell 51.2 on Wayland, Intel i5 Raptor Lake (12 threads, Iris Xe),
15 GB RAM, network from Ghana (Cloudflare edge: Lagos, `colo=LOS`). Every number below came from a script in `bench/`; rerun
it to check. Single runs unless stated, so treat ±20% as noise.
The JavaScript benches were measured under Node; the commands shown now use Bun, and the numbers were not re-measured.

## 1. The model (Claude Code CLI 2.1.353, warm stream-json worker, `--effort low`, fake MCP tools)

`bun bench/cli-latency.mjs <haiku|sonnet|opus> 4`. Times are from writing the user message to stdin.

| Model | Process to `init` | 1st turn: first tool call | Warm turns: first tool call | Warm: tool call fully streamed | Warm: turn done (after its closing text) |
|---|--:|--:|--:|--:|--:|
| Haiku | 1,769 ms | 4,883 ms | 804–1,000 ms | 940–1,200 ms | 1,761–2,034 ms |
| Sonnet | 816 ms | 1,849 ms | 708–777 ms | 933–1,111 ms | 1,674–2,060 ms |
| Opus | 262 ms | 1,858 ms | 799–1,028 ms | 1,134–1,376 ms | 1,931–2,268 ms |

Caveats: 3 warm samples per model, models run one after another (not interleaved), a ~40-token system prompt and 3
one-argument fake tools that return instantly. So these are **floors**, not the cost of a real step (E0 redoes them).

What this says:
- **Every model step costs ~0.7–1.0 s, whatever the model.** Size is not the bottleneck at low effort; the number of model
  steps is. A screenshot → think → click loop of 6 steps costs ≥ 5 s of model time alone.
- **The first turn of a new process is 1.8–4.9 s.** Keep workers warm and send them a throwaway turn at start.
- **After the last tool call the model spends another ~0.8 s writing a closing sentence.** The executor must not wait for it.
- **The tool call streams in over 100–450 ms** (first tool event → full input). Acting on partial tool JSON (e.g. start the
  navigation as soon as the `url` string closes) wins that back.

## 2. Talking while it works (`bun bench/midturn.mjs haiku`)

A second user message written to stdin 0.9 s into a running turn was **picked up inside the same turn**, at the next model
step (one `result` for both). So the stock CLI already "listens while acting"; the delay is up to one model step (~1 s).
The model also put 6 `open_url` calls in one message (parallel tool calls), streamed over ~650 ms.

## 3. Network to the model API

`curl -w` to `api.anthropic.com` (3 runs) and `ping`:

| DNS (cached) | TCP connect | TLS done | Ping RTT |
|--:|--:|--:|--:|
| 2–21 ms | 80–112 ms | 168–241 ms | 77–124 ms (avg 91) |

A warm CLI keeps its connection open, so DNS/TLS are paid once. The ~0.7 s per step is the model's own time to first token
plus ~90 ms RTT. A VPN or re-route can at most trim part of the 90 ms; it stays an experiment (E9), not a build item, until
it shows a measured gain.

## 4. Reading the screen

### Browser (Chromium via CDP, 1280×800, `bun bench/browser-bench.mjs`, YouTube channel page)

| Method | Time | Size |
|---|--:|--:|
| Compact text description (role, name, box of visible controls) | 33–46 ms | 1,364 chars ≈ **341 tokens** |
| Raw `Accessibility.getFullAXTree` | 128 ms | 1,368 nodes, 498,820 chars (unusable raw) |
| Screenshot JPEG q60 | 92 ms | 72 KB ≈ **1,365 image tokens** (Claude: w×h/750) |
| Screenshot PNG | 533 ms | 523 KB |

Text is ~4× fewer tokens than one screenshot and has exact boxes. Caveat: this describer is a quick hand-picked selector
list (viewport only, no iframes/shadow DOM, no plain text such as upload dates); the general one is E20. JPEG quality
doesn't change Claude's image token count, only the upload size. Sample line: `combobox "Search" 331,16,515x24`.

### Desktop apps (AT-SPI2 on GNOME Wayland, `python3 bench/atspi-dump.py`)

- Full walk of 6 apps / 881 nodes: **551–785 ms**. Too slow to repeat per step: needs an event-driven cache.
- **GTK apps report boxes relative to their own window, not the screen** (most frames read `@0,0`), because Wayland hides window
  positions from apps. Only GNOME Shell's own nodes have screen coordinates. Fix: a small GNOME Shell extension that reports
  window geometry (and stacking order) so window-relative boxes become screen boxes.
- Chrome did not appear in the tree (its accessibility is off unless forced), so browsers go through CDP.

## 5. Acting

- **GNOME Wayland input through Mutter's `org.gnome.Mutter.RemoteDesktop` D-Bus API: works with no permission dialog.**
  Session create + start 33 ms; pointer event D-Bus call returns in median **0.98 ms**, p95 6.2 ms (time to reach the app
  not measured; keyboard not tested yet) (`python3 bench/mutter-input.py`, moves 1 px
  and back). Absolute pointer moves need a linked Mutter ScreenCast stream (to build in phase 1).
- `org.gnome.Shell.Screenshot` is refused (`AccessDenied`) for outside programs; screen capture must use Mutter ScreenCast or
  the portal + PipeWire.

## 6. The YouTube task without any model (execution floor)

Single runs on a logged-out fresh Playwright profile: no ads, consent pages or bot checks hit, which real use will.

"Open YouTube → MKBHD's channel → latest video → jump to the most replayed part", scripted, same machine:

| Step | Cold profile | Warm profile |
|---|--:|--:|
| Browser launch | 534–584 ms | 479 ms |
| Channel page DOMContentLoaded | 2,610–5,948 ms | 837–1,236 ms |
| First video tile visible | 699–813 ms | 726–1,682 ms |
| Open video, player ready | 1,224–3,842 ms | 625–771 ms |
| Find heat map peak + seek | — | 1,376–2,057 ms |

- Warm total ≈ **4.0 s best case, ~6.2 s worst case** (sums of the column's ends; single runs), nearly all page loading. Running steps clause-by-clause while the user is still talking hides most
  of it; the last step (heat map) is what the user waits for after they stop.
- The newest video had an empty heat map (too new to have one); a 33-minute older video's peak was found at 26:21
  (skipping the first 3%, which is always replayed). The agent must say "no replay data yet" rather than guess.
- YouTube's markup had changed from what I expected (`ytLockupViewModel…` classes): hard-coded selectors break, which is why
  the model reads a description and the cache stores names + roles, not CSS paths.

## 7. Speech to text (Phonon-2.5 English, `fermion-research` 0.2.22, CPU, 4 threads, `bench/stt-bench.py`)

157.6 MB download, CC-BY-4.0 weights (quantised NVIDIA Parakeet-TDT-0.6B-v3), 4.82% average WER on the Open ASR sets (model card).

| Audio | Decode time |
|--:|--:|
| 1.2 s | 148 ms (after warm-up) |
| 7.6 s | 824 ms |
| Growing prefixes 1→5 s | 194, 256, 338, 389, 482 ms |

- Only prefixes from the start were timed; a tail-window or streaming decode was not (E13).
- ≈ 110 ms per second of audio, so re-decoding the whole utterance on every update grows too slow; use Phonon's streaming
  endpoint or re-decode only the uncommitted tail with some left context.
- First load in a new environment compiles the runtime: 60 s once, then cached.
- A synthetic espeak clip "Open YouTube." came out as "open you to you." — robot speech; to recheck with real recorded voice (T-STT-1).
- `fermion listen` (live mic) is Apple-silicon only, so Linux/Windows need our own mic → VAD → decode loop.

## 8. The built system (2026-12-22, optimised dev build, private headless GNOME, machine shared with other work)

Every row is printed by the named test. Model rows are single runs unless a percentile is given.

| What | Result | Test |
|---|--:|---|
| Click by name, in a page | p50 16–23 ms, p95 18–34 ms | `tests/acts.py` |
| Type into a field | p50 3.3–11 ms | `tests/acts.py` |
| Read the page as text | p50 2.2–6 ms | `tests/acts.py` |
| Plain request → first action, no model | p50 12–32 ms | `tests/instant.py` |
| Window moves (centre, halves, corners, maximise) | 2–64 ms | `tests/desk_control.py` |
| Learned routine, second time | 8–35 ms, no model | `tests/learn.py` |
| Judging live speech (Sonnet) | p50 0.9–1.1 s, p95 1.3–2.4 s, slowest with several test desktops running at once | `tests/listen.py`, `tests/ear.py` |
| Judged wrongly | Sonnet 0 of 47 and 1 of 94; Haiku 23–38 of 94 | `tests/ear.py` |
| First word of an objection → work halted | 1.1–2.1 s, often before the sentence ends | `tests/listen.py` |
| Request → first action, Sonnet | 1.1–2.0 s | `tests/brain.py`, `tests/play.py` |
| Recorded speech "open YouTube, go to MKBHD's channel, play the latest video" → last part done | 4.7–5.7 s after it was asked in three of five runs; 11.4 s and 15.9 s in the other two, whose causes (an address in the wrong field, waiting on a video being replaced) are fixed (8.4–14.6 s before pieces of a sentence were joined and the model stopped waiting for pages to rest) | `tests/voice.py` |
| Tic-tac-toe: board / the user's mark | 1.2–1.3 s / 1.7 s, up to 3.4 s | `tests/play.py` |
| Real-time game from screen pixels | frame → input p50 5–11 ms; falling discs 16 caught, 0 lost (mouse); 32 targets hit, 0 missed, on a quiet machine | `tests/reflex.py` |
| Cursor message → on screen | median 21 ms with the shell extension, 43 ms without | `ui/tests/measure.py` |
| First ink of a drawing → on screen | median 39–42 ms | `ui/tests/measure.py` |
| Bead CPU: idle / Working / Listening | 0 / 4 / 22 % of one core (Working was 38 % with a CSS animation) | `ui/tests/measure.py` |
| Sound starts → core knows | 23 ms | `tests/sound.py` |
| Hand on the mouse during a run of drags → stopped | within 5 of 30 drags, 62 ms each | `tests/together.py` |
| Calculator opened, 47 × 89 worked out and answered | 5.6 s after the words (15.4 s before a guessed field name found the only field and desktop apps were given time to react) | `tests/people.py live5` |
| Memory (PSS) | bead and overlay 164 MB, core 7 MB, four model CLIs 187 MB, browser about 470 MB | one-off |

- On the disk-space question Haiku once gave the total as the free space; Sonnet was right each time. Sonnet is the default.
- The `claude` program streams a plain answer piece by piece (first words at 1.1 s of a 2.5 s answer), but hands over an answer that
  follows a tool call all at once, when it is complete; the answer spreads the words out either way.
- Speech recognition misses its own target: a finished clause arrives p50 541 ms, p95 2279 ms after it was said
  (`voice/bench.py`, real time, target 350/600 ms; section 20 has it since).

## 9. One live program instead of lists of actions (2026-12-22)

The model has one tool, `go`: it writes JavaScript, and the core runs each statement the moment it is complete, while the
model writes the next. The program can end the turn itself (`done('Sent.')`), so there is no closing model step. The earlier
tools (`act`, `look`, `draw`, `widget`, `reflex`, `run`) are functions inside it. Seconds per part of `tests/tour.py`, Sonnet, low
effort; each number is one run, on a machine that was also busy with other work:

| Part | Lists of actions | Live program |
|---|---|---|
| Single commands in 2048 | 2.6–8.5, in 2–5 model steps | 1.4–2.2, in 1 step |
| Six tabs opened, YouTube's closed, all but one closed | 12.3, 23.9 | 4.4, 4.6, 9.0, 10.5 (one more run failed under load) |
| Talk: colour, size, erase | 8.8, 9.4 | 5.6, 6.6, 8.2 |
| Find a face with sunglasses in a film | 19.9, and timeouts | 16.6, 17.3 |
| Draw a diagram in Excalidraw | 12.7, 17.9, 20.2, 23.1 | 11.8, 14.8, 17.0, 17.8 |
| Write, restyle, sign and send an email | 27.9, 38.9, 40.9 | 31.8, 40.8, 41.2, 50.8 |
| Draw a clock, then ideas for it | 13.2, 23.7, 53.4 | 23.4, 25.3, 31.9 |

- Short commands gain most: one model step instead of two or more. Long creative jobs are **not** clearly faster; there the time
  goes into what the model writes.
- What the model reads before the first request fell from about 7,965 tokens to 3,900–4,600.
- `done` ends the turn in about 10 ms. For 2.4 s after it the page is watched; an error it calls out goes back to the model.
- A program goes on while the user talks. A remark changed nothing on the screen (2 → 11 → 19 steps, no words); "how far are you?" was answered while
  the steps went on, 19 → 27 (`tests/people.py live10`).

Effort, Sonnet, same task (three runs unless fewer are given): email low 25, 30, 35 s, medium 28, 31, 32 s, high 39, 45, 48 s;
drawing low 12, 19, 30 s, medium 19, 31 s, high 44 and over 60 s. All ended equally well, so **low** is the default.

**Next to OpenAI's Skydive presentation** (theirs read off the video, ours measured; other machine, network, model and pages, so only a
rough comparison): email about 72 s including the speaking, against ours above without it; first move in 2048 about 4 s against 5.2 s; face
in a video about 30 s against 20–23 s; "close the YouTube tabs" 15–120 ms here, without a model.

**The Password Game, second by second** (neal.fun/password-game; the request was only "beat this game"; nothing in the prompt or the core knows
the game). Theirs is read off a public stream (`OKsbZRXRpJM`, from 18:00.6), which was edited: "video" is time on the video, "clock" the
minutes on their Mac's menu bar. Ours are single runs of Sonnet on low effort, unedited:

| Rule reached | Skydive, video | Skydive, clock | Run 1 | Run 2 |
|---|---|---|---|---|
| 14 | 8 s | ≤ about 1 min | – | 40 s |
| 16 | 11 s | ≤ about 1 min | 49 s | 45 s |
| 20 | 15 s, after a cut | 1–2 min | 131 s | 94 s |
| 24 | 68 s, after cuts and a restart | 3–4 min | 172 s | 113 s |
| 28 | not reached | | 303 s | 744 s |
| 32 | not reached | | 360 s | 806 s |
| Beaten | no: ended after 4–6 min | | stopped at 420 s | **973 s**, 101 characters |

- Skydive is about four times faster over the first 16 rules, where no cut was found. There our steps take 4–5.5 s each, about 3 s of it the model
  thinking before it writes. `MAX_THINKING_TOKENS=0` and `CLAUDE_CODE_DISABLE_THINKING=1` did not stop the thinking,
  and asking for less of it in the prompt made no clear difference (rule 16 at 34 and 41 s against 74 and 39 s; the email 29.5 against 30.4 s), so that was left out.
- 520 s of run 2 went into finding a YouTube video of one exact length. A search that ran over a minute was ended and its results lost;
  since then a long command goes on, and what it has printed is kept.
- "I'm Not a Robot": theirs reached level 26 after 18–20 min on the clock. Ours passed levels 1–3, then the site showed a real
  Cloudflare check, which is left to the user, so there is no comparison.

## 10. Going from page to page, beside a person (2026-12-22)

`tests/hops.py`: jobs that open files in new tabs, small windows and dialogs, look something up there and come back, on local pages with
80–400 ms of delay each. Names, order and places are new with every seed, and what was done is read from the pages and files. The person's
time is worked out with the keystroke-level model (Card, Moran & Newell: pointing 1.1 s, a key 0.28 s, a decision 1.35 s) for someone who knows the way,
reads nothing and makes no mistake; it is a low estimate, not a measurement. Sonnet, low effort, single runs from the request to the end of the turn:

| Job | Ours | A practised person, estimated |
|---|---|---|
| File in a new tab → dialog → small window with a code → back → fill it in | 10.0, 10.9, 11.8, 12.1, 14.3, 16.3 s | 22 s |
| Three shops, each with its delivery cost on another page; the cheapest into the basket | 8.3, 9.7, 10.3, 11.4, 12.7, 18.7 s | 41 s |
| A number from the web into the text editor, saved by name in a folder, and back | 14.7 s last; 21.2–31.8 s on the way there | 32 s |

What these runs found, all fixed: a small window opened by a page never loaded and hung everything (Chrome holds it back until it is told to go on);
tabs went by an old title; a click below the screen's edge looked like the user taking the mouse; a script that met a page change was reported as lost
although it hadn't begun. Guessed waits (`wait(1000)` after a click) were 79 of 798 s over the day's runs; they now end when the page is at
rest, 0.27 s instead of 3 s in the test.

Moving between apps and pages: a page opened, a tab changed or a step back from inside an app now brings the browser out from behind it (it stayed hidden, which cost
two more model steps). A wait after Ctrl+S no longer ends because the window's name changed. A picture of the screen takes about 0.45 s instead of 1.05 s while our own
icon is moving. Reading about something that isn't on a page gives up after 0.6 s instead of 4 s. Without the model, on an idle machine: page from inside an app 0.20 s,
back to the app 0.11 s, new tab 0.17 s, a step back 0.20 s, Calculator opened 0.9–1.05 s, Text Editor 1.6 s (the app's own start).

With two tabs open Chrome goes on calling its window active, so the program read Chrome's tab bar instead of the app in front; GNOME's own word on the window in
front now counts. Going to an app that is already open: 0.2–0.5 s; it took 3–5 s when a page was loading behind it, because the page was asked first. `read` in an app
also looks on the page behind it: once, finding nothing there, the model made up a returns policy.

A page opened just before an app covers the whole browser stopped answering for a second or more in about 3 of 4 runs of `tests/desk_control.py`: most likely because a
covered window may draw only about once a second. With `--disable-gpu-vsync` it didn't happen in 7 runs. The core now logs every browser call over 300 ms (`slow:`).

"Listen to everything again" didn't hold: with "number one press plus" still among the last things said, a plain "press plus" was taken for talk in the room 7 of 8
times. What was said before a rule was taken back is no longer told to the listener: 0 of 8, and the listening test passes 6 of 6.

3 of 97 fresh starts lost the first click, because the window was still growing; now the start waits until it has its size, and 0 of 187 did.

On real sites, Sonnet low, single runs: Hacker News, the most discussed story's poster, their profile, how long a member, and back: 11.2 and 11.1 s, both right
by the site's own data. The first run, 9.4 s, was wrong: the script missed the name and opened the profile of a user called "undefined". Since then a value that
wasn't found stops the program when it gets into an address, a click or an answer. Newest Python against newest Node LTS from their own sites: 17.8 s (answer not
checked). Three trending repositories in tabs, the one with most open issues kept: 27.3 s (counts not checked).

## 11. Other people's timed Skydive tasks

Theirs as reported by the person who tried it, on their machine; ours single runs unless several are given:

| Task | Skydive | Ours |
|---|---|---|
| Click-speed test, 5 s | 22.8 clicks/s ([post](https://x.com/alex_grankin/status/2132933956525765065)) | 115.4 clicks/s |
| Wikipedia race from Cookie Monster, links only (their goal isn't stated; ours was Philosophy) | under 20 s ([post](https://x.com/finnnrmn/status/2132586378852733147)) | 23.8, 26.8 s; before the fixes above 40–48 s |
| Draw a butterfly | about 25 s ([video](https://youtube.com/watch?v=vinrBhsbUaE), 6:49) | 4.8 s, as line drawing over the page |
| Tic-tac-toe | lost ([video](https://youtube.com/watch?v=UJMrCTgJi0I), 21:05) | won in 18.9 s, on another site |

The only public benchmark found is OpenAI's own OSWorld 2.1 figure (about 2 minutes a task, against 11 before; accuracy "similar"). No independent results were
found for OSWorld, WebArena, WebVoyager, Online-Mind2Web or ScreenSpot.

## 12. Snaps, claps, knocks, doorbells

FSD50K `eval` clips the model never learned from, through the code the microphone uses (`voice/sounds/evaluate.py`): caught / false alarms on the others.
Snap 40/48, 11/539; clap 26/40, 12/547; knock 42/48, 7/539; doorbell 13/25, 2/562. In 15 minutes of a talking, typing streamer: 2 false knocks, within one second.
About 2 ms a judgement on one thread; 7.1 MB. No real microphone was used.

## 13. A long job with people talking (2026-12-22/23, `tests/noise.py`, Sonnet low)

A 20-round word game that needs an answer each round, while the lines of a family, a video or recogniser scraps arrive without a break.

As text at speaking pace: before, 2 of 3 jobs were halted by a bystander ("okay stop shouting I can hear you" at "okay stop") and a real "stop" was
missed in 2 of 3. With one decision on the whole sentence, hands still meanwhile: 3 of 3 won, no halt; a real "stop" ended the job 1.5 to 1.8 s after its last word.

As sound (`--audio`: other voices 8 dB quieter, a cafeteria under it, the real voice part): before, all talk became one endless sentence, words were up to
12.9 s late with a gap of 49 s, and a real "stop" was missed. On a busy machine (load 24) decodes took 2.5 to 4 s, so no pause was ever seen in time and no word confirmed. Now, last
run of each kind: 3 of 3 won in 41 to 47 s, no halt, a question in between answered after 3.4 to 4.1 s, a real "stop" worked after 2.5 to 5.1 s.
Speech accuracy didn't change (`voice/bench.py`: 5.6% streaming WER before and after; clause lag p50 582 and 606 ms).

The listener alone (`tests/ear.py`, 2 rounds): 2 of 202 wrong, p50 842, p95 1135 ms.
Known limits: words said right over a video can be taken for the video's; when the AI service is slow (4 to 6 s a verdict was seen for two minutes) so is "stop".

## 14. Another recogniser? (2026-12-22, 76 clips of mostly African and Indian English, each decoded once, machine under load)

| | Phonon-2.5 | Parakeet v2 int8 |
|---|--:|--:|
| WER clean / other speaker 10 dB / 5 dB quieter | 14.5 / 31.3 / 52.0% | 14.5 / 47.9 / 62.4% |
| Words a minute out of babble, 20 / 10 dB below speech, behind the VAD | 0 / 1.5 | 25.5 / 32 |
| The same, one quiet conversation | 104 / 104 | 108 / 98 |
| Peak memory | 971 MB | 1318 MB |

Phonon stays. Both write down a conversation nearby almost in full, so telling who is meant is the listener's work. Cohere Transcribe 2 Nano and Whisper turbo were not measured.

## 15. Whole screens at once, in any browser (2026-12-23, private desktop 1920×1080 at 125%, Sonnet 5.6 low unless said, one run each)

What a real session of 1104 s was spent on: the model 414 s (4.4 to 5 s a step), fixed waits 231 s, waiting because our own clicks were taken for
the user's hand 195 s, reflex programs 189 s (about 160 s of them lost, because places in them counted from another corner than elsewhere).

What was wrong:
- At 125% clicks were cut off at 1535×863 of 1920×1080, so whatever lay further right or down was missed ("Verify" was at y 973), and each click looked like the user's.
- Claude Code shows a model only the first 4096 characters of a tool's description (tested with a numbered list); ours had 4804. `reflex` stood at the end.
- Firefox reports a press through its accessibility interface as done when nothing came of it (a button that had only just come up, 3 of 3 times).

- After some silent steps Claude Code tells the model to keep the user updated, hence "Past halfway: 13 of 20". Switched off for our own process
  (`CLAUDE_CODE_SILENT_TURN_REMINDER_*`, not documented): 5 such lines in two `tests/noise.py` runs before, none in two after, both games won.

| `tests/speed.py`, from the request to the last word | Before | Now |
|---|--:|--:|
| Three boards of pictures, 24 clicks, `boards` in Chrome (tells nothing about itself) | not done after 170 s | 10.3 s, 4 turns, 0 wrong |
| The same in Firefox | 17.9 s, 6 turns | 12.6 and 13.2 s, 4 turns, 0 wrong (a picture comes with the request) |
| New thread, project, message, `threads`, in Chrome / Firefox | – | 7.4 / 8.8 s, 3 turns |
| Six cards dragged to their slots, a box nobody could foresee after the second, `cards`, in Chrome / Firefox | – / 15.2 s | 7.1 / 8.0 s, 3 turns |
| 15 s of hitting discs that jump about, `moles` | 59.2 s, 8 turns | 19.8 s, 2 turns; 48 hits, 0 misses, 86 ms p50 |

Where the time of one turn goes (`cards`): reading the screen 17 to 51 ms, until the model begins 1.1 to 1.4 s, its program 0.5 to 0.7 s (each line runs as soon as it is
written), six drags 0.7 s, checking what came of it and a new picture 0.4 to 1.1 s. So turns are what costs, and one program for all that can be seen or foreseen is what saves.
With no model in between: two boards, 18 clicks in one program, 1.2 to 1.3 s (`tests/chain.py`); four steps by name through screens that weren't there yet, 0.5 to 0.8 s from the first click.

| Model, effort (Firefox) | `boards` | `threads` | `cards` |
|---|--:|--:|--:|
| Sonnet 5.6 low | 12.6 to 13.2 s | 8.8 s | 8.0 to 8.6 s |
| Sonnet 5.6 medium | 14.3 s | 9.3 s | 7.3 s |
| Opus 5.6 low | 15.4 s | 6.6 s | 12.9 s |

All got everything right. Eyesight alone (one picture, 14 targets of many sizes): Sonnet low, medium and high and Opus low and medium hit 14 of 14, median 1.0 px off; Haiku 5.5 is quicker
(0.9 to 1.8 s) but took wrong targets. So low effort costs no accuracy here, and stays.

Reading other browsers: Firefox 59 to 70 ms, Chrome started with `--force-renderer-accessibility` 122 ms at 125%. A Chrome started without it shows no page at all; it can be switched on
at `chrome://accessibility`, but `threads` took 11.9 s as text against 7.4 s from pictures, so that isn't done.
Our click by the extension: 0.07 to 0.1 ms, 100 of 100 arrived, the pointer was away in none of the captured pictures. `lookup` (a web search by a second model): 10.5 s.

Not measured: Edge (not installed here), a real monitor's own cursor layer, several monitors, other providers.

## 16. Learning by doing (2026-12-23, `tests/{kept,learning,coaching}.py`, Sonnet 5.6 low, lookout Haiku 5.5, coach Sonnet 5.6 medium; one run each unless said)

| What | First time | Next time, in a new session |
|---|---|---|
| A running game never seen before (20 s, then 25 s asked for) | 71.7 s, 2 runs | 38.9 s, 1 run, with the program it had kept |
| A booking form with other words | 4.6 s | 3.8 s, in 2 steps both times: within the spread of single runs |
| A kept program asked for in its own words, no model | | done in 84, 99, 341 and 737 ms (the last two on a busy machine) |

The lookout, replayed on 4 real jobs from the session logs (10, 11, 22 and 59 programs): 8 to 58 calls a job, $0.0013 to $0.0052 for the whole job at list prices.
A call takes about 1 to 1.5 s beside the work, the first of a job 1.2 to 6. It called `stuck` in 3, 1, 5 and 8 of them. Read by hand, most were right (typing into the wrong field
over and over; probing a game board blindly), some came a step early. The coach is one call of 1,200 to 6,700 new tokens and up to 2,400 written, 6 to 17 s.
Before it saw the whole screen at the end of a job, the lookout once took a finished booking for undone; whoever changes its text should check for that.

## 17. Who is being spoken to (2026-12-23, 583 utterances of 3 real sessions labelled by hand afterwards, 265 of them held out and scored twice)

| | Before | After |
|---|---|---|
| Meant for it, not taken | 50 of 218 | 13 of 218 |
| Not meant for it, taken | 3 of 27 | 7 of 27 |
| Verdict, median | 912 ms | 939 ms |

Five or more of the seven are one conversation with another person about making images, which in words looks just like a request. First word to first action, as text
without sound, 5 sentences: 5.5 s when it begins during the sentence, 7.8 s when it doesn't.

## 18. From a step to the next look (2026-12-23, `tests/sight.py`; three real sessions, 760 programs, read on this computer only)

Where the time of a step went: the model 3895 s (median 3.9 s from being told to its program being written; half of the tokens it wrote were
thoughts, the median program has 104 letters), programs with a fixed `wait(ms)` 1816 s (median 2.0 s), reflexes 1072 s, all other programs 476 s, looking afterwards 508 s (0.54 s with a picture, 16 ms without).
586 of 915 results came with a picture. 89 programs did nothing but look or wait. Programs clicked by place in 333 cases, by name in 38.

Now the screen is followed from the moment an action begins, so when the program is over it is known since when it has been at rest; the text is read and the picture taken at the same time, and
again if anything moved meanwhile. Median of 6, private desktop at 125%, one at a time; "right" = told the result and not the state on the way:

| Step | Firefox before | Firefox now | Chrome before | Chrome now |
|---|--:|--:|--:|--:|
| `picture()` alone | 410 ms | 68 ms | 467 ms | 76 ms |
| click, `picture()` (colours fade for 0.4 s) | 1247 ms | 765 ms | 1277 ms | 746 ms |
| click, `wait(2000)`, `picture()` | 1930 ms | 856 ms | 1836 ms | 854 ms |
| click, `wait(2000)` | 1437 ms | 816 ms | 999 ms | 793 ms |
| click, the answer comes at once | 308 ms | 372 ms | 432 ms | 358 ms |
| click, the answer comes after 260 ms | 612 ms, 4 of 6 right | 614 ms, 6 of 6 | 700 ms, 5 of 6 | 624 ms, 6 of 6 |
| click, the answer comes after a fade of 0.4 s | 341 ms, 2 of 6 right | 607 ms, 6 of 6 | 997 ms, 6 of 6 | 628 ms, 6 of 6 |
| a key that does nothing | 278 ms | 498 ms | 330 ms | 501 ms |

Chrome was measured with the build before the last one, which looked at the screen about twice as often. The final build was measured in Chrome only on a busy machine
(load 19): 220, 889, 1262, 827, 532, 689, 711 and 529 ms, 6 of 6 right each time. A wrong look costs a turn of the model, 3.9 s, so waiting 0.2 s longer where nothing happens is worth it.
On a page that never rests a step takes 1351 ms, before 1210 ms.

- A picture comes by itself where the screen changed but the words say nothing new. In the sessions 36 of 115 results without a picture were followed by a turn only to look.
- Buttons and the like without a name are told of, with their icon or place; they were left out without a word.
- The keyboard going to another control is one line, not four.

Processor, a film over the whole screen: 0.4% of a core before; while an action is followed 11%, after the result was read 0.4% again (21% for 30 s in a first version).
`tests/speed.py` in Firefox, one run each: `threads` 8.4 s before, 7.0 s now; `cards` 8.9 s before, 10.4 s now, 3 turns every time: within the spread of single runs, so no gain is shown there.
In our own browser, whose pages are asked and not watched, an answer that comes 260 ms after a click is still missed.

## 19. Footprint (2026-12-23, `bench/footprint.py`, i5-1335U shared with other work, load 5 to 13)

Before and after run back to back, twice; both figures of each are given. The bead is the web process and `dive_ui.py` together.

| What | Before | After |
|---|---|---|
| Quiet room: bead CPU | 2.4, 2.1 % | 0.1, 0.0 % |
| Quiet room: core CPU | 0.3, 0.2 % | 0.0, 0.0 % |
| Quiet room: wake-ups a second, all processes | 592, 569 | 426, 359 |
| After speech: bead CPU | 2.6, 2.5 % | 0.4, 0.2 % |
| After speech: screen capture, 1280×800 | 16.7, 14.4 % | 12.5, 9.1 % |

Screen capture with the whole 1920×1080 screen changing: 31.7, 34.7, 33.2 % of a core before and 16.3, 15.3, 16.0 % after (load about 10);
private memory 24 → 17 MB. While somebody talks, no difference beyond the spread. `smooth.py`: 59.6 pictures a second working, listening and flying.

No memory to speak of was saved. The voice process holds about 800 MB of its own: 630 MB the model (600 M encoder weights, a byte each, in fermion's
own buffers), 130 MB torch, the rest Python, numpy and the VAD. Nothing is held twice and load buffers are already handed back.
No gain from: `malloc_trim` (8 to 44 MB after a decode, taken again by the next), `MALLOC_ARENA_MAX` and the trim thresholds, ONNX's arena off.
fermion's other CPU paths take more (tried on Colab, two cores: 985 to 2,700 MB against 785) and hear differently or slower.
The core grows from 10 to about 50 MB once the screen has been looked at: freed screen copies that glibc keeps. Holding its mmap threshold
gives back 32 MB but makes a fresh 1920×1080 copy 4.5 to 6 ms instead of 0.5, so it is not done.
PSS leaves out swapped memory, so on a full machine these figures can look smaller than they are.

## 20. Hearing an accent, quietly, with others talking (2026-12-24, i5-1335U shared with other work; Colab CPU for the model comparison)

"Before" is 5e6f9f9: Phonon-2.5 on the processor. Clips: Ghanaian broadcast speech (`ghanaopenai/ghana-english-speech-600hrs`, CC BY-NC 4.0, for testing
only, not in this repository; some of its transcripts are cut or damaged, which every engine pays for), commands spoken by synthetic voices, our own test
clips. Nobody's real recordings, no real headset, no real whisper.

**The real voice process** (`tests/ears.py` in `scripts/headless.sh`, a simulated room as its microphone): 15 clips the settings were not tuned on, 3 rounds, before and now
strictly in turn. Middle of the 3 runs (lowest to highest). "Last words" is from the last sound of a clip to its last text at the core, middle and 90th percentile.

| | WER before | WER now | last words before | now | load before | now |
|---|--:|--:|--:|--:|--:|--:|
| near | 16.3 % (15.3-16.8) | 6.8 (6.8-8.4) | 515 / 1582 ms | 516 / 1593 | 6-8 | 5-10 |
| quiet | 16.3 (15.3-19.5) | 10.0 (9.5-10.5) | 526 / 1577 | 558 / 909 | 10-12 | 4-10 |
| faint | 20.0 (18.4-20.5) | 10.0 (9.5-11.1) | 443 / 622 | 541 / 611 | 5-9 | 3-9 |
| Bluetooth headset, narrow band | 18.4 (15.8-18.9) | 8.9 (7.4-11.6) | 514 / 1590 | 555 / 1614 | 4-9 | 3-7 |
| music behind | 16.8 (14.7-22.6) | 8.9 (8.4-8.9) | 1049 / 5918 | 630 / 1010 | 11-15 | 4-11 |
| somebody talking behind | 71.6 (67.9-100.5) | 25.3 (22.6-27.9) | 1768 / 3098 | 1377 / 1737 | 6-12 | 4-6 |
| a video from the own speakers | 20.5 (18.4-24.2) | 8.4 (6.8-9.5) | 806 / 1826 | 821 / 1388 | 5-9 | 4-8 |
| three sentences without a stop | 17.9 (13.2-21.1) | 7.4 (7.4-8.9) | 1384 / 2064 | 789 / 1657 | 9-17 | 7-13 |
| near, 8 busy loops beside it | 14.7 (14.7-20.5) | 10.0 (8.4-11.1) | 4313 / 6527 | 984 / 1685 | 15-17 | 13-18 |

- In every condition the worst run now has fewer wrong words than the best run before. The delay is another matter: with a quiet or faint voice or a headset the middle one is 30 to 100 ms
  **longer** than before, close by and with a video it is the same; it is shorter with music or a talker behind, without a stop, and on a busy computer. "Low hundreds of ms" is not reached.
- "Before" does its work on the processor and so raises the load it is measured under; its rounds of quiet, music and talk were busier than those of now.
- First words wrong, near: 5, 6, 5 of 15 before, 3, 3, 3 now. A sentence of which nothing was heard: one in each talk run and one in a busy run before; now none in these
  27 runs, one in 8 more with a video (below).
- Memory of its own: 684 to 969 MB before, 127 to 227 MB now, with the model on the graphics chip, whose share is not in that. Free memory of the whole computer: 1015 MB less before, 769 MB less now.
- An earlier set of 14 clips, 5 rounds, before the last corrections: near 8.2 -> 5.7, faint 8.2 -> 5.0, talk 48.4 -> 8.2, video 9.4 -> 5.0, but headset 5.7 -> **6.3**: the end of the speaker's own
  sentence was cut off. That is corrected, and the settings were tuned on that set, so its low numbers say little.
- Nano instead of unified, 3 rounds in turn: near 7.4 and 7.4 %, faint 11.1 and 11.1, headset 12.6 and 10.0, talk 30.0 (up to 69.5) and 26.3, video 10.0 and 10.5; ready after 15 to 23 s
  instead of 3 to 13, 334 to 402 MB instead of 155 to 226. What it gains on whole clips does not arrive here, so **unified stays**. Ultra was not run in the voice process.

**The first second of a video.** Until the echo filter knew the room, a scrap of the video ("In April you ask") passed for the user in 5 of 15 starts, and in one of 11 video runs a scrap and
the first sentence probably ran together, which counts as nothing heard. All figures with a video here are with the adaptive filter of that day, which is being replaced; they have to be measured again.

**Still wrong.** With somebody talking behind, the speaker's own very quiet endings ("read it to me", "be late") are marked `behind`. Of names: "Takarati" for Takoradi, "Kamasi" for Kumasi.
Broadcast speech over broadcast speech at like loudness runs together.

**The model, whole clips, Colab.** 199 clips of broadcast speech, 3302 words; difference with its 95 % range from resampling the clips:

| | WER | against Phonon |
|---|--:|--:|
| Phonon-2.5 (before) | 18.2 % | |
| parakeet-unified-en-0.6b Q8, 731 MB | 16.4 % | -1.9 (-3.9 to -0.2) |
| parakeet-ultra Q8, 740 MB | 15.7 % | -2.5 (-4.5 to -0.9) |
| Cohere Transcribe 2.0 nano Q8, 528 MB, set to English | 14.2 % | -4.1 (-6.0 to -2.4) |

On the first 46 clips only: Qwen3-ASR 1.7B 7.5 % (2.2 GB; 480 s of sound took 1375 s on two cores), nano 7.4, ultra 9.1, unified 11.2, granite-speech 5.0 470M 12.5, Phonon 14.9.
On 32 commands by synthetic Ghanaian voices, often garbled, they can't be told apart (36 to 42 %); giving them the names hardly helps.
Left to find the language itself, nano writes Japanese over music; set to English, "Thank you." over 4 of 16 pieces. Unified writes "Okay." or "Yeah." over 10 of 40 noises.
On a processor alone (two cores) nano takes 1.6 times as long as Phonon, so Phonon stays for computers without a graphics chip.

**Streamed, virtual clock, 47 of those clips, 765 words:** before 19.2 %, now with unified 16.5, now with nano 14.9 (against before: -4.3, from -7.0 to -1.6;
the other differences could be chance). On 16 of them Phonon went from 11.3 to 7.7 with the new scheme alone, and wrong first words from 9 to 5: they had been fixed on about a second
of sound ("wiki page", "pink tab"). Silence in front of a clip changes nothing (48 commands), so no onset was lost.

**What didn't work.** Leaving out quiet words at either end of a decode also cut off "read it to me", the speaker's own falling voice, in 4 of 5 runs over the headset. Comparing with anybody
heard in the last 30 s took the first five faint clips after normal ones for somebody else; now it has to follow within 2 s, at the price of 39.4 instead of 34.8 % on 11 clips with a talker.

**Quiet.** 14 clips from -26 down to -60 dB, room noise up to 3 dB below the voice: WER 5.0 to 5.7, none missed, and the VAD catches 96 to 99.6 % of the
loud frames. Eight times the gain changed nothing beyond the spread, so there is no automatic gain and the VAD's threshold stays.

**The echo filter (the same one) helps.** 14 clips once, a video from the computer's own speaker 3 dB below the voice: 23.9 % without, 5.0 with; 12 dB below 5.7 and 4.4; nothing playing
or music 5.0 either way. No other noise suppression was tried.

## Not measured yet

Real-voice WER and latency; 8 vs 4 STT threads; macOS and Windows anything; Codex / Gemini / Antigravity CLI step times;
local small routing models; Mutter ScreenCast capture time; overlay window behaviour on GNOME Wayland; VPN/WARP A/B.
These are in [EXPERIMENTS.md](EXPERIMENTS.md).
