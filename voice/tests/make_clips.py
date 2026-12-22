#!/usr/bin/env python3
"""Generates the test command clips (16 kHz mono WAV) and manifest.json with piper TTS.

Run with any Python that has `piper-tts` and numpy (kept out of the STT venv):
    uv venv /tmp/tts && uv pip install --python /tmp/tts/bin/python piper-tts
    /tmp/tts/bin/python voice/tests/make_clips.py
Voice: en_US-libritts_r-medium from huggingface.co/rhasspy/piper-voices (CC BY 4.0), expected in
~/.cache/computer-dive/piper/. Output is deterministic apart from piper's own sampling noise (set to 0 here).
"""
import json
from pathlib import Path

import numpy as np
from piper import PiperVoice, SynthesisConfig

SR = 16000
HERE = Path(__file__).resolve().parent
OUT = HERE / "clips"
VOICE = Path.home() / ".cache/computer-dive/piper/en_US-libritts_r-medium.onnx"

# name, speaker, segments (str = speech, float = silence seconds), reference text, expected clauses, extra
CLIPS = [
    ("open", 3, ["Open YouTube."], "open youtube", ["open youtube"], {}),
    ("youtube", 3, ["Open YouTube and go to M K B H D's channel, then play the latest video."],
     "open youtube and go to mkbhd's channel then play the latest video",
     ["open youtube", "go to mkbhd's channel", "play the latest video"], {}),
    ("cats", 14, ["Search for cats and dogs."], "search for cats and dogs", ["search for cats and dogs"], {}),
    ("hello", 14, ["Write hello and goodbye."], "write hello and goodbye", ["write hello and goodbye"], {}),
    ("salt", 92, ["Add salt and pepper to the shopping list."],
     "add salt and pepper to the shopping list", ["add salt and pepper to the shopping list"], {}),
    ("darkmode", 92, ["Open the settings, and then turn on dark mode."],
     "open the settings and then turn on dark mode", ["open the settings", "turn on dark mode"], {}),
    ("tabs", 3, ["Close this tab and open a new one."], "close this tab and open a new one",
     ["close this tab", "open a new one"], {}),
    ("correction", 14, ["Play the second video.", 0.6, "No, the other one."],
     "play the second video no the other one", ["play the second video", "no the other one"], {}),
    ("stop", 3, ["Stop."], "stop", ["stop"], {}),
    ("wait", 92, ["Wait."], "wait", ["wait"], {}),
    ("goback", 14, ["Scroll down a little bit.", 0.5, "Wait, go back up."],
     "scroll down a little bit wait go back up", ["scroll down a little bit", "wait", "go back up"], {}),
    ("hanging", 3, ["Open the", 0.9, "downloads folder."], "open the downloads folder",
     ["open the downloads folder"], {}),
    ("gmail", 92, ["Open Gmail, find the email from Sarah, and reply that I will be there at five."],
     "open gmail find the email from sarah and reply that i will be there at five",
     ["open gmail", "find the email from sarah", "reply that i will be there at five"], {}),
    ("draw", 3, ["Draw a blue circle and write hi in green."], "draw a blue circle and write hi in green",
     ["draw a blue circle", "write hi in green"], {}),
    ("weather", 14, ["Go to Google and search for the weather in London. After that, take a screenshot."],
     "go to google and search for the weather in london after that take a screenshot",
     ["go to google", "search for the weather in london", "take a screenshot"], {}),
    ("folder", 92, ["Open the file manager and create a new folder called reports,", 0.4,
                    "then move the budget spreadsheet into it and rename it to final budget."],
     "open the file manager and create a new folder called reports then move the budget spreadsheet into it "
     "and rename it to final budget",
     ["open the file manager", "create a new folder called reports",
      "move the budget spreadsheet into it", "rename it to final budget"], {}),
    ("noisy", 3, ["Turn the volume down and pause the music."], "turn the volume down and pause the music",
     ["turn the volume down", "pause the music"], {"snr_db": 12}),
    ("pause", 14, ["Pause."], "pause", ["pause"], {}),
    ("noise_only", 3, [3.0], "", [], {"snr_db": 0}),
]


def speak(voice, speaker, text):
    cfg = SynthesisConfig(speaker_id=speaker, noise_scale=0.0, noise_w_scale=0.0, length_scale=1.0)
    audio = np.concatenate([c.audio_float_array for c in voice.synthesize(text, syn_config=cfg)])
    sr = voice.config.sample_rate
    # band-limited resample to 16 kHz (FFT method; clips are short)
    n = int(round(len(audio) * SR / sr))
    spec = np.fft.rfft(audio)[: n // 2 + 1]
    return (np.fft.irfft(spec, n) * n / len(audio)).astype(np.float32)


def noise(n, rng):
    """Pink-ish noise with a slow hum, unit RMS: a fan/room stand-in."""
    spec = np.fft.rfft(rng.standard_normal(n))
    spec /= np.sqrt(np.arange(1, len(spec) + 1))
    x = np.fft.irfft(spec, n)
    x += 0.3 * np.std(x) * np.sin(2 * np.pi * 100 * np.arange(n) / SR)
    return (x / np.std(x)).astype(np.float32)


def main():
    import wave
    OUT.mkdir(exist_ok=True)
    voice = PiperVoice.load(VOICE)
    rng = np.random.default_rng(0)
    manifest = []
    for name, speaker, segments, ref, clauses, extra in CLIPS:
        parts = [np.zeros(int(0.5 * SR), np.float32)]
        for seg in segments:
            if isinstance(seg, str):
                parts.append(speak(voice, speaker, seg))
            else:
                parts.append(np.zeros(int(seg * SR), np.float32))
        parts.append(np.zeros(int(2.0 * SR), np.float32))
        audio = np.concatenate(parts)
        audio *= 0.6 / max(np.max(np.abs(audio)), 0.6)
        if "snr_db" in extra:
            level = np.sqrt(np.mean(audio[np.abs(audio) > 0.01] ** 2)) if ref else 0.05
            audio = audio + noise(len(audio), rng) * level * 10 ** (-extra["snr_db"] / 20)
        pcm = (np.clip(audio, -1, 1) * 32767).astype("<i2")
        with wave.open(str(OUT / f"{name}.wav"), "wb") as w:
            w.setnchannels(1); w.setsampwidth(2); w.setframerate(SR); w.writeframes(pcm.tobytes())
        manifest.append({"name": name, "text": ref, "clauses": clauses, "seconds": round(len(pcm) / SR, 2)})
    (OUT / "manifest.json").write_text(json.dumps(manifest, indent=1) + "\n")
    print(f"{len(manifest)} clips, {sum(m['seconds'] for m in manifest):.0f} s audio -> {OUT}")


if __name__ == "__main__":
    main()
