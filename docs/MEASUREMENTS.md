# Measurements (phase 0)

Measured 2026-12-19 on the dev machine: Fedora 45, GNOME Shell 51.2 on Wayland, Intel i5 Raptor Lake (12 threads, Iris Xe),
15 GB RAM, network from Ghana (Cloudflare edge: Lagos, `colo=LOS`). Every number below came from a script in `bench/`; rerun
it to check. Single runs unless stated, so treat ±20% as noise.

## 1. The model (Claude Code CLI 2.1.353, warm stream-json worker, `--effort low`, fake MCP tools)

`node bench/cli-latency.mjs <haiku|sonnet|opus> 4`. Times are from writing the user message to stdin.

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

## 2. Talking while it works (`node bench/midturn.mjs haiku`)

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

### Browser (Chromium via CDP, 1280×800, `node bench/browser-bench.mjs`, YouTube channel page)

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

## Not measured yet

Real-voice WER and latency; 8 vs 4 STT threads; macOS and Windows anything; Codex / Gemini / Antigravity CLI step times;
local small routing models; Mutter ScreenCast capture time; overlay window behaviour on GNOME Wayland; VPN/WARP A/B.
These are in [EXPERIMENTS.md](EXPERIMENTS.md).
