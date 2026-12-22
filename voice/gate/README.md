# The local gate

A small classifier meant to answer for the cloud listener on plain room talk: is this said to the assistant (`me`), is
it already a whole instruction (`whole`), does it mean halt (`halt`). Model in `model/`: ELECTRA-small (Apache-2.0),
14 MB int8 ONNX, about 4 ms a sentence on 2 threads.

**It did not pass, and is off.** It ships only if "gate when sure, Sonnet listener for the rest" is no worse than Sonnet
alone on `heldout.jsonl` (100 hand-written sentences). Sonnet: 0 of 60 real requests dropped, 0 of 40 room/video
sentences passed. Chain: 1 of 60 dropped ("no go back to what you had before this", called room talk), 0 of 40 passed,
30 of 40 room/video sentences answered locally. So `model/gate.json` has `"answers": []`; `DIVE_GATE=1` loads it anyway.

```sh
stt/.venv/bin/python tests/gate.py -v                        # test scenarios and tests/ear.py CASES; latency
stt/.venv/bin/python -I voice/gate/compare.py gate           # then `compare.py report -v`: held-out, chains
stt/.venv/bin/python voice/gate/make_data.py --rows DIR      # training rows from data.jsonl (byte-identical)
```

Training, on a GPU (`train.py DIR …`, `public.py DIR`), as the model in `model/` was made:

```sh
python public.py DIR
python train.py DIR train minilm --lr 1.5e-4
python train.py DIR train minilm --public --public-weight 0.6 --epochs 2 --lr 1.2e-4
python train.py DIR mine minilm-s0-pub0.6                    # marks the hard rows
python train.py DIR train electra --public --public-weight 0.25 --lr 1.5e-4
python train.py DIR export electra-s0-pub0.25 ../model
```

"Sure" thresholds come from `dev.jsonl` alone: one logit beyond its worst example. 100 sentences are too few for that:
the same recipe with two other seeds answered 0 of 40 room sentences on dev instead of 22. Before another attempt: a
few hundred real dev sentences, more halts said over playing sound, and new held-out sentences (these have been seen).
Tried without gain: an 8B teacher (Qwen3-8B, `teacher.py`, agreed with the labels about half the time on `me`), and
DeBERTa, DistilBERT, MiniLM-L12.

Data: `data.jsonl` is generated (Claude Sonnet 5.6, no real speech). `public.py` adds, with attribution:
[AMI](https://huggingface.co/datasets/edinburghcstr/ami) (CC-BY-4.0),
[People's Speech](https://huggingface.co/datasets/MLCommons/peoples_speech) (CC-BY / CC0),
[YouTube-Commons](https://huggingface.co/datasets/PleIAs/YouTube-Commons) (CC-BY-4.0),
[MASSIVE](https://huggingface.co/datasets/AmazonScience/massive) (CC-BY-4.0),
[CLINC150](https://huggingface.co/datasets/clinc/clinc_oos) (CC-BY-3.0),
[turns-2k](https://huggingface.co/datasets/latishab/turns-2k) (Apache-2.0).
