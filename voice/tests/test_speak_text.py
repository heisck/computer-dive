from speak_text import Pieces, clean


def said(text, step=3):
    """As the model writes it, a few letters at a time."""
    p, out = Pieces(), []
    for i in range(0, len(text), step):
        out += p.feed(text[i:i + step])
    return out + p.feed("", end=True)


def test_sentences_come_as_soon_as_they_are_whole():
    p = Pieces()
    assert p.feed("It is open") == []
    assert p.feed(". The next") == ["It is open."]
    assert p.feed(" one too.") == []                    # could still go on: "3.5"
    assert p.feed("", end=True) == ["The next one too."]


def test_a_long_first_sentence_starts_at_its_comma():
    assert said("The meeting moved to Thursday at three, and Anna joins by phone.") == ["The meeting moved to Thursday at three,", "and Anna joins by phone."]
    assert said("Yes, it is.") == ["Yes, it is."]


def test_numbers_and_short_forms_do_not_end_a_sentence():
    assert said("It costs 3.50 at Dr. Mensah's shop. Cheap!") == ["It costs 3.50 at Dr. Mensah's shop.", "Cheap!"]


def test_code_links_and_emoji_are_not_read_out():
    assert said("Done! 🎉👍🏽 See [the docs](https://a.b/c?d=1).") == ["Done!", "See the docs."]
    assert said("It is at https://example.com/a/b?c=1. Look.") == ["It is at the link.", "Look."]
    assert said("Run `rm -rf ./x | cat` now.") == ["Run the code on the screen now."]
    assert said("Open `notes.txt` now.") == ["Open notes.txt now."]
    assert said("Like this:\n```py\nprint(1). x\ny. z\n```\nThat is all.") == ["Like this:", "That is all."]
    assert said("```\nonly code\n```") == [] and said("👍") == [] and said("-") == []


def test_lists_are_read_line_by_line_without_their_marks():
    assert said("**Two flights**\n- Accra, 9 am\n- Lagos, 4 pm\n1. First\n2. Second") == ["Two flights.", "Accra, 9 am.", "Lagos, 4 pm.", "First.", "Second."]
    assert clean("# A *big* title_with_lines") == "A big title_with_lines"


def test_nothing_is_lost_or_doubled_however_it_is_cut():
    text = "First one here. Then, after a while, comes the second; it is longer. And a third?"
    want = " ".join(said(text, 1000))
    assert all(" ".join(said(text, n)) == want for n in range(1, 40))
    long = "word " * 400
    assert " ".join(said(long)).replace(".", "").split() == long.split() and max(map(len, said(long))) <= 521


def test_a_dash_is_a_pause_and_no_minus():
    assert said("- **Red** – 12 left") == ["Red, 12 left."]
    assert said("Open 9–17, or 10 – 12 on Sunday.") == ["Open 9 to 17, or 10 to 12 on Sunday."]
    assert said("I have moved all of them – every single one.") == ["I have moved all of them,", "every single one."]
    assert clean("It is -5 outside, well-known - and cold") == "It is -5 outside, well-known, and cold"


def test_odd_answers():
    assert said("") == [] and said(" \n\n ") == [] and said("...") == [] and said("|---|---|") == []
    assert said("Unclosed `code here") == ["Unclosed code here."]
    long = "word " * 400
    assert all(len(p) <= 365 for p in said(long)) and " ".join(said(long)).replace(".", "").split() == long.split()
    assert all(len(p) <= 365 for p in said("x" * 3000)) and "".join(said("x" * 3000)).count("x") == 3000
    assert said("One.\n\n\nTwo.") == ["One.", "Two."]
    assert said("Wait... what?") == ["Wait...", "what?"]


def test_files_go_by_their_names():
    assert said("Saved as /home/me/Documents/report.pdf now.") == ["Saved as report.pdf now."]
    assert said("It is `~/notes/a.txt`, or C:\\Users\\me\\b.txt.") == ["It is a.txt, or b.txt."]
    assert said("Use and/or, 50/50, 12/24, a/b testing or km/h.") == ["Use and/or, 50/50, 12/24, a/b testing or km/h."]


def test_marks_are_not_words():
    assert said("***Wow***, <b>bold</b> :)") == ["Wow, bold."]
    assert said("“Quoted.” Then \u200bmore.") == ["“Quoted.”", "Then more."]
    assert said("It costs $5–$10, i.e. little.") == ["It costs $5 to $10, i.e. little."]
