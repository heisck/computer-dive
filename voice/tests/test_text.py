import pytest

from dive_text import (Committer, clause_text, endpoint_silence, find_boundary, is_control, is_hanging, make_word,
                       words_from_text)


def split(sentence):
    words = words_from_text(sentence)
    out, begin = [], 0
    while (cut := find_boundary(words, begin, len(words))) is not None:
        out.append(clause_text(words[begin:cut]))
        begin = cut
    out.append(clause_text(words[begin:]))
    return out


@pytest.mark.parametrize("sentence, clauses", [
    ("Open YouTube and go to MKBHD's channel, then play the latest video.",
     ["Open YouTube", "go to MKBHD's channel", "play the latest video"]),
    ("open YouTube and then search for cats", ["open YouTube", "search for cats"]),
    ("Open YouTube than play the latest video", ["Open YouTube", "play the latest video"]),
    ("Open the settings, and then turn on dark mode.", ["Open the settings", "turn on dark mode"]),
    ("Close this tab and open a new one.", ["Close this tab", "open a new one"]),
    ("Open Gmail, find the email from Sarah, and reply that I will be there.",
     ["Open Gmail", "find the email from Sarah", "reply that I will be there"]),
    ("Search for the weather. After that, take a screenshot.", ["Search for the weather", "take a screenshot"]),
    ("Play the second video. No, the other one.", ["Play the second video", "No the other one"]),
    ("Play the second video, no, the other one.", ["Play the second video", "no the other one"]),
    ("Scroll down a little bit. Wait, go back up.", ["Scroll down a little bit", "Wait", "go back up"]),
    ("Stop. Open the calculator.", ["Stop", "Open the calculator"]),
    ("Type hello world and press enter", ["Type hello world", "press enter"]),
    ("um and then open the calculator", ["open the calculator"]),
])
def test_splits(sentence, clauses):
    assert split(sentence) == clauses


@pytest.mark.parametrize("sentence", [
    "Search for cats and dogs.",
    "Write hello and goodbye.",
    "Add salt and pepper to the shopping list.",
    "copy and paste this",
    "drag and drop the file",
    "go back and forth",
    "No, the other one.",
    "wait for the page to load",
    "pause the music",
    "stop the video",
    "search for why dogs stop barking",
    "Open the downloads folder.",
    "Open the. downloads folder",
    "find the song rock and roll",
    "write hello and wave",
    "search for the weather in. London",
])
def test_no_split(sentence):
    assert len(split(sentence)) == 1, split(sentence)


def test_split_needs_committed_left_side():
    words = words_from_text("open YouTube and go to the channel")
    assert find_boundary(words, 0, 1) is None
    assert find_boundary(words, 0, 2) == 2


def test_no_split_on_trailing_connective():
    words = words_from_text("open YouTube and")
    assert find_boundary(words, 0, 3) is None
    assert clause_text(words) == "open YouTube"


@pytest.mark.parametrize("sentence, hanging", [
    ("open the", True), ("go to", True), ("open", True), ("search for", True), ("Open the.", True),
    ("the weather in", True), ("log in", False), ("open YouTube", False), ("turn it on", False), ("close this", False), ("play", False),
])
def test_hanging(sentence, hanging):
    assert is_hanging(words_from_text(sentence)) is hanging


def test_endpoint_silence_orders():
    assert endpoint_silence(words_from_text("Stop.")) < endpoint_silence(words_from_text("open YouTube.")) \
        < endpoint_silence(words_from_text("open YouTube")) < endpoint_silence(words_from_text("open the"))


def test_endpoint_silence_follows_a_sure_gate():
    said = words_from_text("open YouTube.")
    assert endpoint_silence(said, True) == endpoint_silence(said) < endpoint_silence(said, False)
    bare = words_from_text("open YouTube")
    assert endpoint_silence(bare, True) == endpoint_silence(bare)            # never sooner than without the gate
    assert endpoint_silence(words_from_text("Stop."), False) == endpoint_silence(words_from_text("Stop."))
    dangling = words_from_text("what is this about")
    assert endpoint_silence(dangling, True) == endpoint_silence(dangling, False) == endpoint_silence(dangling)


def test_control():
    assert is_control(words_from_text("stop")) and is_control(words_from_text("pause it"))
    assert not is_control(words_from_text("pause the music"))


# ---------------------------------------------------------------- commit
def hyp(*pairs):
    return [make_word(w, t, t + 0.1) for w, t in pairs]


def text(words):
    return [w.text for w in words]


def test_commit_needs_agreement_over_a_span():
    c = Committer(hold_s=0.3, span_s=0.35)
    c.update(hyp(("At", 0.2), ("some", 0.4)), 0.8)
    c.update(hyp(("At", 0.2), ("Sultan", 0.4), ("Power", 0.8)), 1.0)
    assert c.words == []                     # two readings 0.2 s apart are not enough
    c.update(hyp(("Add", 0.3), ("salt", 0.5), ("and", 0.8)), 1.3)
    assert c.words == []
    c.update(hyp(("Add", 0.3), ("salt", 0.5), ("and", 0.8), ("pepper", 1.0)), 1.7)
    assert text(c.words) == ["Add", "salt", "and"]


def test_commit_never_takes_the_last_word_until_quiet():
    c = Committer(hold_s=0.0, span_s=0.0)
    for t in (1.0, 1.4):
        c.update(hyp(("open", 0.1), ("YouTube", 0.4)), t)
    assert text(c.words) == ["open"]
    c.update(hyp(("open", 0.1), ("YouTube", 0.4)), 1.8, quiet_tail=True)
    assert text(c.words) == ["open", "YouTube"]


def test_words_that_were_sent_never_change():
    c = Committer(hold_s=0.0, span_s=0.0)
    readings = [("open", "your", "tube"), ("open", "your", "tube"), ("open", "YouTube", "now"),
                ("often", "YouTube", "now", "please")]
    for i, words in enumerate(readings):
        c.update(hyp(*[(w, 0.1 + 0.3 * k) for k, w in enumerate(words)]), 1.5 + i * 0.5, sent=1 if i > 1 else 0)
        if i == 1:
            assert text(c.words) == ["open", "your"]
    assert text(c.words) == ["open", "YouTube", "now"]           # "open" was out already; the rest is as it was heard last
    assert text(c.reread()) == ["often", "YouTube", "now", "please"]


def test_words_before_the_window_are_kept():
    c = Committer(hold_s=0.0, span_s=0.0)
    for t in (2.0, 2.4):
        c.update(hyp(("find", 0.1), ("a", 0.4), ("cheap", 0.6), ("flight", 1.0)), t)
    for t in (2.8, 3.2):
        c.update(hyp(("eep", 0.7), ("flight", 1.0), ("now", 1.4)), t, since=0.9)      # "cheap" is cut in half here
    assert text(c.words) == ["find", "a", "cheap", "flight"]
    assert text(c.reread()) == ["find", "a", "cheap", "flight", "now"]


def test_trimmed_window_keeps_words_one_frame_apart():
    c = Committer(hold_s=0.0, span_s=0.0)
    for t in (2.0, 2.4):
        c.update(hyp(("open", 1.28), ("a", 1.52), ("new", 1.60)), t)
    assert text(c.words) == ["open", "a"]
    c.update(hyp(("new", 1.60), ("one", 1.76)), 2.6)     # window starts after "a"
    c.flush()
    assert text(c.words) == ["open", "a", "new", "one"]


def test_empty_decode_does_not_erase_the_tail():
    c = Committer()
    c.update(hyp(("play", 0.2), ("video", 0.5)), 1.0)
    c.update([], 1.2)
    c.flush()
    assert text(c.words) == ["play", "video"]


def test_punctuation_is_not_part_of_stable():
    w = make_word("video.", 0, 1)
    assert (w.text, w.punct, w.norm) == ("video", ".", "video")
