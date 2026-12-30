"""The session with a scripted recogniser and an energy VAD: no model needed."""
import numpy as np

from dive_session import FRAME, SR, Job, Session, cleared
from dive_text import make_word

BLOCK = 320


def run(script, speech, total_s, ducked=False, gate=None, doing="", cuts=(), keep=None, behind=()):
    """script: [(word, start_s, end_s)]; speech: [(from_s, to_s)] loud stretches of the fake audio; behind: the same, 20 dB lower; cuts: [(at_s, utt)] when the core asks for one."""
    audio = np.zeros(int(total_s * SR), np.float32)
    for a, b in behind:
        audio[int(a * SR):int(b * SR)] = 0.03
    for a, b in speech:
        audio[int(a * SR):int(b * SR)] = 0.3
    out, jobs = [], []
    session = Session(out.append, lambda f: float(np.abs(f).mean() > 0.01), jobs.append, lambda: session.pos / SR,
                      gate=gate, keep=keep)
    session.ducked, session.doing = ducked, doing
    for i in range(0, len(audio), BLOCK):
        session.feed(audio[i:i + BLOCK])
        while jobs:
            job = jobs.pop()
            lo, hi = job.start / SR, job.end / SR
            words = [make_word(w, a - lo, b - lo) for w, a, b in script if a >= lo and a + 0.1 <= hi]
            session.on_result(job, words)
        for at, utt, *sure in cuts:
            if i <= at * SR < i + BLOCK:
                session.cut(utt, *sure)
    session.finish()
    return out


def of(out, kind):
    return [m for m in out if m["t"] == kind]


YOUTUBE = [("Open", 0.5, 0.7), ("YouTube", 0.8, 1.2), ("and", 1.3, 1.4), ("go", 1.5, 1.7), ("to", 1.8, 1.9),
           ("MKBHD's", 2.0, 2.6), ("channel,", 2.7, 3.0), ("then", 3.1, 3.3), ("play", 3.4, 3.6),
           ("it.", 3.7, 3.9)]


def test_clauses_go_out_while_still_talking():
    out = run(YOUTUBE, [(0.5, 3.9)], 6.0)
    clauses = of(out, "clause")
    assert [c["text"] for c in clauses] == ["Open YouTube", "go to MKBHD's channel", "play it"]
    assert [c["seq"] for c in clauses] == [0, 1, 2]
    assert [c["final"] for c in clauses] == [False, False, True]
    assert {c["utt"] for c in clauses} == {1}
    # the first clause left before the speaker was done
    assert out.index(clauses[0]) < next(i for i, m in enumerate(out) if m["t"] == "vad" and not m["speaking"])
    assert clauses[0]["lag_ms"] < 800


def test_stable_is_a_growing_prefix_of_text():
    partials = of(run(YOUTUBE, [(0.5, 3.9)], 6.0), "partial")
    previous = ""
    for p in partials:
        assert p["text"].startswith(p["stable"]) and p["stable"].startswith(previous)
        previous = p["stable"]


def test_trimmed_windows_keep_their_times():
    """Trimmed windows get quiet in front; the words must still land at the right place."""
    script = [(f"w{i}", 0.5 + 0.3 * i, 0.7 + 0.3 * i) for i in range(20)]
    out = run(script, [(0.5, 6.5)], 9.0)
    assert " ".join(c["text"] for c in of(out, "clause")).split() == [w for w, _, _ in script]


def test_stop_alone_is_quick():
    out = run([("Stop.", 0.5, 0.8)], [(0.5, 0.8)], 2.0)
    (clause,) = of(out, "clause")
    assert clause["text"] == "Stop" and clause["final"]
    assert clause["lag_ms"] <= 250


def test_hanging_clause_waits_through_a_pause():
    script = [("Open", 0.5, 0.7), ("the", 0.8, 0.9), ("downloads", 2.0, 2.5), ("folder.", 2.6, 3.0)]
    out = run(script, [(0.5, 0.9), (2.0, 3.0)], 5.0)
    assert [c["text"] for c in of(out, "clause")] == ["Open the downloads folder"]


def test_two_utterances():
    script = [("Play", 0.5, 0.7), ("it.", 0.8, 1.0), ("No,", 2.0, 2.2), ("that.", 2.3, 2.6)]
    out = run(script, [(0.5, 1.0), (2.0, 2.6)], 4.0)
    assert [(c["utt"], c["seq"], c["text"]) for c in of(out, "clause")] == [(1, 0, "Play it"), (2, 0, "No that")]


def test_each_utterance_can_be_kept():
    kept = []
    script = [("Play", 0.5, 0.7), ("it.", 0.8, 1.0), ("No,", 2.0, 2.2), ("that.", 2.3, 2.6)]
    run(script, [(0.5, 1.0), (2.0, 2.6)], 4.0, keep=lambda audio, text: kept.append((len(audio) / SR, float(np.abs(audio).sum() / 0.3 / SR), text)))
    assert [t for _, _, t in kept] == ["Play it.", "No, that."]
    assert all(abs(loud - want) < 0.05 and length < want + 1.2 for (length, loud, _), want in zip(kept, (0.5, 0.6)))
    run([], [(0.5, 1.5)], 3.0, keep=lambda *a: kept.append(a))
    assert len(kept) == 2


OPEN = [("Open", 3.0, 3.3), ("the", 3.4, 3.5), ("paint", 3.6, 3.9), ("tab.", 4.0, 4.3)]


def said(out):
    """[(whether it was marked as somebody behind, the words)] for each utterance"""
    utts = {}
    for c in of(out, "clause"):
        utts.setdefault((c["utt"], c.get("behind", False)), []).append(c["text"])
    return [(b, " ".join(t).strip()) for (_, b), t in utts.items()]


def test_a_television_before_and_after_is_told_apart():
    before = [("and", 0.5, 0.8), ("now", 1.0, 1.3), ("the", 1.5, 1.7), ("weather", 1.9, 2.6)]
    after = [("rain", 5.0, 5.4), ("is", 5.6, 5.8), ("coming", 6.0, 6.5), ("tonight", 6.7, 7.4)]
    out = run(before + OPEN + after, [(3.0, 4.3)], 9.0, behind=[(0.5, 7.5)])
    assert (False, "Open the paint tab") in said(out)
    assert not any(not b and ("weather" in t or "rain" in t or "tonight" in t) for b, t in said(out))


def test_a_quiet_voice_alone_is_not_behind_anybody():
    assert said(run(OPEN, [], 6.0, behind=[(3.0, 4.3)])) == [(False, "Open the paint tab")]


def test_ones_own_quiet_ending_is_kept():
    ending = [("read", 4.4, 4.6), ("it", 4.65, 4.75), ("to", 4.8, 4.9), ("me.", 4.95, 5.15)]
    out = run(OPEN + ending, [(3.0, 4.3)], 7.0, behind=[(4.3, 5.2)])
    assert " ".join(t for _, t in said(out)) == "Open the paint tab read it to me" and not any(b for b, _ in said(out))


def test_the_same_person_quieter_after_a_silence_is_not_behind():
    later = [(w, a + 5, b + 5) for w, a, b in OPEN]
    assert said(run(OPEN + later, [(3.0, 4.3)], 12.0, behind=[(8.0, 9.3)])) == [(False, "Open the paint tab")] * 2


def test_noise_and_fillers_send_nothing():
    assert of(run([], [(0.5, 1.5)], 3.0), "clause") == []
    assert of(run([], [], 2.0), "vad") == []
    out = run([("Um.", 0.5, 0.8)], [(0.5, 0.8)], 3.0)
    assert of(out, "clause") == [] and of(out, "partial") == []


def test_decode_window_stays_bounded():
    sizes = []
    session = Session(lambda m: None, lambda f: 1.0, lambda job: sizes.append(len(job.audio)), lambda: 0.0)
    block = np.full(320, 0.3, np.float32)
    for _ in range(30 * 50):                       # 30 s of steady noise that never yields a word
        session.feed(block)
        if session._busy:
            session.on_result(Job(session.utt, block, 0, session.pos), [])
    assert max(sizes) <= (Session(None, None, None, None).cfg.max_window_s + 0.4) * SR


def test_level_rate():
    out = run([], [(0.0, 2.0)], 2.0)
    assert 38 <= len(of(out, "level")) <= 41


def test_silence_is_said_once():
    assert [m["v"] for m in of(run([], [], 2.0), "level")] == [0.0]
    after = [m["v"] for m in of(run([], [(0.0, 1.0)], 2.0), "level")]
    assert after.count(0.0) == 1 and after[-1] == 0.0


def test_abort_drops_the_utterance():
    out = []
    session = Session(out.append, lambda f: 1.0, lambda job: None, lambda: 0.0)
    session.feed(np.full(FRAME * 4, 0.3, np.float32))
    session.abort()
    assert not session.active and out[-1] == {"t": "vad", "speaking": False}
    assert of(out, "clause") == []


class SureGate:
    """A gate that is certain: whole when the words are `whole`, unfinished otherwise."""

    def __init__(self, whole=""):
        self.whole, self.calls = whole, []

    def judge(self, text, doing="", earlier=""):
        self.calls.append((text, doing, earlier))
        return {"me": 1.0, "whole": float(text == self.whole), "halt": 0.0}

    def sure_whole(self, p):
        return p >= 0.5

    def sure(self, text, doing="", earlier=""):
        return "you" if text == self.whole else None


def test_partials_and_clauses_carry_the_gate():
    gate = SureGate()
    out = run(YOUTUBE, [(0.5, 3.9)], 6.0, gate=gate, doing="playing music")
    assert all(set(m["gate"]) == {"me", "whole", "halt", "sure"} for m in of(out, "partial") + of(out, "clause"))
    assert all(doing == "playing music" for _, doing, _ in gate.calls)
    # only the unsent part is judged; what already went is context
    assert ("and go to MKBHD's channel", "playing music", "Open YouTube") in gate.calls


def test_an_unfinished_instruction_waits_through_a_pause():
    script = [("Open", 0.5, 0.7), ("downloads.", 0.8, 1.2), ("folder.", 1.8, 2.2)]
    speech = [(0.5, 1.2), (1.8, 2.2)]
    utterances = lambda gate: {c["utt"] for c in of(run(script, speech, 5.0, gate=gate), "clause")}     # noqa: E731
    assert utterances(None) == {1, 2}           # the full stop the recogniser added ends it after 0.2 s
    assert utterances(SureGate()) == {1}


def test_a_broken_gate_is_dropped_with_one_line(capsys):
    class Broken(SureGate):
        def judge(self, *a):
            raise RuntimeError("no model")

    out = run(YOUTUBE, [(0.5, 3.9)], 6.0, gate=Broken())
    assert [c["text"] for c in of(out, "clause")] == ["Open YouTube", "go to MKBHD's channel", "play it"]
    assert not any("gate" in m for m in out)
    assert capsys.readouterr().err.count("dive-gate: off") == 1


def slow(script, speech, total_s, decode_s, vad=None):
    """As `run`, on a machine where each decode takes `decode_s`."""
    audio = np.zeros(int(total_s * SR), np.float32)
    for a, b in speech:
        audio[int(a * SR):int(b * SR)] = 0.3
    out, jobs = [], []
    session = Session(out.append, vad or (lambda f: float(np.abs(f).mean() > 0.1)), jobs.append, lambda: session.pos / SR)
    for i in range(0, len(audio), BLOCK):
        session.feed(audio[i:i + BLOCK])
        if jobs and session.pos >= jobs[0].end + decode_s * SR:
            job = jobs.pop()
            lo, hi = job.start / SR, job.end / SR
            session.on_result(job, [make_word(w, a - lo, b - lo) for w, a, b in script if a >= lo and a + 0.1 <= hi])
            out.append({"t": "at", "s": session.pos / SR})
    return out


def talk(n):
    """People talking in turn, 1.2 s each with 0.9 s between."""
    script, speech = [], []
    for i in range(n):
        t = 0.5 + 2.1 * i
        script += [(f"a{i}", t, t + 0.3), (f"b{i}", t + 0.4, t + 0.7), (f"c{i}", t + 0.8, t + 1.2)]
        speech.append((t, t + 1.2))
    return script, speech


def test_talk_without_an_end_is_cut_into_its_sentences_on_a_slow_machine():
    script, speech = talk(12)
    out = slow(script, speech, 30, 2.5)
    clauses = of(out, "clause")
    assert [c["text"] for c in clauses] == [f"a{i} b{i} c{i}" for i in range(12)]
    assert all(c["final"] for c in clauses) and len({c["utt"] for c in clauses}) == 12
    assert max(c["lag_ms"] for c in clauses) < 8000


def test_and_when_noise_sounds_like_a_voice_all_the_time():
    script = [(w, a * 1.0, b * 1.0) for w, a, b in [("Open", 0.5, 0.7), ("Gmail.", 0.8, 1.2), ("Did", 3.0, 3.2), ("you", 3.3, 3.4), ("eat?", 3.5, 3.8)]]
    out = slow(script, [(0, 9)], 9, 0.2, vad=lambda f: 1.0)
    assert [(c["text"], c["final"]) for c in of(out, "clause")] == [("Open Gmail", True), ("Did you eat", True)]
    assert len({c["utt"] for c in of(out, "clause")}) == 2


def test_an_unfinished_sentence_survives_a_pause_on_a_slow_machine():
    script = [("Open", 0.5, 0.7), ("the", 0.8, 0.9), ("downloads", 1.8, 2.3), ("folder.", 2.4, 2.8)]
    out = slow(script, [(0.5, 0.9), (1.8, 2.8)], 9, 2.0)
    assert [c["text"] for c in of(out, "clause")] == ["Open the downloads folder"]


def test_the_core_can_begin_on_a_sentence_that_is_still_being_said():
    script = [("Find", 0.5, 0.7), ("the", 0.8, 0.9), ("cheapest", 1.0, 1.4), ("flight", 1.5, 1.8), ("to", 1.9, 2.0), ("Kumasi", 2.1, 2.6),
              ("on", 2.7, 2.8), ("Friday", 2.9, 3.3)]
    clauses = of(run(script, [(0.5, 3.3)], 5.0, cuts=[(2.4, 1)]), "clause")
    # "to" says nothing without what follows, so it waits
    assert [(c["text"], c["final"], c.get("cut")) for c in clauses] == [("Find the cheapest flight", False, True), ("to Kumasi on Friday", True, None)]
    # another utterance, or nothing that could stand by itself: nothing goes out early
    assert len(of(run(script, [(0.5, 3.3)], 5.0, cuts=[(2.4, 7), (1.2, 1), (1.6, 1)]), "clause")) == 1


def test_a_sentence_that_was_begun_on_always_gets_its_end():
    script = [("Find", 0.5, 0.7), ("the", 0.8, 0.9), ("cheapest", 1.0, 1.4), ("flight", 1.5, 1.8), ("um", 1.9, 2.4)]
    clauses = of(run(script, [(0.5, 2.4)], 5.0, cuts=[(2.35, 1)]), "clause")
    assert [(c["text"], c["final"]) for c in clauses] == [("Find the cheapest flight", False), ("", True)]


def test_a_command_is_not_begun_on_without_a_word_of_it_that_is_still_uncertain():
    for sure_of, sent in ((2, []), (3, ["Open the maps"])):
        out = []
        session = Session(out.append, lambda f: 1.0, lambda job: None, lambda: 0.0)
        session.active, session.utt = True, 1
        said = [make_word(w, a, a + 0.2) for w, a in [("Open", 0.5), ("the", 0.8), ("maps", 1.1), ("um", 1.6)]]
        session._commit.words, session._commit.tail = said[:sure_of], said[sure_of:]
        session.cut(1, True)
        assert [c["text"] for c in of(out, "clause")] == sent


def test_an_um_behind_a_command_ends_the_wait():
    script = [("Scroll", 0.5, 0.8), ("down", 0.9, 1.2), ("um", 1.4, 1.9), ("a", 2.3, 2.4), ("bit", 2.5, 2.9)]
    thin, sure = (of(run(script, [(0.5, 2.9)], 5.0, cuts=[(1.8, 1, *more)]), "clause") for more in ((), (True,)))
    assert [c["text"] for c in thin][:1] != ["Scroll down"]      # two words are too thin, unless the core is sure of them
    assert [(c["text"], c.get("cut")) for c in sure][0] == ("Scroll down", None)


def test_then_leaves_what_came_before_as_it_is():
    script = [("Open", 0.5, 0.7), ("Gmail", 0.8, 1.2), ("and", 1.3, 1.4), ("then", 1.5, 1.7), ("open", 1.8, 2.0), ("YouTube", 2.1, 2.6)]
    clauses = [c for c in of(run(script, [(0.5, 2.6)], 5.0), "clause") if c["text"]]
    assert [(c["text"], c.get("then")) for c in clauses] == [("Open Gmail", None), ("open YouTube", True)]


def test_what_follows_a_cut_keeps_the_words_it_begins_with():
    script = [("Find", 0.5, 0.7), ("the", 0.8, 0.9), ("cheapest", 1.0, 1.4), ("flight", 1.5, 1.8), ("next", 1.9, 2.1), ("Friday", 2.2, 2.6)]
    clauses = of(run(script, [(0.5, 2.6)], 5.0, cuts=[(2.4, 1)]), "clause")
    assert [(c["text"], c.get("cut")) for c in clauses] == [("Find the cheapest flight", True), ("next Friday", None)]


def test_words_sent_before_their_pause_counted_are_not_sent_again():
    out = []
    session = Session(out.append, lambda f: 1.0, lambda job: None, lambda: 0.0)
    session.active, session.utt = True, 1
    session._commit.words = [make_word(w, a, a + 0.2) for w, a in [("Open", 0.5), ("Gmail.", 0.8), ("Play", 2.0), ("music", 2.3)]]
    session._sent, session._seq, session._pauses = 3, 2, [(1.0, 1.9)]     # "Play" has gone out with what came before
    session._turns(3.0)
    session.finish()
    assert [(c["utt"], c["text"], c["final"]) for c in of(out, "clause")] == [(1, "", True), (2, "music", True)]


def readings(script, speech, total_s, better_from, better):
    """As `run`, but decodes that hear past `better_from` seconds read some words differently: {wrong: right}."""
    audio = np.zeros(int(total_s * SR), np.float32)
    for a, b in speech:
        audio[int(a * SR):int(b * SR)] = 0.3
    out, jobs = [], []
    session = Session(out.append, lambda f: float(np.abs(f).mean() > 0.01), jobs.append, lambda: session.pos / SR)
    for i in range(0, len(audio), BLOCK):
        session.feed(audio[i:i + BLOCK])
        while jobs:
            job = jobs.pop()
            lo, hi = job.start / SR, job.end / SR
            session.on_result(job, [make_word(better.get(w, w) if hi > better_from else w, a - lo, b - lo) for w, a, b in script if a >= lo and a + 0.1 <= hi])
    session.finish()
    return out


PINT = [("Open", 0.5, 0.7), ("pint", 0.8, 1.2), ("and", 1.3, 1.4), ("draw", 1.5, 1.7), ("a", 1.8, 1.9), ("house", 2.0, 2.6)]


def test_a_word_not_yet_sent_is_put_right_by_a_later_decode():
    clauses = of(readings(PINT, [(0.5, 2.6)], 4.0, 1.5, {"pint": "paint"}), "clause")
    assert [c["text"] for c in clauses] == ["Open paint", "draw a house"] and not any("whole" in c for c in clauses)


def test_what_was_sent_is_put_right_at_the_end():
    clauses = of(readings(PINT, [(0.5, 2.6)], 4.0, 2.63, {"pint": "paint"}), "clause")
    assert [(c["text"], c.get("whole")) for c in clauses] == [("Open pint", None), ("draw a house", "Open paint and draw a house")]


def test_the_context_shrinks_on_a_slow_machine_and_comes_back():
    session = Session(lambda m: None, lambda f: 1.0, lambda job: None, lambda: 0.0)
    for _ in range(6):
        session._timed(3.0, 5.0)
    assert session._context == session.cfg.least_context_s
    for _ in range(9):
        session._timed(0.2, 5.0)
    assert session._context == session.cfg.left_context_s


def test_tells_how_far_the_voice_rises_above_what_the_computer_plays():
    s = Session(None, None, None, None)
    s._over = [(i * .032, 6.0 if 20 <= i < 40 else -2.0) for i in range(60)]
    assert s._beyond(0, 2) == 6.0 and s._beyond(1.4, 2) == -2.0, "a word beside ours is still theirs"
    assert s._beyond(3, 4) is None, "nothing plays"


def test_what_is_left_of_our_own_sound_is_not_read_beside_a_short_word():
    rng = np.random.default_rng(1)
    a = (rng.standard_normal(SR * 2) * 0.002).astype(np.float32)          # what the echo filter leaves
    a[SR // 2:SR * 3 // 4] += (rng.standard_normal(SR // 4) * 0.2).astype(np.float32)
    was = a.copy()
    out = cleared(a)
    assert np.array_equal(out[SR // 2 - SR // 20:SR * 3 // 4 + SR // 20], was[SR // 2 - SR // 20:SR * 3 // 4 + SR // 20])
    assert not out[:SR // 3].any() and not out[SR:].any()
    assert not cleared(np.zeros(700, np.float32)).any()
    long = np.concatenate([was, was + 0.2, was])
    assert np.array_equal(cleared(long.copy()), long)
