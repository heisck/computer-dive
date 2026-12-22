"""The gate's plumbing: no model needed."""
import dive_gate

SURE = {"me_lo": 0.1, "me_hi": 0.9, "whole_lo": 0.1, "whole_hi": 0.9, "halt_lo": 0.1, "halt_hi": 0.9}


def p(me, whole=0.5, halt=0.0):
    return {"me": me, "whole": whole, "halt": halt}


def test_decides_only_when_sure():
    assert dive_gate.decide(p(0.05), "", SURE) == "room"
    assert dive_gate.decide(p(0.5, 0.99), "", SURE) is None
    assert dive_gate.decide(p(0.95, 0.99), "", SURE) == "you"
    assert dive_gate.decide(p(0.95, 0.05), "", SURE) == "more"
    assert dive_gate.decide(p(0.95, 0.99, 0.95), "playing music", SURE) == "stop"
    assert dive_gate.decide(p(0.95, 0.99, 0.5), "playing music", SURE) is None
    assert dive_gate.decide(p(0.95, 0.99, 0.95), "nothing", SURE) == "you"      # nothing to halt
    assert dive_gate.decide(p(0.05), 'nothing\nTheir rule: only what begins with "hey"', SURE) is None


def test_a_model_answers_nothing_until_it_is_cleared():
    gate = object.__new__(dive_gate.Gate)
    gate.meta, gate._judge = {"thresholds": SURE}, lambda a, b: (0.05, 0.5, 0.0)
    assert gate.sure("that is nice") is None
    gate.meta["answers"] = ["room"]
    assert gate.sure("that is nice") == "room"


def test_a_model_not_cleared_stays_unloaded(monkeypatch, capsys, tmp_path):
    (tmp_path / "gate.json").write_text('{"answers": []}')
    monkeypatch.setattr(dive_gate, "MODEL_DIR", tmp_path)
    monkeypatch.delenv("DIVE_GATE", raising=False)
    assert dive_gate.load() is None
    err = capsys.readouterr().err
    assert "not cleared" in err and err.count("\n") == 1


def test_missing_model_is_one_line_and_no_gate(monkeypatch, capsys, tmp_path):
    monkeypatch.setattr(dive_gate, "MODEL_DIR", tmp_path)
    monkeypatch.delenv("DIVE_GATE", raising=False)
    assert dive_gate.load() is None
    err = capsys.readouterr().err
    assert err.startswith("dive-gate: off") and err.count("\n") == 1
