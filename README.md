# Computer Dive

A free, open-source voice computer-use agent for Windows, macOS and Linux that acts while you talk, on your own AI CLI.
Early build: Linux with GNOME on Wayland works; Windows and macOS are planned.

## Install

Needs GNOME 51 on Wayland, Chrome or Chromium, and an AI (see below).

```sh
curl -fsSL https://raw.githubusercontent.com/heisck/computer-dive/main/install.sh | sh
```

It goes into `~/.local/lib/computer-dive` for you alone, checks the download against its checksum, sets up speech (about 1.1 GB, 1.2 GB more without a graphics chip, and 140 MB for its own voice; all of it runs on this computer), and adds
an icon, the GNOME extension and the shortcut **Super+Alt+D**. Missing system packages are named before `sudo` asks for them. Log out and in once afterwards.
Run it again to update; `sh -s -- --no-voice`, `--no-shortcut`, `--no-extension` leave parts out, `--uninstall` takes it all away but what it learned.

```sh
dive open                                 # in the background, as the icon and the shortcut do it; `dive quit` ends it
dive run                                  # in the terminal: --no-voice to type only, --provider and --model to pick the AI, --careful to be asked first
dive say "open youtube and play something calm"
```

From a checkout (needs [Rust](https://rustup.rs)): `./install.sh --source`, or without installing `cd core && cargo build --release`, then
`core/target/release/dive run` with the speech setup in [voice/README.md](voice/README.md).

Its voice is NeuTTS Mini 1 by Neuphonic, under the [NeuTTS Open License 1.1](https://huggingface.co/heisck/computer-dive-voice/blob/main/LICENSE): free, but not for
commercial use from a million US dollars of yearly revenue on.

## Pick the AI

`dive models` lists what is installed and signed in, and marks what will be used. With nothing set it is the first of:

| `provider` | Uses | Default model, effort | Listener (low effort) |
|---|---|---|---|
| `claude` | Claude Code (`claude auth login`) | `claude-sonnet-5-6`, low (the quickest; `--effort high` thinks longer) | `sonnet` |
| `codex` | ChatGPT through Codex (`codex login`) | `gpt-6.1-terra`, high; else the account's default | Claude's `sonnet` if you are signed in there, else `gpt-6-luna` |
| `gemini` | Antigravity (`agy`) | `gemini-helium`, high | `gemini-helium` |
| `openai` | any OpenAI-compatible server: Ollama, LM Studio, llama.cpp, vLLM, or a hosted one | the server's only model, else say which | the same model |

The GNOME extension's settings (Extensions app, Computer Dive) choose the same: "Default", or provider, model and thinking for each of the four jobs.

Or set it with `--provider --model --effort --url`, with `DIVE_PROVIDER`, `DIVE_MODEL`, `DIVE_EFFORT`, or in
`~/.config/computer-dive/settings.json` (in that order; every field is optional):

```json
{"brain": {"provider": "openai", "url": "http://localhost:11434/v1", "model": "qwen3:14b", "key_env": "NAME_OF_ENV_VAR"},
 "listener": {"provider": "claude"}}
```

Two more roles may be set the same way, `"lookout"` and `"coach"` (below); `"browser": {"profile": "Default"}` picks which profile of your own
browser sites open in (`"use": "own"`: in the agent's separate one instead), and `"learning": false` turns learning off.

`key_env` names the environment variable that holds a server's key; the key itself is never written anywhere. A server
needs a model that calls tools, and one that sees pictures for `picture()`. `url` defaults to Ollama's.

The GNOME extension is for moving windows by voice, Esc to stop it, clicks that leave your mouse pointer alone (you can go on using it meanwhile), and no "screen sharing" button in the top bar.

It does what you ask without asking back, terminal commands included. Esc, the stop button or telling it to leave it, in any words, stops it. It clicks
with a cursor of its own and leaves yours alone; while you hold a button down it waits. A longer job shows what it is after in two or three words under the bead. Talk that isn't meant for it doesn't stop it.

Each session is logged in `~/.local/state/computer-dive/sessions/` (readable only by you, the last 20): what was heard, also from other people in the
room, how it was judged, what the model thought and did, and what was shown. Of screens only the first line is kept, pictures never.
How long each step took, what failed and what the models read and wrote is added up beside it in `sums/`, which is kept for good and holds only numbers and the names of steps.
`scripts/session.py` shows the last one with its sums; `DIVE_LOG=off` keeps none, `DIVE_LOG=full` keeps whole screens too.

Your voice itself isn't recorded. `"keep_audio": true` in `settings.json` keeps what the microphone heard as talk in `~/.local/state/computer-dive/audio/`, with
what was understood beside it (readable only by you, 500 MB at most, the oldest go first; never sent anywhere), to find out why you are misheard.

You can set how it listens and what it does at a sound, just by saying so:

- "From now on only listen when I say number one first", and later "number one, listen to everything again". Kept over restarts; "stop" always works.
- "Whenever I snap my fingers, press send." Finger snaps, claps, knocks and doorbells are told apart on this computer, and the action
  runs without asking the AI. Nothing listens for sounds until you ask for one.

- `core/` the hub (Rust) · `voice/` speech · `ui/` the bead, its cursor, ink and widgets · `shell-extension/` GNOME windows and the stop key · `eyes/` screen frames
- `install.sh`, `scripts/package.sh` what gets installed; a tag `v…` builds it for x86_64 and aarch64 (`.github/workflows/release.yml`)
- `scripts/headless.sh <command>` runs anything in a private invisible desktop; `tests/*.py` are run through it
- `scripts/suite.sh` runs the tests three at a time (`ai` for those that use your subscription); `scripts/timeline.py LOG` shows where a run's time went
- `tests/speed.py` times a real model in Firefox or Chrome as you would use them; `chain.py`, `browsers.py` and `scale.py` check the same without a model
- `tests/noise.py` plays a long job while people talk around it; its session log goes to `tests/logs/`
- `tests/hops.py` times jobs that go through pages, tabs, small windows and apps, beside a practised person
- [docs/PROTOCOL.md](docs/PROTOCOL.md) — how the parts talk to each other

- [docs/PLAN.md](docs/PLAN.md) — what we're building, how the parts fit, phases, how it's verified
- [docs/WORK.md](docs/WORK.md) — what was wrong, why, and what was done about it
- [docs/MEASUREMENTS.md](docs/MEASUREMENTS.md) — everything that was measured, newest last
- [docs/EXPERIMENTS.md](docs/EXPERIMENTS.md) — what's left to test, with pass bars, and what was answered
- [docs/research/gemini-research.md](docs/research/gemini-research.md) — outside research (Sky/Skydive, OS APIs, speed tricks, Phonon)
- `bench/` — the scripts behind every number (`bun bench/cli-latency.mjs sonnet 4`, `python3 bench/atspi-dump.py`, …)
- `stt/` — what hearing and speaking run in (`stt/.venv` and the voice model, not committed)

## How it learns

It keeps what it learns in `~/.local/share/computer-dive/`, apart from any AI's own memory:

- `learned.json`: programs of its own that worked, with the app and the ways to ask for them, and notes on how apps and sites work. Only what fits a request
  is told with it. Words that ask for exactly one kept program run it at once, with no model, unless it sends, deletes, pays or closes something.
  Each program is timed; a new version that fails at once or is slower gives way to the one before.
- `preferences.md`: what you want done your way, a line each. Read when it starts; change or delete lines as you like.

The model you talk to doesn't look back on itself. A small, cheap one (the *lookout*) reads a few lines after each step of a longer job and says only whether it is
getting anywhere; a job of one step nobody watches. When it calls, a stronger one (the *coach*) is asked once: it says what is wrong and what to try instead,
looking it up on the web if need be, and saves what worked while the job is still going on. Every ten jobs the coach also goes over how the work has been going,
with the times, and rewrites its own working habits. Private things (addresses, numbers, keys, texts typed once) are refused by the code that saves.

## JavaScript tooling

Everything runs on [Bun](https://bun.com) 1.5.0 (`packageManager` in `package.json`); there is no build step.

- `bun install` — dependencies (`bun.lock`)
- `bun run test` — the web page tests (needs Playwright's Chromium: `bunx playwright-core install chromium`). Not `bun test`, which
  finds no `bun:test` cases here.
- `bun run lint` — Bun's linter; settings in `bunfig.toml`
- `bun run typecheck` — Bun's type checker over the plain JavaScript through JSDoc; `tsconfig.json` and `types/`. GNOME's
  APIs are typed as `any`, and implicit `any` is allowed.
- `bun run check` — all three in parallel
