import wave

import numpy as np
import pytest

import dive_keep
from dive_keep import SR, Keep


def test_only_the_user_can_read_it_and_the_oldest_go(tmp_path):
    keep = Keep(tmp_path / "audio", cap=70_000)
    for i in range(4):
        keep.save(np.full(SR, 0.5, np.float32), f"words {i}")          # 32 kB each
    files = sorted(keep.folder.iterdir())
    assert sum(f.stat().st_size for f in files) <= 70_000
    assert files[-2].read_text() == "words 3" and len([f for f in files if f.suffix == ".wav"]) == 2
    assert keep.folder.stat().st_mode & 0o777 == 0o700
    assert all(f.stat().st_mode & 0o777 == 0o600 for f in files)
    with wave.open(str(files[-1])) as w:
        assert (w.getframerate(), w.getnframes()) == (SR, SR)


@pytest.mark.parametrize("text, on", [(None, False), ("{}", False), ('{"keep_audio": "yes"}', False), ("[1", False), ("[]", False),
                                      ('{"keep_audio": true}', True)])
def test_off_unless_asked_for(tmp_path, monkeypatch, text, on):
    monkeypatch.setenv("XDG_CONFIG_HOME", str(tmp_path))
    if text is not None:
        (tmp_path / "computer-dive").mkdir()
        (tmp_path / "computer-dive/settings.json").write_text(text)
    assert dive_keep.wanted() is on


def test_a_folder_that_cannot_be_written_is_no_error(tmp_path, capsys):
    (tmp_path / "file").write_text("")
    Keep(tmp_path / "file" / "audio").save(np.zeros(10, np.float32), "x")
    assert "not kept" in capsys.readouterr().err
