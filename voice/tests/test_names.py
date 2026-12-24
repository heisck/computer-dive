import pytest

from dive_names import Names, installed
from dive_text import words_from_text

NAMES = Names(["T3 Code", "GeoGuessr", "NeuPhonic", "Files", "Text Editor", "Contacts"])


def fixed(text):
    return " ".join(w.text + w.punct for w in NAMES.fix(words_from_text(text)))


@pytest.mark.parametrize("heard, meant", [
    ("Open the wiki PDA page about Kumasi.", "Open the Wikipedia page about Kumasi."), ("the wiki Pedia, please", "the Wikipedia, please"),
    ("Go back to T three code.", "Go back to T3 Code."), ("go to the T 3 code window", "go to the T3 Code window"), ("Open your tube and wait", "Open YouTube and wait"),
    ("Pop in Geo Gessa and start", "Pop in GeoGuessr and start"), ("the new phonic tab", "the NeuPhonic tab"), ("open git hub", "open GitHub"), ("Whats app Kofi", "WhatsApp Kofi")])
def test_misheard_names(heard, meant):
    assert fixed(heard) == meant


@pytest.mark.parametrize("text", [
    "Hey, what's up", "I want you to be there", "discard the changes", "send the contracts", "you too", "get up and go", "open the files", "open the text editor", "Open YouTube",
    "three coats of paint", "it is new. Phonic is a word", "the wiki", "a wide spot if I may", "to talk", "I linked in the page", "power points in the wall"])
def test_ordinary_words_stay(text):
    assert fixed(text) == text


def test_times_and_punctuation_stay():
    words = NAMES.fix(words_from_text("open T three code, then wait"))
    assert [(w.text, w.punct) for w in words[1:3]] == [("T3", ""), ("Code", ",")]
    assert words[0].end < words[1].start < words[2].start < words[2].end < words[3].start


def test_installed_programs(tmp_path, monkeypatch):
    apps = tmp_path / "applications"
    apps.mkdir()
    (apps / "a.desktop").write_text("[Desktop Entry]\nName=Gear Lever\n[Desktop Action x]\nName=Other\n")
    (apps / "b.desktop").write_text("[Desktop Entry]\nName=Hidden\nNoDisplay=true\n")
    monkeypatch.setenv("XDG_DATA_HOME", str(tmp_path))
    monkeypatch.setenv("XDG_DATA_DIRS", str(tmp_path / "none"))
    names = installed()
    assert "Gear Lever" in names and not {"Other", "Hidden"} & set(names)
