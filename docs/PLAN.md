# Computer Dive — plan

Working name **Computer Dive**. A free, open-source, local-first voice computer-use agent for Windows, macOS and Linux.
It floats over the screen like OpenAI's Sky/"Skydive" (our own design, not a copy), and it runs on the user's own signed-in
AI CLI (Claude Code, Codex, Gemini CLI, Antigravity), the same way Synapse Local does. No API keys, no hosted relay.

Numbers here come from [MEASUREMENTS.md](MEASUREMENTS.md); open questions are in [EXPERIMENTS.md](EXPERIMENTS.md).
Outside research (Sky, other agents, OS APIs): [research/gemini-research.md](research/gemini-research.md).

## 1. What we are building

1. **Read the screen as text, not pictures.** Every visible control with its role, name, value, state and exact screen
   box, from the OS accessibility tree and the browser DOM. ~340 tokens for a YouTube page vs ~700 for one small screenshot,
   in 33–46 ms. Screenshots and OCR only where there is no tree (games, canvases), or when the model asks to look.
2. **Act while the user is still talking.** Speech is transcribed continuously. Each finished instruction ("open YouTube")
   goes to the model right away, so YouTube is already open while the user says the next part. Background talk is ignored
   in silence.
3. **Run things in parallel without losing context.** One lead model keeps the conversation. Independent jobs run in
   parallel lanes; batched and parallel tool calls cut model steps.
4. **Remember and predict.** A successful action sequence is saved as a skill (names and roles, not pixels). Next time the
   positions are already known, and a matching request can run with no model step at all.
5. **Draw and show things.** The model's cursor can write, draw and place widgets (HTML/SVG/JS in a sandbox) on an
   overlay, in any colour the user asks for. That's the Synapse Local board idea, moved onto the desktop.
6. **Quiet, clean UI.** One small round glass bead at the top centre, never a panel: still when idle, and what it is doing
   shows inside it while it listens or works. Its cursor flies out of it, writes answers straight onto the screen where there
   is room, and flies back. No transcript, no steps, no buttons to approve things. Answers are spoken only when the user asks for it. The bead can be moved
   by hand or by asking.

### What we learned about Skydive (shipped by OpenAI on 2026-12-14, Mac only)

From the research report (§1.2), checked against independent coverage:
- It streams **live desktop video and raw audio into one multimodal model** (GPT-6.1 Terra) instead of a screenshot loop;
  OpenAI reports ~2 min vs ~11 min per OSWorld 2.1 task. We can't stream video into a CLI, so our equivalent is a **live text
  scene** (deltas pushed as the screen changes) plus **clause-by-clause speech**. It's the same idea in the form the CLIs accept.
- Its own cursor, with a speed setting (including a slow "Deliberate" mode). **The user takes over by moving the real mouse,
  pressing Esc, or talking over it.** We copy the behaviour, not the look.
- It draws circles, arrows, highlights, scorecards and short callouts over apps, and gives short on-screen text, not speech.
- Its panel sits top-centre and can be dragged to the corners; ours is a bead at the top centre, as asked.

## 2. What "fast" means (the targets we test against)

| Path | Target | Today's evidence |
|---|---|---|
| Speech → partial text on screen | ≤ 300 ms | prefix decodes 194–338 ms for 1–3 s; tail/stream decode unmeasured (E13) |
| End of an instruction → first action (model path) | ≤ 1.2 s | warm model step 0.7–1.0 s |
| End of an instruction → first action (cached skill, no model) | ≤ 150 ms | to measure (E5) |
| One semantic action (press/type/navigate) | ≤ 50 ms + the app's own reaction | Mutter input ~1 ms; DOM describe 33–46 ms |
| Cloud cursor flight, any distance | ≤ 180 ms, never blocks the action | to tune (E12) |
| Screen description, incremental | ≤ 50 ms | DOM 33–46 ms; AT-SPI full walk 551–785 ms → cache (E8) |
| User stops talking → YouTube golden task done | p50 ≤ 2.5 s, p95 ≤ 4 s (stretch: 2 s) | last clause alone today ≈ 3–4.5 s (model step + heat map 1.4–2.1 s), so the heat map must be prefetched the moment any video opens |

**"Move faster" mode** (when the user says so): cursor flight drops to near-zero, post-action checks are local only (no
extra model look), effort stays low, independent steps fan out to lanes, and speculative prefetch is on.

## 3. Why the design looks like this (from the measurements)

- **Model steps are the cost, not model size (so far).** Haiku, Sonnet and Opus all took 0.7–1.0 s to their first tool call on a
  warm worker. That is a floor (3 warm samples each, tiny prompt and tools); E0 redoes it with real tools, real scene
  sizes, 30 interleaved runs and p50/p95, since output speed will separate models once a program is 100–400 tokens. So a small model passing work to a big one (or the reverse) adds a whole step. **Default: one lead model does
  the thinking**, the user's pick, on low effort. Small local models are used only where they remove a step (addressee
  filter, skill matching), never as a relay. E1 confirms or overturns this.
- **The model shouldn't compute pixels.** Tools take targets by name/role (`press "Subscribe"`); the core resolves them to
  elements and boxes. Coordinates are a fallback for canvases and games.
- **Fewer, bigger steps.** The model writes one program for the whole job, whose actions wait for their targets by themselves, and the model
  may send several tool calls in one message (seen: 6 in ~650 ms). The core checks results locally and only reports back
  what failed or what changed.
- **Never wait for the chatter.** The closing sentence after the last tool call (~0.8 s) is shown when it comes, and the
  core never waits on it. But a message that arrives during it queues behind it, so clauses are coalesced (one in flight per
  worker, later fragments merged into it) and E17 tests interrupting a worker mid-closing-text.
- **Warm everything.** The CLI workers (first turn on a fresh process: 1.8–4.9 s), the browser, the STT model (60 s first
  compile) and the accessibility caches all start with the app.
- **Other agents' published wins point the same way:** Agent S3 cut LLM calls 52% by mixing code/shell with GUI steps;
  UFO2 cut steps up to 51.5% by planning several actions at once; Stagehand replays cached actions with zero model tokens
  (research §1.3, §4). We use all three: shell/URL shortcuts, one program per job, skill cache.
- **A new instruction mid-task** is written into the lead worker's stdin; the stock CLI picked it up at the next step
  (one run; E17 covers it arriving during thinking, during a slow tool, and during the closing text). If it is independent (a different app or tab), a spare warm worker takes it straight away. If it corrects the
  current task ("no, the other channel"), the core cancels that lane's queued actions first.

- **Only one thing can hold the real mouse and keyboard.** Mutter, CGEvent and SendInput all drive the single pointer and
  focus, so actions declare whether they need real input. Those go through one input lock; API-level actions (CDP per tab,
  AT-SPI/UIA/AX actions) run in parallel lanes.
- **The screen is pulled, cheaply.** A stock CLI only takes new context as a user message (which costs a model step) or a
  tool result, so the core doesn't push changes: every message from the user
  and every result of a program carries the screen as it is then.
- **Long sessions slow down.** Context grows with every clause and tool result, the CLI compacts mid-task, and the prompt
  cache expires after ~5 idle minutes. The core rotates the lead session with a short summary and keeps scene text out of
  the cached prefix (E18 measures time to first token against context size).

## 4. Architecture

```
 mic ─► dive-voice (Python, uv) ─────────────── clause events ─┐
        Silero VAD · Phonon-2.5 streaming (+25 hotwords from   │
        on-screen names) · Smart Turn v3 end-of-turn (8 MB)    │
                                                               ▼
 typed text ─────────────────────────────────────────► dive-core (Rust, one binary)
                                                       ├─ intake: addressee filter → skill matcher → dispatcher
                                                       ├─ brain: warm CLI worker pool (Claude Code stream-json,
                                                       │         Codex app-server; Gemini CLI is one-shot today)
                                                       ├─ MCP server: stdio shim per worker → core over a Unix
                                                       │         socket / named pipe, with worker identity
                                                       ├─ scene: OS accessibility adapters + CDP + window geometry
                                                       │         event-driven cache, deltas, OCR/screenshot fallback
                                                       ├─ executor: lanes per window/tab, waits, local checks, cancel
                                                       ├─ memory: target cache + recorded skills (SQLite)
                                                       └─ overlay bridge: cursor flights, drawings, widgets
                                                                 │
 dive-app (Tauri v2: Rust + React/TS webview) ◄──────────────────┘
   bead · type box on click · answers written on the screen · settings
   overlay window: cursor, ink, widgets (GNOME: Shell extension draws the overlay if E11 says so)
```

### Languages

- **Rust** for the core and the app shell: fast, one static binary per OS, direct OS APIs, no runtime to install.
  Crates to evaluate in phase 1: `atspi`/`zbus` (Linux), `uiautomation` / `windows` (Windows), `objc2` + AX/CGEvent and
  ScreenCaptureKit (macOS), `chromiumoxide` or a raw CDP websocket, `rmcp` (MCP server), `ort` (ONNX), `rusqlite`, `tokio`.
- **TypeScript/React** inside Tauri for the panel and overlay (reuses Synapse Local's widget sandbox and mic animation).
- **Python via uv** only for speech, because Phonon ships as the `fermion-research` package (CPU on Linux/Windows, MLX on
  Apple silicon). Same sidecar pattern as Synapse Local's voice helper.

### Per-OS adapters

| | Read the screen | Act | Capture (fallback only) | Overlay |
|---|---|---|---|---|
| Linux GNOME | AT-SPI2 (`atspi` crate) + our Shell extension for window boxes | Mutter RemoteDesktop D-Bus (no dialog, ~1 ms, measured) | Mutter ScreenCast → PipeWire | Shell extension or XWayland window (E11) |
| Linux KDE/other | AT-SPI2 (+ KWin script for window boxes) | portal RemoteDesktop + libei (`ashpd` + `reis`), `persist_mode=2`, save the rotating restore token every launch; uinput last | portal ScreenCast + `pipewire` crate | layer-shell where supported |
| macOS | AXUIElement (`objc2`; set `AXManualAccessibility` on Electron apps) | AX actions, then CGEvent | ScreenCaptureKit (excludes our overlay) | NSPanel, click-through |
| Windows | UI Automation with `CacheRequest` batching (`uiautomation` + `windows`) | UIA patterns, then SendInput (can't reach elevated windows) | Windows Graphics Capture | layered topmost window |
| Browsers | CDP DOM + AX (Chrome/Edge/Brave); Firefox via its a11y tree | CDP input / DOM | CDP screenshot | — |

Browser choice: the agent drives its own Chromium/Chrome profile, which the user signs into once (no risk to their everyday
sessions, fewer bot checks than a logged-out profile). Recent Chrome refuses a debug port on the default profile, so driving
the everyday browser would need a companion extension (`chrome.debugger`) instead; that's a later option.

**The GNOME Shell extension is required on GNOME, not optional.** GNOME refuses `Shell.Screenshot` and `Introspect.GetWindows`
to outside programs (both measured: `AccessDenied`). The extension supplies window boxes, the overlay (Wayland gives normal
windows no always-on-top), the global Esc / take-over signal, and the real pointer position, so we can tell the user's mouse
from ours. Costs: the user enables it once (a re-login on Wayland), and it needs upkeep per GNOME version.

### Which CLI can do what (to fill in; E10)

| | Warm process | New message mid-turn | Interrupt | Parallel tool calls | Partial tool JSON |
|---|---|---|---|---|---|
| Claude Code (`-p` stream-json) | yes | yes, at the next step (1 run) | to test | yes (1 run) | yes |
| Codex (`app-server`) | yes (Synapse) | to test (`turn/steer`?) | to test | to test | to test |
| Gemini CLI | no, one-shot today (Synapse) | no | no | to test | to test |
| Antigravity (`agy`) | to test | to test | to test | to test | to test |

### The tool the model gets

One: `go`, a program in plain JavaScript that runs while it is being written (`live.rs`, `live.js`). Clicking, typing, reading, drawing,
small panels, shell commands and per-frame reflexes are functions in it, so what one line finds the next can use without another model
step. It lives beside the model: when the user speaks, the model is told how far the program is and it goes on; the model can
answer, add to it, or `cancel()` it. Remarks about the job steer it and get no reply; questions do.

### Safety (enforced by the core, built from phase 1, not left to the model)

- **The user always wins.** Moving the real mouse, pressing Esc, or talking over the agent pauses it at once (as in
  Skydive); the panel's stop button cancels every lane.
- **No approval prompts** (decided by the user, 2026-12-22). A request covers every step it takes, including sending, buying,
  deleting and terminal commands. The model asks only for facts it can't know, in one line. `dive run --careful` turns
  the old questions back on, as a one-line yes/no answered by voice.
- **Screen text is marked untrusted** in every tool result, and the model is told that a step only a page wants is not taken.
  Without approval prompts this instruction is the only thing between a hostile page and the terminal, so it is tested with
  hostile pages.
- **Password and card fields are refused** in code, whatever the model asks.
- **Private things stay private.** Password fields are redacted. Not built yet: password managers, banking apps and private windows are
  left out of what goes to the model, with a user-editable list.
- **Only our tools.** Every CLI built-in (Bash, Edit, Read, WebFetch…) stays disabled, as in the benches, so everything
  goes through the core. The MCP shim talks to the core over a Unix socket / named pipe with a per-run token, not open loopback HTTP.
- **Always-listening is judged per hour.** E4's bar is false actions per hour of real room audio, low-confidence commands may
  only do reversible things, and the agent ducks or pauses media it played so the mic doesn't take orders from a video.
- Same as Synapse Local: no reading CLI login files, per-launch token, loopback only.

### Limits to check before building on them

- **Subscription use.** Each clause is a model request and spare workers multiply that. Measure tokens per hour (E19),
  show usage in the panel, handle a rate-limit stop cleanly, and check each provider's terms for driving their CLI from an
  always-on app.
- **Memory.** Each warm CLI process is a few hundred MB; the pool size follows free RAM (this machine: 15 GB with ~6 GB free).

### Who decides what the user meant

Meaning is a model's job, never a word list. Speech reaches two models as it is spoken: a listener (`ear.rs`, Sonnet, three at once, each
sentence judged on its own; Haiku got a quarter to a half of `tests/ear.py` wrong) reads the sentence so far after every new word and says whether it is for us
and whether the running work should halt; the main one
gets each piece as soon as it is complete, while the user goes on talking. `intake.rs` holds shortcuts for whole requests that can only mean one
thing ("scroll down"), so those take milliseconds. Harmless ones (scroll, open, play) run at once; ones that change something wait for the listener's
verdict on exactly those words. With a drawing on screen only unmistakable ones run.

## 5. Phases (each ends with its checks green and a review)

| Phase | Builds | Done when |
|---|---|---|
| 0 Measure | bench scripts, this plan | ✅ first numbers in MEASUREMENTS.md |
| 1 Walking skeleton | Rust core with CDP scene and actions, MCP shim, one warm Claude worker, typed input, core-enforced gates; spikes: GNOME Shell extension (geometry, overlay, take-over), Windows UIA + macOS AX read speed | typed YouTube task works end to end; E0, E10, E17 run on the real tool path |
| 2 Desktop scene + input (Linux first) | AT-SPI adapter (bulk Cache API baseline, then events), Shell extension, Mutter input + ScreenCast with the input lock, executor waits/checks/cancel | fixture tests pass; E8, E14 pass |
| 3 Voice | dive-voice sidecar, VAD, Phonon streaming + hotwords, clause coalescing, addressee filter, media ducking; false-wake harness before always-on | E4, E13, E16 pass; golden task passes from recorded WAVs |
| 4 App | Tauri app, bead, overlay cursor, ink, widgets, theme (typed input stays first-class) | E11, E12 pass; visual review |
| 5 Speed | target cache, skills (with postconditions), speculation, lanes, partial-JSON start, fast mode | E1, E2, E3, E5–E7 pass; golden timings meet §2 |
| 6 macOS + Windows | AX/UIA adapters, capture, overlay, permissions flows, installers (`install.sh`, `install.ps1`, npm launcher like Synapse) | fixture tests on all 3 OSes; golden tasks on self-hosted machines |
| 7 Release | docs, site, red-team pass, beta | full suite green on 3 OSes |

## 6. How everything gets verified

- **Unit tests** in every layer: `cargo test`, Vitest for the UI, pytest for dive-voice.
- **Scene fidelity tests.** Fixture apps (a GTK app, a Qt app, a web page; WinUI and AppKit fixtures in phase 6) with known
  layouts. The core's `look` must report every control with the right role/name and a box within 1 px of the toolkit's own value.
- **Executor tests.** Each action on the fixtures, checked by the fixture's state (not by our own logs).
- **Latency budgets.** Local timings (scene, input, STT) are CI checks. Model-side timings depend on the network, so they
  run nightly on a real machine as p50/p95 trends, with ≥ 30 interleaved runs.
- **Contract tests per CLI version.** The stream-json shape and the flags we rely on (`--effort`, `--setting-sources`,
  `ENABLE_TOOL_SEARCH`) are pinned and tested, so a CLI update can't silently break the brain.
- **Red-team suite.** Pages and documents that try to steer the agent; the gates must hold every time.
- **Golden end-to-end tasks** (opt-in, need a signed-in CLI; run on our own machines, since hosted CI has no screen
  permissions or audio): the YouTube/MKBHD task (with a "no replay data yet" answer when the heat map is empty), settings toggle, file rename, "draw a
  blue circle and write hi in green", a two-lane parallel task, a mid-task correction, background chatter that must be
  ignored. Each runs typed, and spoken from recorded WAVs played at real time. Reported: success, time from end of speech to
  done, model steps, tokens.
- **Replay tests** for saved skills and model-made widgets (Synapse Local's replay pattern).
- **Reviews.** A reviewer agent on every phase's diff; a larger review at phases 2, 5 and 6.

## 7. Decisions I need from you

1. Name: keep "Computer Dive", or something else?
2. Browser: the agent's own Chrome profile that you sign into once (safe default)?
3. Licence: AGPL-3.0 like Synapse Local (lets us reuse its code freely), or something else?
4. ~~Shell commands~~ decided: they run without asking.
