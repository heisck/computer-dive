# Computer Dive

A free, open-source voice computer-use agent for Windows, macOS and Linux that acts while you talk, on your own AI CLI.
Planning stage.

- [docs/PLAN.md](docs/PLAN.md) — what we're building, architecture, phases, how it's verified, open decisions
- [docs/MEASUREMENTS.md](docs/MEASUREMENTS.md) — measured bottlenecks on the dev machine
- [docs/EXPERIMENTS.md](docs/EXPERIMENTS.md) — what's left to test, with pass bars
- [docs/research/gemini-research.md](docs/research/gemini-research.md) — outside research (Sky/Skydive, OS APIs, speed tricks, Phonon)
- `bench/` — the scripts behind every number (`node bench/cli-latency.mjs sonnet 4`, `python3 bench/atspi-dump.py`, …)
- `stt/` — local Phonon-2.5 runtime for the speech benches (`stt/.venv`, not committed)
