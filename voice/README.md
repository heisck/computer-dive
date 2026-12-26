# dive-voice

Microphone → Silero VAD → Parakeet (streaming by decoding the last seconds again and again, all of it once more in a pause) → clauses,
sent to the core as in [docs/PROTOCOL.md](../docs/PROTOCOL.md).

## Run

The core starts it as `stt/.venv/bin/python voice/dive_voice.py` with `DIVE_SOCK` and `DIVE_TOKEN` set.

```sh
stt/.venv/bin/python voice/dive_voice.py                               # live mic, JSON lines on stdout
stt/.venv/bin/python voice/dive_voice.py --wav clip.wav                # replay at real time
stt/.venv/bin/python voice/dive_voice.py --wav clip.wav --wav-fast     # no pacing, text only
```

Needs `parec` (or `pw-record`), the venv in `requirements.txt`, and models it fetches on the first start: parakeet-unified-en-0.6b
(NVIDIA Open Model License, 731 MB, checked against its SHA-256) into `~/.cache/computer-dive/stt/`, Silero into `~/.cache/computer-dive/vad/`.
Parakeet runs on the graphics chip through transcribe.cpp (Vulkan). Without one, or where it takes over 1.2 s for 4 s of audio, Phonon-2.5 on
the processor is quicker; it needs `requirements-cpu.txt` too, which `install.sh` sees to.
Environment: `DIVE_STT_MODEL` (a `.gguf` file, or `phonon-2.5-en`), `DIVE_STT_THREADS` (default: half the logical CPUs, at most 6), `DIVE_VAD_MODEL`,
`DIVE_GATE=1` (load the local gate), `DIVE_GATE_DIR`.

`ready` is sent once the model is warm (about 3 s with cached weights on the reference machine; the first run on a new
machine compiles the runtime for about a minute), and again after each reconnect.

## What the messages mean here

- `partial` goes out after every decode. `stable` is the prefix of `text` that two decodes agree on; what of it was sent as a
  clause is put right, if need be, by `whole` on the final clause. Neither carries the
  punctuation the model guesses; it is used only to split.
- `clause.end_ms` is on the utterance's own clock (0 = speech onset, as `audio_ms`). `lag_ms` is measured from the
  model's word end, or the VAD's end of voice for a final clause; model word ends run early, so it is not the same as
  the benchmark's lag, which uses the clip's loudness.
- An utterance that ends with nothing left to send has no `final: true` clause; `vad {speaking:false}` marks the end.
- Messages produced while the core is unreachable are dropped, not queued: a late clause must not act.
- **Local gate: off**, because the model did not pass ([gate/README.md](gate/README.md), which also lists the public
  data used). With `DIVE_GATE=1`, every `partial` and `clause` carries `gate: {me, whole, halt, sure}` (said to the
  assistant, already a whole instruction, means "halt"; `sure` stays null while `gate.json` clears no answers), a
  sentence the gate is sure is unfinished
  waits 0.9 s of silence.
- `sounds {want:[…]}` asks for finger snaps, claps, knocks or doorbells; each one heard goes out as `sound`. Only a sound
  that begins suddenly is judged, 0.27 s (snap) or 0.43 s (the rest) after it began, in about 2 ms. With none asked for,
  nothing is loaded.
- `hotwords`: the core's words come first (21 at most are kept), then `Stop, Wait, YouTube, Gmail`.
- `mic off` stops the recorder process. `duck on` raises the speech threshold (0.5 → 0.85, and longer onset).

## Speaking

`dive_speak.py` is a process of its own, which the core starts when an answer is to be said aloud. NeuTTS Mini 1 by Neuphonic makes the sound
(`speak_models.py`; 138 MB in `stt/speak` with the cleaner below, [measured](../docs/MEASUREMENTS.md)). Its licence, the NeuTTS Open License 1.1, lets everyone use it and pass it
on with the licence text, except companies with a million dollars of yearly revenue or more in their business. They come from
[a copy of Neuphonic's files](https://huggingface.co/heisck/computer-dive-voice) that needs no account; `DIVE_SPEAK_FROM` names another address that has them. Its
usage reports are switched off.

```sh
stt/.venv/bin/python voice/dive_speak.py --fetch                        # gets the model
stt/.venv/bin/python voice/dive_speak.py --wav out.wav "Some words."    # into a file, with the times it took; --voice NAME
```

The user's own voice is `voices/mine.wav` (what they read) and `voices/mine.mtv` (what the model made of it) in `~/.local/share/computer-dive`, readable by
them only. Before it is learnt, the noise behind them is taken out of the recording (`dive_clean.py`: DPDFNet-2 at 48 kHz by Ceva, Apache 2.0, 10 MB,
fetched with the voice; [measured](../docs/MEASUREMENTS.md)). It is recorded at
48 kHz for that and cleaned while it is read, so only the last steps are left at the end. Where the noise is about as loud as the voice, they are asked to read again somewhere quiet.
Only the recording for a voice is cleaned, never what is heard while Dive is used. A voice learnt before this is cleaned once, at the next start, and the
recording it was made from stays as `mine.before.wav`. "Delete my voice" in the panel removes all of it.

## Files

| File | Holds |
|---|---|
| `dive_text.py` | commit rule, clause splitter, end-of-utterance rules (pure Python) |
| `dive_session.py` | streaming state machine: VAD, decode window, messages |
| `dive_stt.py` | the recognisers (Parakeet, Phonon), which one is taken, and Silero |
| `dive_names.py` | names heard as other words: "wiki PDA" is Wikipedia, "T three code" T3 Code |
| `dive_link.py` | socket or stdout |
| `dive_keep.py` | keeps what was said, where `"keep_audio": true` asks for it |
| `dive_sounds.py`, `sounds/` | snaps, claps, knocks, doorbells: `model.onnx`, its data, training and measurement |
| `dive_gate.py`, `gate/` | the local gate (off): model, training, measurements |
| `dive_voice.py` | capture, replay, command line |
| `dive_speak.py` | answers said aloud, and the recording of one's own voice |
| `speak_text.py` | what of an answer is said, and in which pieces (pure Python) |
| `speak_models.py` | the model that speaks |
| `dive_clean.py` | the noise taken out of a recording before a voice is learnt from it |
| `bench.py` | latency, clause and WER benchmark |

## Test

```sh
stt/.venv/bin/python -m pytest -q voice/tests                 # no model needed
scripts/headless.sh python3 tests/clone_panel.py              # one's own voice, from Record to the learnt voice (from the root)
uv venv /tmp/tts && uv pip install --python /tmp/tts/bin/python piper-tts
/tmp/tts/bin/python voice/tests/make_clips.py                  # voice: en_US-libritts_r-medium (CC BY 4.0)
stt/.venv/bin/python voice/bench.py -v                         # real time, about 3 minutes
stt/.venv/bin/python voice/bench.py --sim -v                   # virtual clock: repeatable on a busy machine
stt/.venv/bin/python voice/bench.py --fast -v                  # text results only
stt/.venv/bin/python voice/bench.py --pause 0.3 --pause 0.6    # pauses mid-clause: how often they cut the utterance
scripts/headless.sh python3 tests/snap.py                      # a recorded snap, to a button (from the repository's root)
stt/.venv/bin/python voice/sounds/evaluate.py CLIPS [LONG.wav] # the sound model, on FSD50K `eval` clips; see make_data.py
stt/.venv/bin/python tests/gate.py                             # the gate: accuracy and latency
```

The clips are ignored by git (`clips/` in `.gitignore`); generate them first.
