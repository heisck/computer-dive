//! Answers said aloud, when the user wants that: hands what is written on the screen to `voice/dive_speak.py`, which it starts when there is
//! something to say, and keeps apart what we say from what the user says.
use crate::app::App;
use crate::paths;
use anyhow::{Result, anyhow, bail};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};
use tokio::sync::{broadcast, mpsc, watch};


/// What is kept from one start to the next.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Kept {
    on: bool,
    voice: String,
}

#[derive(Default)]
struct Part {
    /// To the program that speaks, once it has connected; until then what it is to do waits.
    to: Option<mpsc::UnboundedSender<Value>>,
    waiting: Vec<Value>,
    runs: bool,
    /// It got as far as having a voice.
    ready: bool,
    /// What it said was wrong before that.
    why: String,
}

pub struct Speech {
    kept: Mutex<Kept>,
    flow: Mutex<Flow>,
    part: Mutex<Part>,
    /// The voices there are, or why it can't speak, once it has said so.
    voices: watch::Sender<Option<Result<Vec<String>, String>>>,
    said: Mutex<Said>,
    /// Something is being said, or about to be.
    talking: AtomicBool,
    /// Something else is playing, and then the echo filter is not ours to switch off.
    pub loud: AtomicBool,
    /// The microphone belongs to the panel in which the user records their voice.
    taken: AtomicBool,
    at: Mutex<Option<(PathBuf, String, Weak<App>)>>,
    /// To the voice part.
    ears: Mutex<Option<broadcast::Sender<Value>>>,
}

fn file() -> PathBuf {
    paths::data().join("speech.json")
}

/// Its words, each with the place of its token in the text. Numbers count as one and the same: "at three" comes back as "at 3".
fn placed(text: &str) -> Vec<(String, usize)> {
    const NUMBERS: &str = " zero one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen nineteen twenty thirty forty fifty sixty seventy eighty ninety hundred thousand million first second third ";
    let mut all: Vec<(String, usize)> = vec![];
    for (i, token) in text.split_whitespace().enumerate() {
        for w in crate::matching::norm(token).split_whitespace() {
            let w = if w.contains(|c: char| c.is_ascii_digit()) || NUMBERS.contains(&format!(" {w} ")) { "#" } else { w };
            if w != "#" || all.last().is_none_or(|l| l.0 != "#") {
                all.push((w.into(), i));
            }
        }
    }
    all
}

fn words(text: &str) -> Vec<String> {
    placed(text).into_iter().map(|w| w.0).collect()
}

/// Words that count even where they stand alone among ours.
const SHORT: &[&str] = &["stop", "wait", "no", "hold", "cancel", "quiet", "enough", "halt", "pause", "hey", "dive"];

fn ends(text: &str) -> bool {
    words(text).iter().any(|w| SHORT.contains(&w.as_str()))
}

/// The same word, or as good as that for a recogniser that hears it through the leavings of an echo: "join" and "joined", "for" and "four".
fn alike(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let short = SHORT.contains(&a) || SHORT.contains(&b);
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let long = a.len().max(b.len());
    if short || a.len().min(b.len()) < 3 || a.len().abs_diff(b.len()) > 2 {
        return false;
    }
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut left = std::mem::replace(&mut row[0], i + 1);
        for (j, y) in b.iter().enumerate() {
            let least = (left + usize::from(x != y)).min(row[j + 1] + 1).min(row[j] + 1);
            left = std::mem::replace(&mut row[j + 1], least);
        }
    }
    row[b.len()] * 3 <= long
}

/// Which of the words heard are among those said, in the same order.
fn matched(heard: &[(String, usize)], said: &[String]) -> Vec<bool> {
    let (h, s) = (heard.len(), said.len());
    let mut most = vec![vec![0usize; s + 1]; h + 1];
    for i in (0..h).rev() {
        for j in (0..s).rev() {
            most[i][j] = if alike(&heard[i].0, &said[j]) { most[i + 1][j + 1] + 1 } else { most[i + 1][j].max(most[i][j + 1]) };
        }
    }
    let (mut i, mut j, mut ours) = (0, 0, vec![false; h]);
    while i < h && j < s {
        if alike(&heard[i].0, &said[j]) && most[i][j] == most[i + 1][j + 1] + 1 {
            ours[i] = true;
            (i, j) = (i + 1, j + 1);
        } else if most[i + 1][j] >= most[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    ours
}

/// What is left of the words heard without our own. The user talks into the middle of what we say:
/// "I found four no not that one leaves on Sunday".
fn others(heard: &str, said: &[String], share: f64) -> String {
    /// So many of our words in a row are no chance; the user says "the" and "one" as well.
    const RUN: usize = 3;
    /// So many strange words in a row, among ours, are the user's; fewer were misheard, unless they are among those that end things.
    const STRANGE: usize = 3;
    let w = placed(heard);
    let ours = matched(&w, said);
    let mut sure = vec![false; w.len()];
    let mut i = 0;
    while i < w.len() {
        let n = ours[i..].iter().take_while(|o| **o).count();
        if n >= RUN {
            sure[i..i + n].fill(true);
        }
        i += n.max(1);
    }
    if !sure.contains(&true) {
        // Of a scrap of two words one is enough: "cheapest one" comes back as "this one".
        let share = if w.len() < 3 && !ends(heard) { 0.5 } else { share };
        let ours = !w.is_empty() && ours.iter().filter(|o| **o).count() as f64 >= w.len() as f64 * share;
        return if ours { String::new() } else { heard.into() };
    }
    let (tokens, mut left, mut i) = (heard.split_whitespace().collect::<Vec<_>>(), vec![], 0);
    while i < w.len() {
        let n = sure[i..].iter().take_while(|o| !**o).count();
        let strange: Vec<_> = (i..i + n).filter(|k| !ours[*k]).collect();
        if strange.windows(STRANGE).any(|s| s[STRANGE - 1] - s[0] == STRANGE - 1) || strange.iter().any(|k| SHORT.contains(&w[*k].0.as_str())) {
            left.extend_from_slice(&tokens[w[strange[0]].1..=w[strange[strange.len() - 1]].1]);
        }
        i += n.max(1);
    }
    left.join(" ")
}

/// By how many dB these words rise above what is left of the sound the computer plays, where that can be told. In simulated rooms its own remains came to
/// 1.2 at most and mostly below 0, a user with the very same voice, four times quieter than it, nearly always to more than 2 (docs/MEASUREMENTS.md).
fn above(m: &Value) -> Option<f64> {
    m["over"].as_f64()
}

/// Whether somebody clearly spoke, and not the computer.
pub fn plain(m: &Value) -> bool {
    above(m).is_some_and(|v| v >= 2.5)
}

/// What was said aloud lately: each word, and when it began.
#[derive(Default)]
struct Said {
    words: Vec<(Instant, String)>,
    /// How far the recogniser was behind the last time it told: seconds on a busy computer.
    late: Duration,
    /// The last message held a word that ends things.
    short: bool,
}

impl Said {
    fn add(&mut self, now: Instant, text: &str) {
        self.words.retain(|w| now - w.0 < Duration::from_secs(60));
        self.words.extend(words(text).into_iter().map(|w| (now, w)));
    }

    /// What is left of this partial or clause without our own voice coming back: without these words, at the time we said them. So "the second one"
    /// is ours while we ask "the first one or the second one?", and the user's right after it.
    fn without_us(&mut self, m: &Value, now: Instant) -> String {
        let ms = |k: &str| m[k].as_u64().map(Duration::from_millis);
        // A partial doesn't tell how old it is.
        let whole = m["t"] == "clause";
        if let Some(l) = ms("lag_ms") {
            self.late = l;
        }
        let last = if whole { now - ms("lag_ms").unwrap_or_default() } else { now };
        let first = last - ms("end_ms").or(ms("audio_ms")).unwrap_or_default() - if whole { Duration::ZERO } else { self.late };
        // Room for the way through the speakers and the room, and for the recogniser's idea of when a word began.
        let (first, last) = (first - Duration::from_millis(1000), last + Duration::from_millis(500));
        let said: Vec<_> = self.words.iter().filter(|w| first <= w.0 && w.0 <= last).map(|w| w.1.clone()).collect();
        // What is only heard in part is not worth falling silent for, unless it is clearly something else.
        others(m["text"].as_str().unwrap_or_default(), &said, if whole { 0.8 } else { 0.6 })
    }
}

/// Follows an answer from its pieces to its end, and gives what is new in each message to the screen.
#[derive(Default)]
struct Flow {
    text: String,
    open: bool,
    /// Nobody has asked for anything since, so the same words again only got another look.
    fresh: bool,
    /// The user cut in on it: the rest of it is only written.
    cut: bool,
}

impl Flow {
    fn next(&mut self, m: &Value) -> Option<Value> {
        let text = m["text"].as_str().unwrap_or_default();
        match m["t"].as_str()? {
            "say_delta" => {
                let start = m["start"] == true;
                if start {
                    self.text.clear();
                }
                (self.open, self.fresh, self.cut) = (true, true, self.cut && !start);
                self.text += text;
                (!self.cut).then(|| json!({"t": "speak", "text": text, "start": start}))
            }
            "say" => {
                let cut = std::mem::take(&mut self.cut);
                let (all, had) = (text.trim(), std::mem::take(&mut self.text));
                let (had, open) = (had.trim(), std::mem::take(&mut self.open));
                self.text = text.into();
                if !open && self.fresh && all == had {
                    return None;
                }
                self.fresh = true;
                Some(match all.strip_prefix(had).filter(|_| open) {
                    Some(_) if cut => return None,
                    Some(rest) => json!({"t": "speak", "text": rest, "end": true}),
                    None => json!({"t": "speak", "text": all, "start": true, "end": true}),
                })
            }
            // It was taken back, or wiped away.
            "erase" if m["id"].is_null() && m["keep"] != true || m["id"] == "say" => {
                *self = Flow::default();
                Some(json!({"t": "hush"}))
            }
            _ => None,
        }
    }
}

impl Default for Speech {
    fn default() -> Self {
        let kept = std::fs::read(file()).ok().and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or_default();
        Speech { kept: Mutex::new(kept), flow: Default::default(), part: Default::default(), voices: watch::channel(None).0, said: Default::default(), talking: AtomicBool::new(false), loud: AtomicBool::new(false), taken: AtomicBool::new(false), at: Default::default(), ears: Default::default() }
    }
}

impl Speech {
    /// Follows what is shown on the screen, for as long as the core runs.
    pub fn start(app: &Arc<App>, sock: PathBuf, token: String, ears: broadcast::Sender<Value>) {
        let me = &app.speech;
        *me.at.lock().unwrap() = Some((sock, token, Arc::downgrade(app)));
        *me.ears.lock().unwrap() = Some(ears);
        let (app, mut feed) = (app.clone(), app.ui.subscribe());
        tokio::spawn(async move {
            loop {
                let m = match feed.recv().await {
                    Ok(m) => m,
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                };
                let Some(v) = app.speech.flow.lock().unwrap().next(&m) else { continue };
                if v["t"] == "hush" {
                    app.speech.silence();
                } else if app.speech.on() {
                    // The echo filter gets going before the first sound, not after it.
                    if !app.speech.talking.swap(true, Ordering::SeqCst) {
                        app.speech.duck(true);
                    }
                    app.speech.send(v);
                }
            }
        });
    }

    pub fn on(&self) -> bool {
        self.kept.lock().unwrap().on
    }

    /// Something is being said aloud right now.
    pub fn talking(&self) -> bool {
        self.talking.load(Ordering::SeqCst)
    }

    fn keep(&self, f: impl FnOnce(&mut Kept)) -> Result<()> {
        let mut k = self.kept.lock().unwrap();
        f(&mut k);
        crate::brain::write_private(&file(), &serde_json::to_string(&*k)?)
    }

    fn duck(&self, on: bool) {
        self.ear(json!({"t": "duck", "on": on}));
    }

    fn ear(&self, v: Value) {
        if let Some(e) = &*self.ears.lock().unwrap() {
            let _ = e.send(v);
        }
    }

    /// Tells the program that speaks, and starts it if it isn't there.
    fn send(&self, v: Value) {
        let mut p = self.part.lock().unwrap();
        let v = match p.to.as_ref() {
            Some(to) => match to.send(v) {
                Ok(()) => return,
                Err(e) => e.0,
            },
            None => v,
        };
        p.to = None;
        p.waiting.push(v);
        self.wake(&mut p);
    }

    fn wake(&self, p: &mut Part) {
        if p.to.is_some() || p.runs {
            return;
        }
        let Some((sock, token, app)) = self.at.lock().unwrap().clone() else { return };
        self.voices.send_replace(None);
        let repo = paths::repo();
        let python = std::env::var_os("DIVE_SPEAK_PYTHON").map_or_else(|| repo.join("stt/.venv/bin/python"), Into::into);
        let started = tokio::process::Command::new(python).arg(repo.join("voice/dive_speak.py")).env("DIVE_SOCK", sock).env("DIVE_TOKEN", token).stdin(std::process::Stdio::null()).kill_on_drop(true).spawn();
        if let Ok(c) = &started {
            crate::system::first(c.id());
        }
        p.runs = true;
        tokio::spawn(async move {
            let how = match started {
                Ok(mut c) => c.wait().await.map_or_else(|e| e.to_string(), |s| s.to_string()),
                Err(e) => e.to_string(),
            };
            if let Some(app) = app.upgrade() {
                app.speech.ended(&app, &how);
            }
        });
    }

    /// The program that speaks is no longer there. If it never got as far as speaking, it won't the next time either.
    fn ended(&self, app: &App, how: &str) {
        let mut p = self.part.lock().unwrap();
        (p.runs, p.to) = (false, None);
        let why = std::mem::take(&mut p.why);
        if std::mem::take(&mut p.ready) {
            // Something came just as it went to sleep.
            if !p.waiting.is_empty() {
                self.wake(&mut p);
            }
            return;
        }
        p.waiting.clear();
        drop(p);
        let why = if why.is_empty() { format!("the program that speaks ended at once ({how})") } else { why };
        eprintln!("dive: {why}");
        self.quiet();
        self.voices.send_replace(Some(Err(why.clone())));
        if self.on() {
            let _ = self.keep(|k| k.on = false);
            app.say(&format!("I can't talk aloud: {why}. So I only write."), "warn", &Value::Null);
        }
    }

    /// The user asked for something: what was being said is over, and an answer will want a voice.
    pub fn asked(&self) {
        self.hush();
        self.flow.lock().unwrap().fresh = false;
        if self.on() {
            self.wake(&mut self.part.lock().unwrap());
        }
    }

    /// Silence, now, and for what is still to come of this answer.
    pub fn hush(&self) {
        let mut f = self.flow.lock().unwrap();
        f.cut = f.open;
        drop(f);
        self.silence();
    }

    /// Quieter for a moment, while the user speaks: they are heard better, and see that they are. If it wasn't for us, it goes on as before.
    fn soften(&self) {
        if let Some(to) = &self.part.lock().unwrap().to {
            let _ = to.send(json!({"t": "soften"}));
        }
    }

    fn silence(&self) {
        let mut p = self.part.lock().unwrap();
        p.waiting.retain(|v| v["t"] != "speak");
        if let Some(to) = &p.to {
            let _ = to.send(json!({"t": "hush"}));
        }
    }

    /// What the voice part tells, without what we say ourselves; None if that was all. We stop for a "stop" or "no" at once. Other strange words may
    /// also be ours, misheard through the leavings of the echo, so for them we stop when they are found to be for us (`hub::listen`).
    pub fn heard(&self, mut m: Value) -> Option<Value> {
        let left = {
            let mut said = self.said.lock().unwrap();
            // The sentence heard better at its end has us in it as much as its pieces had.
            if let Some(w) = m["whole"].as_str().map(str::to_string) {
                let mut all = m.clone();
                all["text"] = w.into();
                m["whole"] = Some(said.without_us(&all, Instant::now())).filter(|w| !w.is_empty()).into();
            }
            if m["text"] == "" {
                return Some(m);
            }
            let mut left = said.without_us(&m, Instant::now());
            // Misheard, but nobody was speaking. A short "stop" is easily taken for less than it was.
            if above(&m).is_some_and(|v| v < if ends(&left) { -1.0 } else { 0.0 }) {
                left.clear();
            }
            // The first scrap of an echo is easily heard as "wait" or "no", so those count when they are heard twice; "stop" at once.
            let (had, new) = (said.short, ends(&left));
            said.short = new;
            if self.talking() && !left.is_empty() && plain(&m) {
                self.soften();
            }
            if self.talking() && new && (had || m["t"] == "clause" || words(&left).iter().any(|w| w == "stop")) {
                self.hush();
            }
            left
        };
        if left.is_empty() && m["whole"].is_null() {
            return None;
        }
        m["text"] = left.into();
        Some(m)
    }

    /// Whether these words, which weren't recognised as ours, may still be: misheard. "Stop" is not.
    pub fn maybe(&self, text: &str) -> bool {
        self.lately() && !ends(text)
    }

    /// Whether what is heard now can still be what we said: the recogniser runs behind.
    pub fn lately(&self) -> bool {
        let said = self.said.lock().unwrap();
        self.talking() || said.words.last().is_some_and(|w| w.0.elapsed() < said.late + Duration::from_secs(3))
    }

    /// The program that speaks has connected.
    pub fn joined(&self, to: mpsc::UnboundedSender<Value>) {
        let mut p = self.part.lock().unwrap();
        let _ = to.send(json!({"t": "voice", "name": self.kept.lock().unwrap().voice}));
        for v in p.waiting.drain(..) {
            let _ = to.send(v);
        }
        p.to = Some(to);
    }

    /// It has gone: idle for long enough, or broken.
    pub fn left(&self, app: &App, muted: bool) {
        self.part.lock().unwrap().to = None;
        self.quiet();
        if self.taken.swap(false, Ordering::SeqCst) {
            app.show(json!({"t": "clone", "state": ""}));
            self.ear(json!({"t": "mic", "on": !muted}));
        }
    }

    fn quiet(&self) {
        if self.talking.swap(false, Ordering::SeqCst) && !self.loud.load(Ordering::SeqCst) {
            self.duck(false);
        }
    }

    /// What it reports. `muted`: the user has the microphone off.
    pub fn message(&self, app: &App, m: &Value, muted: bool) {
        match m["t"].as_str().unwrap_or_default() {
            "ready" => {
                let v = m["voices"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(Into::into)).collect();
                self.part.lock().unwrap().ready = true;
                self.voices.send_replace(Some(Ok(v)));
            }
            "saying" => {
                self.said.lock().unwrap().add(Instant::now(), m["text"].as_str().unwrap_or_default());
            }
            "quiet" => self.quiet(),
            "voice" => {
                let _ = self.keep(|k| k.voice = m["name"].as_str().unwrap_or_default().into());
            }
            "clone" => {
                // What they read out is no request, and neither is hearing it again.
                let ours = matches!(m["state"].as_str(), Some("recording" | "playing"));
                if self.taken.swap(ours, Ordering::SeqCst) != ours {
                    self.ear(json!({"t": "mic", "on": !ours && !muted}));
                }
                app.show(m.clone());
            }
            "clone_level" => app.show(m.clone()),
            "error" => {
                let why = m["detail"].as_str().unwrap_or("speaking failed");
                let mut p = self.part.lock().unwrap();
                if p.ready {
                    eprintln!("dive: {why}");
                } else {
                    p.why = why.into();
                }
            }
            _ => {}
        }
    }

    /// From the panel: record, stop, play, use, delete, close.
    pub fn panel(&self, what: &str) {
        self.send(json!({"t": "clone", "do": what}));
    }

    // -- what the model can call ----------------------------------------------------------------------------------------
    pub async fn turn(&self, on: bool) -> Result<Value> {
        if on {
            self.there().await?;
        }
        self.keep(|k| k.on = on)?;
        if !on {
            self.hush();
            return Ok(Value::Null);
        }
        Ok(HOW.into())
    }

    /// The voices there are, once the program that speaks is up.
    async fn there(&self) -> Result<Vec<String>> {
        self.wake(&mut self.part.lock().unwrap());
        let mut v = self.voices.subscribe();
        match tokio::time::timeout(Duration::from_secs(30), v.wait_for(|v| v.is_some())).await {
            Ok(Ok(v)) => v.clone().unwrap_or(Ok(vec![])).map_err(|e| anyhow!(e)),
            _ => bail!("the program that speaks takes over 30 s to start"),
        }
    }

    /// The panel in which the user records their voice.
    pub async fn open(&self) -> Result<Value> {
        self.there().await?;
        self.panel("open");
        Ok(Value::Null)
    }

    /// Takes the voice of that name, and tells which there are.
    pub async fn voice(&self, name: &str) -> Result<Value> {
        let all = self.there().await?;
        if !name.is_empty() {
            let Some(one) = all.iter().find(|v| v.eq_ignore_ascii_case(name.trim())) else { bail!("there is no voice {name:?}, only {}{}", all.join(", "), if all.iter().any(|v| v == "mine") { "" } else { "; clone() makes \"mine\", their own" }) };
            self.keep(|k| k.voice = one.clone())?;
            self.send(json!({"t": "voice", "name": one}));
        }
        Ok(all.into())
    }
}

/// Whether it was on when the core last ran, for the instructions.
pub fn remembered() -> bool {
    Speech::default().on()
}

/// Told when it is switched on, and with the instructions while it is: nobody else has to read it.
pub const HOW: &str = "Your words are now spoken as well as written, and they may not see the screen: end each job with a short sentence that says what came of it, in words that sound right aloud.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn our_own_words_are_taken_out_of_what_is_heard() {
        let said = words("I found four flights. The cheapest one leaves on Sunday morning at 7:45, and the quickest one on Monday evening.");
        let left = |heard: &str| others(heard, &said, 0.8);
        for ours in ["I found four flights", "the cheapest one leaves on Sunday morning at seven forty five", "the cheap one leaves on some day morning at", "Watch it found 4 flights the cheapest", "one leaves", "I found for flights and the cheapest one of these"] {
            assert_eq!(left(ours), "", "{ours}");
        }
        assert_eq!(left("I found four flights no not that one leaves on Sunday"), "no not that");
        assert_eq!(others("to Thursday and at three and an animal joined my phone", &words("The meeting moved to Thursday at three, and Anna will join by phone."), 0.8), "", "through the leavings of the echo");
        assert_eq!(left("the cheapest one leaves on Sunday stop"), "stop");
        assert!(alike("flight", "flights") && alike("join", "joined") && !alike("stop", "shop") && !alike("one", "own") && !alike("page", "may"));
        assert_eq!(left("I found four flights the open the second page instead please leaves on Sunday morning"), "open the second page instead please");
        assert_eq!(left("open the second page"), "open the second page");
        assert_eq!((left("this one"), left("no one")), ("".into(), "no one".into()), "a scrap of the cheapest one, and theirs");
        assert_eq!(left("Sunday leaves flights"), "Sunday leaves flights", "another order");
        assert_eq!(left("What you're saying"), "What you're saying");
        assert_eq!(words("It costs 3.50, at a quarter past seven"), words("it costs three fifty at a quarter past 7"));
    }

    #[test]
    fn only_what_is_heard_while_we_speak_is_ours() {
        let (t, s) = (Instant::now() + Duration::from_secs(100), Duration::from_secs_f64);
        let mut said = Said::default();
        for (i, w) in "Shall I take the first one, or the second one?".split(' ').enumerate() {
            said.add(t + s(0.25 * i as f64), w);
        }
        let ours = |said: &mut Said, m: &Value, now: Instant| said.without_us(m, now).is_empty();
        let clause = |text: &str, end: u64, lag: u64| json!({"t": "clause", "text": text, "end_ms": end, "lag_ms": lag});
        assert!(ours(&mut said, &clause("the first one or the second one", 2400, 300), t + s(2.9)));
        assert!(ours(&mut said, &clause("the second", 500, 8000), t + s(10.4)), "a busy computer hears late");
        assert!(!ours(&mut said, &clause("the second one", 600, 300), t + s(4.3)), "their answer");
        assert!(!ours(&mut said, &clause("the second one", 600, 8000), t + s(12.0)), "their answer, heard late");
        assert!(!ours(&mut said, &clause("no wait take the other", 1500, 300), t + s(2.0)), "over us");
        said.late = s(8.0);
        assert!(ours(&mut said, &json!({"t": "partial", "text": "take the thirst", "audio_ms": 900}), t + s(9.5)));
        assert!(!ours(&mut said, &json!({"t": "partial", "text": "open my mail", "audio_ms": 900}), t + s(2.0)));
    }

    #[test]
    fn what_rises_above_what_we_play_is_the_users() {
        let s = Speech { kept: Default::default(), ..Default::default() };
        s.said.lock().unwrap().add(Instant::now(), "It is raining in Accra now");
        let heard = |text: &str, over: Value| s.heard(json!({"t": "clause", "text": text, "end_ms": 900, "lag_ms": 100, "over": over})).map(|m| m["text"].as_str().unwrap().to_string());
        assert_eq!(heard("it is right", json!(-0.6)), None, "ours, misheard");
        assert_eq!(heard("it is right", json!(5.1)).as_deref(), Some("it is right"));
        assert_eq!(heard("it is right", Value::Null).as_deref(), Some("it is right"), "nothing plays, or it can't be told: the listener decides");
        assert_eq!(heard("is raining in Accra", json!(6.0)), None, "our words, at the time we say them");
        assert_eq!(heard("stop", json!(-0.6)).as_deref(), Some("stop"));
        assert_eq!(heard("stop", json!(-2.2)), None, "from \"instead\"");
        assert_eq!(heard("hold on", json!(0.4)).as_deref(), Some("hold on"), "not sure: the listener decides");
        assert!(plain(&json!({"over": 3.0})) && !plain(&json!({"over": 2.0})) && !plain(&json!({})));
    }

    #[test]
    fn each_word_of_an_answer_is_passed_on_once() {
        let mut f = Flow::default();
        let mut go = |m: Value| f.next(&m);
        assert_eq!(go(json!({"t": "say_delta", "text": "It is", "start": true})).unwrap(), json!({"t": "speak", "text": "It is", "start": true}));
        assert_eq!(go(json!({"t": "say_delta", "text": " open", "start": false})).unwrap()["text"], " open");
        assert_eq!(go(json!({"t": "say", "text": "It is open now."})).unwrap(), json!({"t": "speak", "text": " now.", "end": true}));
        assert_eq!(go(json!({"t": "say", "text": "It is open now.", "color": "red"})), None, "only another look");
        assert_eq!(go(json!({"t": "say", "text": "Sent."})).unwrap(), json!({"t": "speak", "text": "Sent.", "start": true, "end": true}));
        go(json!({"t": "say_delta", "text": "Let me lo", "start": true}));
        assert_eq!(go(json!({"t": "erase", "id": "say"})).unwrap()["t"], "hush");
        assert_eq!(go(json!({"t": "erase", "id": "board"})), None);
        assert_eq!(go(json!({"t": "say", "text": "Sent."})).unwrap()["start"], true);
        f.fresh = false;
        assert_eq!(f.next(&json!({"t": "say", "text": "Sent."})).unwrap()["start"], true, "the same answer to another request");
    }

    #[test]
    fn what_the_user_cut_in_on_stays_silent() {
        let mut f = Flow::default();
        f.next(&json!({"t": "say_delta", "text": "There are", "start": true}));
        f.cut = f.open;
        assert_eq!(f.next(&json!({"t": "say_delta", "text": " three", "start": false})), None);
        assert_eq!(f.next(&json!({"t": "say", "text": "There are three ways."})), None);
        assert_eq!(f.next(&json!({"t": "say", "text": "Stopped."})).unwrap()["text"], "Stopped.");
    }
}
