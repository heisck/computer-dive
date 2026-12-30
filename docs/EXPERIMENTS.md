# Experiments still to run

Each one has a pass bar. A result goes into [MEASUREMENTS.md](MEASUREMENTS.md) with the script that produced it, and the
decision it changes goes into [PLAN.md](PLAN.md). Ordered by how much the answer changes the design.

| # | Question | How | Pass bar / decision |
|---|---|---|---|
| E0 | Real model-step cost | `cli-latency.mjs` with the real tool schema (8–10 tools), 1–3k-token scene results, `act` calls of 100–400 tokens, MCP calls that really take time; 30 interleaved runs per model; report p50/p95, `duration_api_ms`, thinking. | Replaces the 3-sample floor in MEASUREMENTS §1; decides the default model. |
| E1 | Which agent layout finishes the YouTube task soonest after the user stops talking? | Replay one recorded real-voice WAV of the task at real time through the full pipeline, ≥ 30 paired, interleaved runs per layout (after lanes exist): (a) one lead worker, clause by clause; (b) lead + 1 spare worker for independent clauses; (c) small model listens and forwards to big model; (d) big model plans, Haiku executes; (e) two executors in parallel lanes. Same model per run. | Pick the fastest layout whose task success ≥ 9/10. Expected from §1: (c) and (d) lose, because every hand-off adds a ~0.8 s model step. |
| E4 | Addressee filter: can we ignore background talk without the big model? | Labelled set of 300 utterances (commands, chat to other people, self-talk, corrections). No mature open addressee model exists (research §4.6), so compare rules, an embedding model (MiniLM/bge-small ONNX), Neutrino-0.6B-Chat (fermion), Qwen3.5-0.8B, and the lead model with a "reply nothing" rule. | ≥ 97% of commands kept and ≤ 1 false action per hour of real room audio (TV, calls, people talking), ≤ 60 ms on CPU. If none pass, the lead model decides and stays silent. |
| E5 | Skill cache: can a repeated task run with no model at all? | Record a successful run as a parameterised skill (names + roles, not pixels); replay on the next request that matches. | Replay ≤ 150 ms to first action; every replay checks postconditions and hands back to the model on any mismatch, so a wrong action never goes unnoticed. |
| E6 | Speculative start: prefetch while the user is still mid-sentence | When partial STT names a site/app, preconnect / pre-open it in a background tab. Measure time saved and wasted work. | Keep if it saves ≥ 300 ms and never does anything irreversible. |
| E7 | Screen deltas vs full description each step | Send only what changed since the model's last look. | Keep if tokens per step drop ≥ 50% with no drop in success. |
| E8 | AT-SPI / UIA / AX speed | First a Rust bulk read (`org.a11y.atspi.Cache`, active window only) as baseline; then an event-driven cache only if needed. Include Electron/Chromium apps. | Describe ≤ 50 ms on a busy desktop (today's Python per-node walk: 551–785 ms); cache never stale > 100 ms; idle CPU < 1%. |
| E10 | Codex app-server, Gemini CLI, Antigravity step times | Port `bench/cli-latency.mjs` to each CLI. | Ranks which CLI to recommend first; all must stay supported. |
| E16 | End of turn | Smart Turn v3 (8 MB ONNX, 12.6 ms published CPU time) vs fixed silence timeout, on the E13 recordings. | Clause sent ≥ 200 ms sooner with ≤ 5% cut-offs mid-thought. |
| E18 | Context growth | Time to first token at 5k / 20k / 50k tokens of context, and after a 5-minute idle (cache expired). | Sets the session-rotation point. |
| E19 | Usage per hour | One hour of realistic use incl. background talk; tokens and requests per CLI. | Must fit a normal subscription; sets pool size and filter strictness. |
| E20 | General screen describer | The real describer on ~10 sites (Gmail, Docs, a shop, a map, a React app) and 5 desktop apps. | Tokens per look, and the model finds its target ≥ 95% without a screenshot. |
| E15 | Effort setting | low vs medium per model on the golden tasks. | Default to the lowest effort that keeps success ≥ 9/10. |
| E21 | Our own hearing model, second try (the first, a fine-tuned text model, dropped 1 of 60 real requests: `voice/gate/README.md`) | Real speech first: a few hundred sentences recorded with consent and kept on this computer, half for training, half never seen. Then on one test: (a) today's text gate with more data, (b) text + tone of voice + what was said before, (c) small sound model from scratch, (d) a looped (shared-layer) transformer of the same size. [SAS](https://arxiv.org/html/2604.08412) found the talk before it matters most, and still missed 17% of requests from sound alone after 600 hours of recordings. | No real request dropped in at least 300, and at least half of the room talk answered here; otherwise Sonnet stays. |
| E22 | Bigger model for snaps, claps, knocks and doorbells | Trained on Colab (`small.onnx`), never fetched. Compare with `voice/sounds/model.onnx`: `voice/sounds/evaluate.py ~/.cache/computer-dive/sounds/clips/eval ~/.cache/computer-dive/sounds/stream.wav`. | Clearly more snaps than 40 of 48 at no more than 11 of 539 false. |
| E23 | Speech that reads only what is new | Today the last seconds are decoded again for every new word (0.89 s from the last word to the words passed on, median in the user's logs). A recogniser that keeps its state between pieces, against ours, on the same clips as MEASUREMENTS 24 and in the same rounds. This is what was left of E13. | At least 200 ms sooner at the median, with no more wrong words in any of the nine conditions. |

## Answered
| # | Question | Answer |
|---|---|---|
| E2, E3 | One batch instead of single actions; starting on part of the call | Both went further: the model writes a program that runs statement by statement while it is written (MEASUREMENTS 9). |
| E9 | Network route | Nothing to gain: 32 ms to the entry point on 29 December (88 on the 24th). Not built; the time is in every session's log (MEASUREMENTS 30). |
| E11 | Overlay on GNOME Wayland | Override-redirect X windows for what is drawn, the Shell extension for the glass and the input. |
| E12 | Cursor flight | 70 ms to wherever it acts, and the click waits for it (WORK.md, A5). |
| E13 | Which recogniser | Parakeet unified on the graphics chip, Phonon-2.5 without one (MEASUREMENTS 24). Streaming stays open as E23. |
| E14 | Cost of a picture of the screen | The stream is made anew in 50 to 71 ms when it is needed, and isn't kept running (MEASUREMENTS 27). |
| E17 | A message in the middle of a turn | The CLI gives it to the model at its next step. While the model only thinks it is therefore broken off and asked anew, 21 to 22 ms (MEASUREMENTS 2 and 30). |
