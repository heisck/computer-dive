# Measurements

In the order they were made: where two sections differ, the later one counts, and the earlier one says what was so then. Sections 1 to 7 are from before the program was built.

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

(On 29 December the way was 32 ms instead of about 90: section 30.)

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
| Screenshot JPEG q60 | 92 ms | 72 KB ≈ about 1,365 image tokens by the old rule (w×h/750; see below) |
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

What a picture costs Sonnet 5.6, counted by the API as the difference to the same request without one (2026-12-24): 451 tokens at 768×432, 703 at 960×540, 1,708 at 1536×864, 2,694 at 1920×1080;
WebP, JPEG and PNG the same. That is ⌈w/28⌉ × ⌈h/28⌉ + 3, not w×h/750. Dive sends half the width of the desktop as programs count it: 768×432 on this screen (1920×1080 at 125%), 960×540 at 100%; 1536×864 only where the text says little (until 2026-12-24 also whenever the first look took over 0.4 s, which a busy laptop made common).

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

**No longer what runs** where there is a graphics chip: that is Parakeet unified since 24 December (section 24). Phonon is for computers without one.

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
  (`voice/bench.py`, real time, target 350/600 ms; section 24 has it since).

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

## 20. A voice of its own (2026-12-24, `bench/speak-bench.py`, `tests/speech.py`, `tests/own_voice.py`, `tests/talk_to_me.py`)

**How it sounds**, judged on Colab: 24 sentences in a voice that comes with the model, and 4 in each of 6 cloned ones (LibriSpeech dev-clean, 6 to 8 s, CC BY 4.0).
Errors are those of Whisper small.en; UTMOS guesses how natural people would find it (the real recordings: 4.15); likeness is the cosine of ECAPA embeddings
(real recordings of one person: 0.66, of two: 0.09, 0.33 at most).

| Model | Errors | UTMOS | Cloned: errors | UTMOS | Likeness, lowest | Licence |
|---|---|---|---|---|---|---|
| **NeuTTS Mini 1** | 0.0% | 4.34 | 0.0% | 4.49 | 0.60, 0.48 | NeuTTS Open 1.1: may be passed on; no commercial use from $1M yearly revenue |
| Phonon-31m | 0.9% | 4.42 | no cloning here | | | Apache 2.0 |
| Kokoro 82M | 1.8% | 4.48 | no cloning | | | Apache 2.0 |
| Supertonic 3 | 0.0% | 4.37 | not looked at | | | OpenRAIL-M |
| Piper medium | 3.1% | 4.41 | no cloning | | | |

With so few words 1% is one or two of them, and "Sent." heard as "scent" is among them. NeuTTS was run through its maker's public page there, the others on the
machine itself. Speeds from there say nothing: it was shared and busy.
Chatterbox Nano (MIT), which clones too, held 2.7 GB of memory and had not finished its first sentence after four minutes there, with little of the processor to itself; it was given up and not judged. Pocket TTS did not start there.

**How fast** on the i5-1335U, five fresh processes each, 12 sentences a process, median (lowest to highest). Two others were working on the laptop (load 8 to 13)
and its cores ran at about 2.0 GHz, not the 4.6 they can.

| | First sound | Worst of 12 | Real-time factor | CPU per second of speech | Memory |
|---|---|---|---|---|---|
| NeuTTS Mini, own voice of the model | 131 ms (98 to 149) | 193 ms (184 to 268) | 0.27 (0.21 to 0.29) | 0.53 s | 253 MB |
| NeuTTS Mini, cloned voice | 134 ms (126 to 326) | 277 ms (242 to 487) | 0.23 (0.20 to 0.43) | 0.46 s | 293 MB |
| Phonon-31m, all cores | 133 ms (119 to 272) | 320 ms (178 to 383) | 0.42 (0.35 to 0.49) | 2.17 s | 398 MB |

With the laptop at rest (others 8 to 14%), two runs: first sound 42 and 48 ms, real-time factor 0.095 and 0.100, 0.20 s of CPU, 239 and 252 MB. The maker says
47 ms, 0.095 and 206 MB on phones, so the speed holds and the memory nearly. Why it varies: the same work costs 0.2 s of CPU at rest and 0.4 to 0.8 s when the
cores are shared and clocked down. Four threads instead of two gain nothing at rest and take twice the CPU, so two are used.
A voice is learnt in 2.3 to 4.6 s at rest, 4.8 to 9.1 s busy. One made on the laptop from 5.9 s of a LibriSpeech speaker has a likeness of 0.57 over six sentences
(0.35 for "Sent." alone); two other recordings of that speaker have 0.78 and 0.85.

**In the whole program**, load 7 to 16: "talk to me from now on" switches it on in 4.1 to 7.6 s, a spoken question is answered aloud after 3.2 to 5.7 s, 0.1 to 0.4 s after it was
written, "stop talking" takes 2.2 to 4.0 s (the AI decides), Esc 13 to 20 ms (3 runs, 30 of 30 checks). An answer that is ready is heard 0.37 to 0.90 s after it is written, 1.1 to 2.5 s if the voice
has to start first.

**Hearing itself**, with the microphone open and the sound led back into it 40 ms late (`tests/own_voice.py ai`, the user's words are clips): every round is three long answers, which
must be said to their end without becoming a request, and four times the user speaking over one. The last code, three rounds at once at load 6 to 11: with another voice than Dive's, with
**the very voice Dive speaks with**, and with that voice over headphones: 9 of 9 answers said to their end, 12 of 12 times the user was heard. It fell silent 0.7 to 2.4 s after they began, once
5.7 s (a long sentence over headphones). What decides is how far a sound rises above what the filter leaves of our own, not whose voice it is. When somebody plainly speaks, Dive goes down to a quarter at once.

The echo filter, in simulated rooms, both sides with the same voice; what is taken out of Dive's voice, and how far the user is above what is left of it (dB; user 6 dB below Dive in the microphone; medians):

| Room | taken out, 0 to 0.5 s | 0.5 to 1 | 1 to 2 | after 4 | user at 0.7 s | at 3 s |
|---|--:|--:|--:|--:|--:|--:|
| straight back | 2.5 | 18.3 | 18.1 | 23.1 | 13.9 | 20.6 |
| laptop | 2.4 | 21.6 | 17.3 | 22.7 | 12.7 | 18.3 |
| laptop, speaker distorting | 2.4 | 9.7 | 12.4 | 11.8 | 5.5 | 8.6 |
| hall | 3.4 | 13.7 | 14.3 | 15.1 | 7.4 | 11.5 |
| headphones (nothing to take out; 28 before) | 0 | 0 | 0 | 0 | 27.1 | 28.0 |

The adaptive filter before it had 3 to 5 dB from 0.5 to 1 s, left the user at 1 to 2 dB at 0.7 s and at 6 to 9 at 3 s, and over headphones *added* Dive's voice (28 dB down to 3 to 11).
The new one takes about 10 % of a core while something plays and 27 % while the user speaks over it; the old one took 3 %. It never makes the sound louder.

**A lone "Stop" over Dive** was lost about every second time, because a pause was decoded once, sometimes 0.03 s too soon; it is now asked again until there is a word. That still left 2 of 12 unheard, for two reasons.
Of a sound shorter than a second the model often makes nothing unless there is quiet around it, and beside a short word it reads what is left of Dive's own voice, 40 dB lower, as words. On 45 recordings of
what it was given: "Stop" 17 times, nothing 26, something else 2; with half a second of quiet at both ends 41, 2, 2; with the leftovers taken out too 43, 2, 0. Now both are done (the quiet only if nothing was
found, the leftovers only beside a lone word); over 12 short commands in 3 voices without Dive 92 of 108 right before, 101 now; of 60 noises 17 were taken for "Uh" or the like before, 18 now.
The first short sound after a start also took 3.4 to 4.5 s on a busy computer with nothing cached, for the chip was not warmed up for that length; now 1.2 s. After that 6 of 6 at load 12 to 13.

On an overloaded computer the microphone loses pieces of 5 ms and the two recordings slip apart; that is noticed and put right.

## 21. The user's clicks while Dive has the pointer (2026-12-24, private headless GNOME, 50 clicks a round, load 9 to 26)

| | before | after |
|---|---|---|
| while Dive drags, same machine and moment, 14 rounds each | 4 rounds with clicks nobody made, 1 with one missing | none too many, 1 of 700 missing |
| while Dive points, GNOME held up by 0 to 25 ms on purpose | one missing in 4 of 8 rounds | none in 22 rounds |
| pressed exactly between Dive's getting there and its click, on purpose | 0 of 20 came to the user's place | 14 of 14 |

Our own button was looked at 2 ms after letting go; on a busy computer it was still down and was taken for the user's. The one still missing fell
between two clicks 36 ms apart. A press that begins and ends while our button is down is told to nobody and can't be given back.

## 22. Work of many kinds (2026-12-24, `tests/varied.py`, Sonnet 5.6 low, 1920×1080 at 125%)

Eleven jobs in programs that were already open, behind another window; what is really in the file or page afterwards counts. Twice on the same build:
22 of 22 right, first step after 1.9 to 4.5 s, whole jobs 4 to 46 s. In one of the 22 a word also went into another window.

Sixteen jobs, twice on a later build (load 9 and 6 at the start): 32 of 32 right. Medians of the two rounds: first program after 2.2 and 3.2 s, 2 and 3 turns, whole job 7.2 and 9.6 s; the longest,
a flag drawn in JS Paint, 103 and 53 s. Of 98 turns the model thought in 61, a median 1.4 s (95 %: 5.1 s); a whole turn took 2.6 s (6.3 s). 80 % of a job's time was the model's.
In one of the two rounds the user went to another window just as a click was made, and "2024" and Enter were typed there. Since then nothing is typed or pressed in a window that came up
unasked until it is said which is meant (`tests/unmeant.py`: 11 of its checks failed before, none now). It is looked at after every four letters and before Enter, once those have arrived; the few that are
on their way at that very moment still land there. 176 letters take 577 ms with it, 595 without (medians of 15, the command itself included).

## 23. From the words to the first act (2026-12-24, `bench/{request,flow,look}.py`, 1920×1080 at 125%, i5-1335U shared with other work, load 8 to 17 unless said)

**What each part of a request costs the model** (Sonnet 5.6 low, 12 requests each on six screens; those of one run by turns; "thinks" is how often it thought before it acted):

| Run | Sent | First act, median (quartiles) | Thinks first | Sent |
|---|---|--:|--:|--:|
| 1 | All, as it was | 1512 (1213–2174) ms | 4 of 12 | 64 KB |
| 1 | Without the picture | 2372 (1821–2558) | 10 of 12 | 12 KB |
| 1 | Without `<known>` (learned programs and notes that fit) | 1672 (1223–2290) | 4 of 12 | 64 KB |
| 1 | Without the extras in the system prompt (drawing kit, habits, wishes, fonts) | 1970 (1270–2296) | 8 of 12 | 62 KB |
| 1 | A whole sentence, not one still being spoken | 1421 (1189–1861) | 3 of 12 | 64 KB |
| 1 | Without all of these | 1344 (1027–2421) | 2 of 12 | 10 KB |
| 2 | All, as it was / without the picture | 2236 (1190–2447) / 1912 (1778–2114) | 8 / 10 of 12 | 64 / 11 KB |
| 3 | All, as it was | 1344 (1153–2378) | 5 of 12 | 64 KB |
| 3 | With "the program is the first thing you write" | 1358 (1239–1530) | 1 of 12 | 64 KB |
| 4 | The same without the picture | 1846 (950–2104) | 7 of 12 | 10 KB |
| 5 | The same, picture as WebP, whole size | 1137 (1060–1422) | 3 of 12 | 37 KB |
| 5 | The same, picture as WebP, half size (kept) | 1178 (1081–1345) | 4 of 12 | 24 KB |

The very same request had medians of 1512, 2236 and 1344 ms in three runs, so only lines of one run may be compared, and no single part shows a gain beyond the spread. What makes the numbers jump is whether
the model thinks first: that adds 0.7 to 1.3 s. It did so more often without the picture in the full request (27 of 36, against 17 of 36 with it), but not in the bare one. So the text alone was not found to be quicker.
Half size takes 1,257 tokens less than whole by the rule in section 4; not counted for this run.

**The old build next to the new one**, one growing conversation, 12 requests each: first act 1756 ms (1673 to 2409) and 1714 ms (1271 to 1848), worst 2712 and 2086 ms, sent in all 4732 and 1231 KB.
On this line the medians are the same within the spread. On a slow one (`slow-line.py`: 1 Mbit/s up, 120 ms more, 8 each) the pictures are what counts, because each request uploads the whole
conversation: turns 3 to 5 took 5855 ms before and 2678 now, 6 to 8 took 8836 and 2770 ms. That is why the picture is small and the conversation is emptied once it is quiet and long.

**Everything around the model** (`flow.py`, a stand-in answers at once; median and quartiles):

| | Before sending, old | new | Whole, old | new | Last request, old | new |
|---|--:|--:|--:|--:|--:|--:|
| Chrome, a form, n=40, load 5 to 8, final build | 120 (99–134) ms | 49 (42–61) | 696 ms | 589 | 528 KB | 99 |
| Firefox, a form, n=20, load 7 to 9, final build | 135 (101–161) ms | 49 (36–73) | 723 ms | 576 | 513 KB | 91 |
| Chrome, a form, n=15, load 9 to 13 | 280 (211–385) ms | 78 (75–93) | 941 ms | 674 | 528 KB | 119 |
| Firefox, a form, n=15, load 9 to 13 | 171 (136–207) ms | 73 (65–86) | 834 ms | 649 | 511 KB | 95 |
| Chrome, Wikipedia, n=15, load 9 to 13 | 126 (88–137) ms | 106 (90–147) | 702 ms | 653 | 646 KB | 181 |

The first request after a while has the screen's capture to start: 253 (247–528) ms new, 258 (196–377) old in Chrome (4 each), so a typed one is no quicker. When the first words were heard 1.5 s before,
it is 62 (52–111) against 291 (220–416) ms (4 each), in Firefox 55 against 234 (2 each).

**One look** (`look.py`, the final build, 30 looks each by turns, 75 for the form; load 3 to 7; median and quartiles, letters):

| Page | Old | New |
|---|--:|--:|
| Chrome, a form | 64 (55–77) ms, 1485 | 34 (29–41) ms, 1291 |
| Chrome, Hacker News | 165 (135–233) ms, 4398 | 68 (58–118) ms, 4436 |
| Chrome, a shop | 54 (48–76) ms, 2232 | 32 (26–38) ms, 1385 |
| Chrome, Wikipedia | 178 (166–196) ms, 3409 | 100 (82–106) ms, 2961 |
| Chrome, a sheet | 110 (86–135) ms, 847 | 52 (41–67) ms, 698 |
| Firefox, a sheet | 124 (99–165) ms, 646 | 59 (52–70) ms, 582 |
| Firefox, Wikipedia | 131 (93–218) ms, 3392 | 78 (56–94) ms, 2814 |

No look told fewer lines than the others of its build. At load 9 to 17 the same comparisons gave 107 against 45 ms for the form and 358 against 168 ms for Hacker News (15 each): the numbers jump with what else the laptop does.
The names of what is in a window are asked for right from the program (AT-SPI's own connections) and no longer through the bus. Neither Chrome nor Firefox gives its whole tree in one call (`Cache.GetItems`: unknown method).

**Real tasks** (`tests/speed.py` in Firefox, Sonnet 5.6 low, one run each side by side; all succeeded): `threads` 7.6 s old, 8.3 and 5.5 new; `cards` 8.6, 7.1 and 7.3; `boards` 13.9, 11.7 and 13.2, no wrong clicks.
First act: 3292, 2673, 4511 ms old; 2919 and 2773, 2022 and 1952, 2485 and 2585 new. Too few runs to call it more than "not worse".

**The way there.** The API answers a ping in 88 ms, so another route could save 60 to 120 ms at most; no other is installed here and none was tried. An address not looked up lately took 2 to 6 s
at times (18 of 36 lookups over 1 s in one run); it is now looked up when the user begins to speak. The CLI keeps its connection for about 5 minutes.

**Reading the picture here** (tesseract, 5 runs a screen): 141 to 1250 ms, 57 to 904 letters, and nothing of a board's pieces or of icons. The small picture is 6 to 30 KB, so this isn't done.

## 24. Hearing an accent, quietly, with others talking (2026-12-24, i5-1335U shared with other work; Colab CPU for the model comparison)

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
the first sentence probably ran together, which counts as nothing heard. The figures with a video above are with the adaptive filter of that day. With
the filter of section 20 none of 15 starts did that (load 2 to 4), and three rounds of the 15 clips gave 7.4 % (7.4-11.6) and 891 ms (862-1091), the same as before within the spread.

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

## 25. Another model as the brain (2026-12-24, `bench/as`, `bench/models.py`, `tests/varied.py`, `tests/speed.py boards`, 1920×1080 at 125%)

**Sonnet 5.6 low stays.** Nothing tried was quicker over whole jobs, and every Haiku got some wrong.

The same build and instructions; only the model was changed. Two brains worked at the same moment, by turns. The laptop was busy with other work (load 13 to 28), so whole-job times are longer than usual for all.
Seven jobs: `mail`, `seats` (drawn, no text), `hall` (a long page of rules first, then a form with traps), `form` (details in another tab), `shopping` (two windows), `sheet` (formulas), `boards`.
Right or wrong is what is in the file or page afterwards. Per turn: median (quartiles), ms.

| Brain | Turns | First sign | Program begins | Whole answer | Thought in, for | Jobs right | Turns a job | Jobs with a failed program | A job costs |
|---|--:|--:|--:|--:|--:|--:|--:|--:|--:|
| Sonnet 5.6 low (now) | 41 | 1320 (1151–1486) | 2296 (1846–2632) | 2296 (1851–2650) | 27 of 41, 1143 | **12 of 12** | 3.4 | 3 | 3.9 c |
| Sonnet 5.5 low, no thinking | 23 | 2423 (2150–2561) | 2879 (2487–3367) | 2895 (2519–3436) | 0 | 6 of 6 | 3.8 | 3 of 6 | 4.3 c |
| Haiku 5.5 low | 43 | 1041 (946–1273) | 2506 (1757–2975) | 2552 (1846–3025) | 36 of 43, 1310 | 11 of 12 | 3.6 | 6 | 0.25 c |
| Haiku 5.5 low, no thinking | 33 | 1162 (970–1312) | 1616 (1456–1929) | 1649 (1387–1982) | 0 | **2 of 6** | 5.5 | 1 of 6 | 0.3 c |
| Haiku 5.5 high, no thinking | 26 | 1138 (1020–1220) | 1830 (1591–2029) | 1886 (1625–2097) | 0 | 5 of 6 | 4.3 | 3 of 6 | 0.25 c |
| Haiku 5.5 medium | 4 | 1115 | 3296 | 3346 | 4 of 4, 2130 | 1 of 2 | 2.0 | 0 of 2 | 0.15 c |

Prices are what the CLI reckons at API rates; under the subscription they only count towards the limit.

Seconds for the whole job, each run (✗ wrong):

| | mail | seats | hall | form | shopping | sheet | boards |
|---|--:|--:|--:|--:|--:|--:|--:|
| Sonnet 5.6 low | 5, 7 | 8, 10 | 11, 17 | 11, 9 | 9, 10 | 45 | 15 |
| Sonnet 5.5 low, no thinking | 10 | 10 | 22 | 11 | 10 | 56 | – |
| Haiku low | 10, 11 | 7, 7 | 17, 12 | 7 ✗, 12 | 32, 20 | 44 | 21 |
| Haiku low, no thinking | 5 | 1 ✗ | 5 ✗ | 7 | 1 ✗ | 97 ✗ | – |
| Haiku high, no thinking | 9 | 10 | 9 | 5 ✗ | 7 | 66 | – |
| Haiku medium | – | – | 10 | 7 ✗ | – | – | – |

- **Haiku low** gives its first sign 0.3 s sooner (the quartiles overlap), then thinks longer and more often. The program begins no sooner than Sonnet's.
- **Haiku high without thinking** is the only one worth a second look: it begins 0.5 s sooner a turn (the quartiles overlap). But it took more turns, and the six jobs came to 106 s against 94 s for Sonnet (medians added up);
  12 turns and 7 failed programs in the sheet made that difference. The four short jobs it got right took 35 against 39 s. One run each, so neither is more than chance.
- **Haiku low without thinking** is the quickest a turn (0.7 s). Twice it did nothing at all and only repeated the request or wrote "-", once it left out the kitchen that was asked for, and in the sheet it gave up after 24 turns, with nothing in the file.
- **Sonnet 5.5** is slower from the first sign on. The spreads of the two Sonnets do not overlap there.
- `form` went wrong in 3 of 5 Haiku runs in the same way: `type('Arrival', '03/14/2027')`. Dive said "typed into Day Arrival" while the date stayed empty, and Haiku ended without checking. Sonnet 5.6 wrote `2027-03-14`, which the field takes.
- `boards`: 24 clicks, none wrong, for both. In the other jobs wrong clicks were not counted.
- Quick Haiku handing hard jobs to Sonnet was not tried: without thinking it fails on short jobs too, and with thinking it is no quicker, so there is nothing to gain at the front.

**Turning thinking off.** CLI 2.1.357 ignores `--thinking disabled` and `MAX_THINKING_TOKENS=0` for these models; it still sends `adaptive` (seen with a local server in place of the API). `CLAUDE_CODE_EXTRA_BODY='{"thinking":{"type":"disabled"}}'` does work
for Haiku 5.5 and `between_tools` for Sonnet 5.5; the service then counted 0 thinking tokens in all of these turns. Sonnet 5.6 refuses `disabled` with an error.

**Two bugs of ours seen on the way, corrected since** (`tests/unasked.py`): `type('Hours', '4')` in a number field in Chrome made 44 of it in 3 of the first 4 runs, whatever the model: Chrome said yes to the value and took it a moment
later, by when it was typed a second time. And a date it can't take is now an error that says how to write it. The three wrong `form`s of Haiku were that.

After both corrections `form`, `hall`, `mail` and `shopping` once more, on a calmer laptop: Haiku high without thinking 2 of 4, then 4 of 4 right (10, 2, 9, 10 s and 14, 7, 8, 14 s); Sonnet 5.6 low 4 of 4 (16, 8, 10, 9 s).

Not run: drawing, flag, files, terminal, code, slides and the real sites. Three sessions did not come up on the busy laptop ("no frame captured") and were run again.

## 26. Is the picture alone enough? (2026-12-24, `bench/seen.py`, Sonnet 5.6 low, 1920×1080 at 125%, load 10 to 28)

Whole jobs of `tests/varied.py`, the variants one after the other on each job. The window they ask about is in front, but for "shopping". Right is what is in the file or page afterwards.
**a** text and picture, as it is; **b** only a picture of 960×540; **c** only one of 1536×864; **d** a picture and the names of what can be pressed or typed in, no other text. Also b and c were told which windows and tabs
are open behind, which no picture shows, and how to get text in a program (`read`, `see`). Names still work in all of them. Middle, and from a quarter to three quarters of the jobs:

| | a | b | c | d |
|---|--:|--:|--:|--:|
| Nine jobs once: right | 9 | 9 | 9 | 8 |
| turns / thought before acting in / failed steps, all nine | 20 / 10 / 2 | 27 / 17 / 6 | 24 / 13 / 2 | 23 / 12 / 3 |
| 13 jobs (four of them twice): right | 13 | – | 13 | 12 |
| turns / thought in / for, all 13 | 28 / 14 / 19 s | – | 35 / 20 / 24 s | 35 / 18 / 22 s |
| first act | 2.4 s (2.3–2.9) | 3.0 (2.4–3.3) of 9 | 3.6 (2.3–5.7) | 3.0 (2.4–3.8) |
| whole job | 6.8 s (3.7–9.7) | 9.6 (4.9–14.5) of 9 | 8.2 (6.2–11.6) | 10.0 (5.6–12.0) |
| first token, all turns | 1198 ms (1060–1429) | 1063 (1024–1174) of 9 | 1193 (1131–1389) | 1162 (1036–1400) |
| new tokens a job | 4059 (1944–5216) | 2805 (1851–4371) of 9 | 4238 (3997–7061) | 5815 (3149–7611) |
| read from the cache a job | 15646 | 14518 of 9 | 15507 | 25946 |
| written a job | 321 (111–429) | 248 (203–561) of 9 | 284 (232–332) | 334 (210–420) |

Turns (seconds) of each job; two figures are two rounds:

| | a | b | c | d |
|---|--:|--:|--:|--:|
| small print (10 px) | 1 (3), 1 (3) | 1 (4) | 2 (6), 2 (6) | 2 (8), 1 (4) |
| below the visible part of a page | 1 (4) | 1 (3) | 1 (5) | 1 (3) |
| Wikipedia in Firefox | 2 (7) | 3 (10) | 3 (12) | 3 (12) |
| a form, details in another tab | 3 (8), 3 (10) | 5 (15) | 3 (7), 3 (9) | 3 (10), 3 (12) |
| Files | 3 (10), 2 (7) | 2 (10) | 2 (11), 2 (8) | 4 (11), 3 (10) |
| LibreOffice sheet | 4 (20) | 7 (40) | 6 (26) | 4 (13) |
| icons without words | 2 (7) | 2 (5) | 1 (2) | 2 (5) |
| seats, only drawn | 1 (3) | 2 (6) | 2 (6) | 2 (6) |
| shopping, two windows behind a third | 3 (12), 2 (7) | 4 (15) | 4 (15), 4 (12) | 2 (8, wrong), 5 (17) |

- Job by job, c took more turns than a in 7 of 13, as many in 4 and fewer in 2; b more in 5 of 9, fewer in 1; d more in 6 of 13, fewer in 1. The times lie within the spread, and so few jobs prove no difference. But nothing speaks for leaving the text out.
- It saves next to nothing: with the same picture the text added 119 to 520 tokens to the first message (seats, icons, form, small print) and about 1,550 where a whole sheet was told of, the large picture is 1,708. The first token came no sooner without the text (1193 against 1198 ms);
  only the small picture alone was 0.1 s quicker, and it lost that again in turns.
- What is lost: letters too small for the picture and what the page says are first read in a program, which is a turn; names no picture shows (a date's "Month", "Day" and "Year" fields; the sheet's boxes, where b typed a cell's name into the font box).
- Typed or pressed in the wrong place: only that font box. All variants found things by name that were further down, and hit icons and seats by place.
- The one wrong result isn't about seeing: `click('d18')`, a key, then `paste(text, 'd18')` put the text in place of the list's last line, twice of two: the second press on the same spot counted as a double click. Corrected since: a field that has the keyboard isn't clicked again (`tests/paste.py`).
- Before the window was brought in front, one more round with another window over it: small print, all four right, 2, 3, 3 and 2 turns.

So the text stays. The switch is in commit 861091d only (`DIVE_SEE`), which `bench/seen.py` needs. Not measured: an idle computer, long conversations, other models, VS Code, a drawing.

## 27. The picture ready beforehand, and LibreOffice (2026-12-24, `bench/{flow,look,eyes}.py`, 1920×1080 at 125%, private headless GNOME, i5-1335U shared with other work)

Old is 43c6a2a. Old and new by turns, no model; median (quartiles).

**From the words to the request going out** (`flow.py chrome 8 states`, load 12 to 24):

| | Old | New |
|---|--:|--:|
| first request after a quiet time, n=4 | 561 (403–624) ms | 151 (112–185) ms |
| the same, first words heard 1.5 s before, n=4 | 107 (83–116) | 112 (67–114) |
| the five after it, n=40 | 70 (62–98) | 79 (60–101) |

A shorter run before it (load 6 to 10): 341 against 114 ms (2 each), 67 against 63 (1 each), 56 (49–60) against 67 (56–82) (15 each). So the gain is in the first request. The later ones are no quicker: the
screen has just changed, so the picture has to be made then all the same. Their median was 9 and 11 ms higher in the two runs, within the spread; whether the preparing gets in the way there was not looked into.

**Why capture isn't always on.** With a film over the whole screen, capture kept gnome-shell at 17.5 % of a core instead of 6.2 (load about 10). On a still screen it costs next to nothing, but nobody knows beforehand
which it will be. So the capture process stays loaded and the stream is made anew: 50 to 71 ms, where a start of everything took about 250. Pausing the stream instead gave no more frames afterwards. It runs from the first
sound of a voice or an opened input until nothing has needed it for 30 s. The small picture is made then too, about every 400 ms at most and only when something changed; before it goes out it is compared with the screen as it is.

What that costs, % of a core over 5 s each, once (`eyes.py`, load 5 to 7):

| | Core, old | new | Capture, old | new | gnome-shell, old | new | Memory, core + capture, old | new |
|---|--:|--:|--:|--:|--:|--:|--:|--:|
| at rest, still screen | 0 | 0 | none | 0 | 3.4 | 0.6 | 10 MB | 11 + 21 |
| at rest, film | 0 | 0 | none | 0 | 5.4 | 6.6 | 10 | 11 + 19 |
| somebody speaks, still screen | 0 | 1.0 | 0.4 | 0.8 | 2.0 | 0.0 | 13 + 46 | 46 + 35 |
| somebody speaks, film | 0.4 | 7.0 | 10.6 | 11.6 | 13.4 | 16.2 | 13 + 46 | 44 + 34 |

**Making it smaller** (median of 15, results equal to the byte): the whole screen at its own size 20.2 -> 4.5 ms, to 1536 wide 12.6 -> 7.2, to 960 5.2 -> 3.7, to 768 4.8 -> 2.9. Comparing two small pictures: 0.1 to 0.3 ms.

**One look** (`look.py apps`, 15 looks each, load 8 to 18; tokens are about letters / 1.8):

| | Old | New |
|---|--:|--:|
| Settings | 36 (31–39) ms, 879 letters | 34 (30–37), 879 |
| Files | 22 (20–26), 655 | 26 (20–33), 655 |
| Text Editor | 15 (14–20), 249 | 14 (13–17), 249 |
| Writer, 3 pages | 416 (332–464), 2892, nothing of the text | 231 (148–269), 4364, with the paragraphs in view |
| Calc, 13 rows of 5 | 211 (206–231), 3096, no cells | 212 (196–253), 3534, with the cells in view |

A second run of the last two (10 each, load 4 to 10): Writer 272 against 150 ms, Calc 595 (570–652) against 543 (397–642). LibreOffice's time went into `Cache.GetItems`, 667 ms for 2016 items, most of them not on
the screen. Its menus stood there twice; the rest is as before. The letters went up, not down, because what the document says was missing before. The first three had nothing worth cutting.

## 28. All of it together (2026-12-24/25, `bench/flow.py chrome 3`, 1920×1080 at 125%, private headless GNOME, i5-1335U shared with other work)

The core pushed earlier that evening (16852a5, with its own scripts) and the one with the picture kept ready, by turns, on the settings page; a stand-in answers for the model at once. Median (quartiles), ms:

| | Before sending | First act | All |
|---|--:|--:|--:|
| First after a quiet time, old (n=4) | 162 (160–175) | 155 | 698 |
| the same, new (n=4) | 88 (74–92) | 81 | 621 |
| The ones after it, old (n=30) | 41 (37–44) | 41 | 562 |
| the same, new (n=30) | 40 (37–45) | 40 | 563 |

So only the first one is sooner. With the model: `varied.py` form, hall, mail, files, sheet, shopping and seats once each, all right, in 8, 5, 4, 5, 12, 9 and 4 s, the first step after 1.5 to 2.8 s.

**A film can still halt a job.** In `noise.py video` the film's "oh no he stopped" was now and then taken for the user's: the job was halted in 2 of 7 runs with the new core, one of them on an overloaded laptop, and in 1 of 6 with the old one. The listener is the same in both. Not corrected.

**Keys and the window in front.** A key sent through GNOME's input method (IBus) goes to whichever window has the keyboard when it comes back from there. With the desktop so busy that this takes longer than a look at the windows, up to four letters can still land in a window that comes up at that moment; Enter was not seen to.
Having GNOME itself refuse keys for another window (a keyboard of the extension's own) did not help, since the keys wait after that check; it was taken out again.

## 29. A voice without the room behind it (2026-12-25, `voice/dive_clean.py`, `voice/tests/test_speak.py`)

Public speech (LibriTTS-R dev-clean, CC BY 4.0, 5 to 8 s, 4 speakers) with fan, hum and keyboard noise made here, street and office noise of DEMAND (CC BY-SA 3.0),
babble of other speakers and made-up room echo, at 20 and 5 dB; on Colab, two cores. BAK is DNSMOS's mark for the background (1 to 5), pause the level left where
nobody speaks beside the words, likeness the cosine of ECAPA embeddings with the same recording without the noise.

**Which cleaner** (the same 48 noisy recordings for every row: 4 speakers, 6 noises, 20 and 5 dB; the last column the 4 recordings without noise):

| | BAK | pause, dB | likeness | likeness at 5 dB | without noise: likeness |
|---|--:|--:|--:|--:|--:|
| as it was | 3.00 | -14 | 0.86 | 0.80 | 0.97 |
| high-pass and spectral gate to -25 dB | 3.43 | -26 | 0.84 | 0.77 | 0.99 |
| RNNoise | 4.00 | -36 | 0.84 | 0.76 | 0.96 |
| GTCRN (0.5 MB) | 3.96 | -29 | 0.83 | 0.76 | 0.99 |
| DeepFilterNet 3 (needs its own torch) | 4.08 | -35 | 0.87 | 0.81 | 1.00 |
| **DPDFNet-2, 48 kHz (10 MB, Apache 2.0)** | 4.14 | -40 | 0.89 | 0.83 | 0.99 |
| the same, never more than 12 dB | 3.73 | -24 | 0.87 | 0.83 | 0.99 |

**As it was against cleaned**, the same 116 recordings both ways; every cell is as it was / cleaned. "Words" counts what Parakeet got wrong in the copies
(576 words at each level), the number "three" left out of the count, which it writes as a digit.

| | | recording: BAK | pause, dB | likeness | copy: BAK | floor, dB | likeness | with another recording |
|---|--:|---|---|---|---|---|---|---|
| 20 dB | 24 | 3.62 / 4.19 | -21 / -41 | 0.91 / 0.95 | 4.15 / 4.16 | -43 / -60 | 0.69 / 0.70 | 0.60 / 0.64 |
| 15 dB | 24 | 3.39 / 4.16 | -16 / -41 | 0.89 / 0.92 | 4.11 / 4.16 | -40 / -59 | 0.66 / 0.70 | 0.58 / 0.63 |
| 10 dB | 24 | 2.92 / 4.12 | -11 / -40 | 0.85 / 0.89 | 4.04 / 4.15 | -36 / -61 | 0.62 / 0.67 | 0.56 / 0.61 |
| 5 dB | 24 | 2.37 / 4.09 | -6 / -39 | 0.80 / 0.83 | 3.74 / 4.15 | -32 / -60 | 0.57 / 0.64 | 0.51 / 0.59 |
| room echo, four strengths | 16 | 3.55 / 4.13 | -22 / -27 | 0.89 / 0.88 | 3.63 / 4.19 | -31 / -47 | 0.65 / 0.66 | 0.54 / 0.55 |
| no noise | 4 | 4.16 / 4.21 | -34 / -41 | 0.97 / 0.99 | 4.19 / 4.20 | -54 / -58 | 0.74 / 0.73 | 0.65 / 0.67 |

Words wrong in all 116 copies of each: 1 of 2,668 as it was, none cleaned. So the noise costs the copy no words; it costs it the background and the likeness.

At 5 dB of steady noise 2.9 to 3.4 dB more stays than is taken out, with babble 1.0 to 3.8; below 2 the recording is refused with the line about noise, as what is left
of the voice is least like its owner there.

**The wait.** The model works 10 ms at a time, so the recording (at 48 kHz) is cleaned while it is read and only its end is left. On the laptop with nothing else of ours
running (`scripts/turn.sh alone`, others 9 to 25 %, load falling from 13 to 7), six readings of 7 s: 0.07 to 0.16 s from the stop to the checked recording, the model
loaded in 0.05 to 0.07 s while they still read. With the processor wholly taken by others (load 25 to 30) 0.17 to 2.6 s. In the panel (`tests/clone_panel.py`), from
"Done reading" to "Listen": 0.06 to 0.10 s at load 8 to 11, 0.4 to 5.3 s at load 23 (before the last change of the settings). One thread with denormal numbers set to
zero: cleaning 7 s at once took 1.9 s on one idle-pinned fast core instead of 6.1 s without that; at load 30, 4.4 s against 6.8, 5.2 s with two threads for twice the
processor time, 11 s with four. A voice learnt before is cleaned and learnt again at the next start of the speaking process, once, which makes that start some seconds
longer.

**Recorded in real rooms** (2026-12-26). DAPS (Mysore, CC BY-NC 4.0; only measured on, nothing of it is kept): studio speech played and recorded with an iPad in an office
and in a conference room and with an iPhone in a living room. 8 speakers, 6 to 9 s each, 19 recordings, each learnt as it was and cleaned (the panel's way:
`Run`, then `usable`). Likeness here is the cosine of WeSpeaker ResNet34 embeddings with the studio recording of the same words, so it compares only within this table.
Cells are as it was / cleaned.

| | | recording: BAK | pause, dB | likeness | copy: BAK | floor, dB | likeness | with another recording |
|---|--:|---|---|---|---|---|---|---|
| iPad, office | 8 | 2.94 / 4.02 | -31 / -69 | 0.92 / 0.88 | 3.69 / 3.98 | -25 / -33 | 0.59 / 0.62 | 0.60 / 0.59 |
| iPad, conference room | 8 | 3.05 / 4.14 | -31 / -69 | 0.93 / 0.91 | 4.00 / 4.11 | -31 / -36 | 0.62 / 0.64 | 0.61 / 0.61 |
| iPhone, living room | 3 | 3.09 / 4.16 | -27 / -69 | 0.90 / 0.86 | 3.80 / 4.08 | -28 / -37 | 0.54 / 0.55 | 0.53 / 0.57 |
| all | 19 | 3.01 / 4.09 | -30 / -69 | 0.92 / 0.89 | 3.84 / 4.05 | -28 / -35 | 0.59 / 0.62 | 0.59 / 0.60 |

None was refused (12 to 30 dB stayed above what was taken out; refused is under 2). Words wrong in the copies: 3 and 3 of 285. A copy made from the studio
recording itself (8 speakers): BAK 4.15, floor -49 dB, likeness 0.71, with another recording 0.69, 1 word of 120. So on real recordings too the copy's background gets
better and the likeness does not suffer; what the room does to the voice itself (its echo) stays, and such a copy is less like than one from a studio.

## 30. Heard sooner, the right person, fewer tokens (2026-12-29, i5-1335U shared with other work)

From the 20 kept sessions (read on this computer only): 687 restarts threw away a median of 838 ms of thinking (75 % 1,584, 90 % 2,569), but asking anew itself took 51 ms (95 % 355);
3,321 of 15,619 judgements were of the same words with only an "um" more. The coach was called 234 times for being stuck; by the rule it has now it would have been 102.

| | before | now |
|---|---|---|
| Said while the model thinks about a later step, until it is told (`tests/breaks_in.py`, stand-in model, 6 rounds) | after that step | 21 to 22 ms |
| "Stop" said over an answer read aloud, judged as stop (12 wordings asked 3 times each: "Stop" itself) | 0 of 3 | 3 of 3 |
| `tests/own_voice.py ai`, all of it right | 1 of 2 | 2 of 2 |
| The right one of two people of one first name (`tests/right_person.py`, app and page, 10 cases) | 2 of the 5 in the app | 10 of 10, 3 runs |
| Instructions sent along with every call | 15,616 letters | 12,659 |

**Haiku 5.5 as the listener.** `tests/hearing.py`: Sonnet 5.6 low 2 of 124 wrong (909 ms), Haiku low 18 of 124 (720 ms), 11 of them taken for no reason. On 120 real sentences of the logs
(30 of each verdict) Haiku, with instructions written for it, differed from Sonnet in 54, Sonnet from itself in 12; it said stop 18 times where Sonnet didn't. Sonnet stays.

**Network.** The entry point is in Accra, 32 ms there and back; an open connection answers in 0.24 to 0.28 s. No other route can take 100 ms off the 32, so nothing was built; `network: there and
back` is in the log from now on, in case that changes.

## 31. Words and their box, silence at work, what a desktop can do (2026-12-29)

From the 614 answers in the kept sessions: 12 answers given while the work went on never got their end, 10 of them on 29 December, so the box held their last word back until its 8 s timer. 17 texts
were wiped again after they had been shown (14 between two steps), on the screen for 0.2 to 0.3 s after their last word. The core's pieces come quickly: 95 % of the gaps between them under 91 ms.

| | before | now |
|---|---|---|
| Glass standing empty in front of the words while they are written (`ui/tests/together.py`, filmed at 125 %) | up to 62 px | 4 px, the rim (9 of 9) |
| First letter after the box | in a later picture | in the same picture (9 of 9) |
| An answer given while it works, until its end is known | with the 8 s timer | under 0.3 s (`tests/silent.py`, 3 of 3) |
| Words between two steps that are seen | 14 of 194 in the logs | none (`tests/silent.py`, 3 of 3); a final answer after work appears whole, a median of 0.29 s after it would have begun |
| On a desktop whose shortcuts aren't the usual ones: done as asked (`tests/own_ways.py own`, real AI) | 2 of 6, the rest "done" though nothing had happened | 6 of 6 |
| Text typed for one window that landed in the user's, who changes windows just then (`tests/cell_away.py`, 32 tries a run; so rare that this proves little by itself) | 1 of 96 | 0 of 96 |

Four other requests to the desktop (windows side by side, another workspace, all windows, a picture of one) took as many turns as before: 33 against 34 in 12 each. A sentence in the instructions
to use the desktop's own ways changed nothing (0 of 6) and was taken out; what helps is that a key that does nothing here says so.

**Kept programs that no longer do** (`tests/learning.py repair`, real AI): one with names the form hasn't got and one that did it and then said that it failed. Both jobs were done, once, and both
programs were made anew after them (in 8 and 14 s, while nothing went on); the next booking went by the mended one, 8.3 s, then 4.4 s. The first time and the second of one kind of job: booking
4.6 s, then 2.3 s; the game two runs, then one.

**Whole jobs, against the version before all of this** (`bench/rounds.py`, real AI, both at the same moment; 17 kinds of job, 53 pairs): all right on both sides, median 18.6 s before and 19.0 s now
(+7 %, 95 %: -2 to +18), 276 and 282 steps. So no gain there, and none was the aim of most of it: what got quicker is being heard, not the work. The AI takes to asking for a picture after every
step in some conversations and keeps to that until the conversation ends, in both versions (15 fresh ones each: in 4 before, in 5 now); a sentence on what a picture costs changed little (3) and was left out.

**Size at rest** (program, voice, bead and browser, in the private desktop): 1,831 MB before, 1,841 MB now, of that speech recognition 922, the browser 481; 2.6 and 2.7 % of one core.

A final answer goes by itself: 5 words after 6.7 s, 12 after 8.8 s, 40 after 23.8 s, unless the user speaks and gets a newer one (52 of 614).

## Speech in real use (2026-12-30)
From the user's own kept sessions, read on this computer only: from the last word of a piece until it is passed on, 0.89 s at the median of 3,574, a tenth over 1.77 s. The clips of section 24 gave 0.52 to 0.56 s in a
quiet room.

## Not measured yet

How many words are wrong with the user's own voice; its own voice through real speakers in a real room; macOS and Windows anything; the steps of Codex and Antigravity over whole jobs; small models on this computer as
the listener. What is planned stands in [EXPERIMENTS.md](EXPERIMENTS.md).
