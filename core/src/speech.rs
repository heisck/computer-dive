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

/// How long after they were said our own words can still arrive at the microphone: the way through the speakers and the room.
const ECHO: Duration = Duration::from_millis(600);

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

/// Its words. Numbers count as one and the same: "at three" comes back as "at 3", and "3:45" as "quarter to four" at worst.
fn words(text: &str) -> Vec<String> {
    const NUMBERS: &str = " zero one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen nineteen twenty thirty forty fifty sixty seventy eighty ninety hundred thousand million first second third ";
    let mut all: Vec<String> = vec![];
    for w in crate::matching::norm(text).split_whitespace() {
        let w = if w.contains(|c: char| c.is_ascii_digit()) || NUMBERS.contains(&format!(" {w} ")) { "#" } else { w };
        if w != "#" || all.last().is_none_or(|l| l != "#") {
            all.push(w.into());
        }
    }
    all
}

/// What was said aloud lately, and when.
#[derive(Default)]
struct Said {
    /// From when, until when (None: still being said), and the words.
    pieces: Vec<(Instant, Option<Instant>, Vec<String>)>,
    /// How far the recogniser was behind the last time it told: seconds on a busy computer.
    late: Duration,
}

impl Said {
    fn end(&mut self, now: Instant) {
        if let Some(p) = self.pieces.last_mut() {
            p.1.get_or_insert(now);
        }
    }

    fn begin(&mut self, now: Instant, text: &str) {
        self.end(now);
        self.pieces.retain(|p| p.1.is_none_or(|t| now - t < Duration::from_secs(60)));
        self.pieces.push((now, None, words(text)));
    }

    /// Whether this partial or clause is our own voice coming back: its words are ours, and they were spoken while we spoke. An answer that
    /// repeats our words ("the first one or the second?" – "the second") is spoken after us. `clean`: the echo filter knows the room, so what
    /// little is left (one or two words, such as "stop") is rather the user's.
    fn ours(&mut self, m: &Value, clean: bool, now: Instant) -> bool {
        let ms = |k: &str| m[k].as_u64().map(Duration::from_millis);
        let heard = words(m["text"].as_str().unwrap_or_default());
        let whole = m["t"] == "clause";
        if let Some(l) = ms("lag_ms") {
            self.late = l;
        }
        if heard.is_empty() || self.pieces.is_empty() || clean && heard.len() < 3 {
            return false;
        }
        // A partial doesn't tell how old it is.
        let last = if whole { now - ms("lag_ms").unwrap_or_default() } else { now };
        let first = last - ms("end_ms").or(ms("audio_ms")).unwrap_or_default() - if whole { Duration::ZERO } else { self.late.max(Duration::from_secs(1)) };
        let over = |p: &Option<Instant>| p.map_or(now, |t| t + ECHO);
        if whole && self.pieces.last().is_some_and(|p| over(&p.1) < last) {
            return false;
        }
        let said: Vec<_> = self.pieces.iter().filter(|p| p.0 < last && over(&p.1) > first).flat_map(|p| p.2.clone()).collect();
        // What is only heard in part is not worth falling silent for, unless it is clearly something else.
        within(&heard, &said, if whole { 0.8 } else { 0.6 })
    }
}

/// Whether what was heard is what we said: nearly all of its words are there, in the same order.
fn within(heard: &[String], said: &[String], share: f64) -> bool {
    let mut row = vec![0usize; heard.len() + 1];
    for s in said {
        let mut left = 0;
        for (i, h) in heard.iter().enumerate() {
            let above = row[i + 1];
            row[i + 1] = if h == s { left + 1 } else { above.max(row[i]) };
            left = above;
        }
    }
    !heard.is_empty() && row[heard.len()] as f64 >= heard.len() as f64 * share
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
            "erase" if m["id"].is_null() || m["id"] == "say" => {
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

    fn silence(&self) {
        let mut p = self.part.lock().unwrap();
        p.waiting.retain(|v| v["t"] != "speak");
        if let Some(to) = &p.to {
            let _ = to.send(json!({"t": "hush"}));
        }
    }

    /// A voice is heard while we speak: we wait, until it turns out to be words (then `hush`) or nothing.
    pub fn hold(&self, on: bool) {
        if self.talking()
            && let Some(to) = &self.part.lock().unwrap().to
        {
            let _ = to.send(json!({"t": "hold", "on": on}));
        }
    }

    /// Whether what the voice part tells is only ourselves, see `Said::ours`.
    pub fn own(&self, m: &Value, clean: bool) -> bool {
        self.said.lock().unwrap().ours(m, clean, Instant::now())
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
        self.said.lock().unwrap().end(Instant::now());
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
                self.said.lock().unwrap().begin(Instant::now(), m["text"].as_str().unwrap_or_default());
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
    fn our_own_words_are_known_again() {
        let said = words("The meeting moved to Thursday at three, and Anna will join by phone.");
        assert!(within(&words("meeting moved to thursday at three"), &said, 0.8));
        assert!(within(&words("the meeting moved to Thursday at tree and Anna will join"), &said, 0.8), "one misheard word");
        assert!(!within(&words("open the meeting on thursday and send it"), &said, 0.8));
        assert!(!within(&words("three phone Thursday"), &said, 0.8), "another order");
        assert!(!within(&[], &said, 0.8));
        assert_eq!(words("It costs 3.50, at a quarter past seven"), words("it costs three fifty at a quarter past 7"));
    }

    #[test]
    fn only_what_is_heard_while_we_speak_is_ours() {
        let (t, s) = (Instant::now() + Duration::from_secs(100), Duration::from_secs_f64);
        let mut said = Said::default();
        said.begin(t, "Shall I take the first one,");
        said.begin(t + s(1.5), "or the second one?");
        said.end(t + s(2.5));
        let clause = |text: &str, end: u64, lag: u64| json!({"t": "clause", "text": text, "end_ms": end, "lag_ms": lag});
        assert!(said.ours(&clause("the first one or the second one", 2400, 300), false, t + s(2.9)));
        assert!(said.ours(&clause("or the second one", 1000, 8000), false, t + s(10.6)), "a busy computer hears late");
        assert!(!said.ours(&clause("the second one", 600, 300), false, t + s(4.2)), "their answer");
        assert!(!said.ours(&clause("the second one", 600, 8000), false, t + s(12.0)), "their answer, heard late");
        assert!(!said.ours(&clause("no wait take the other", 1500, 300), false, t + s(2.0)), "over us");
        assert!(!said.ours(&clause("the second", 400, 300), true, t + s(2.7)), "the filter leaves nothing of us");
        said.late = s(8.0);
        assert!(said.ours(&json!({"t": "partial", "text": "take the first", "audio_ms": 900}), false, t + s(9.5)));
        assert!(!said.ours(&json!({"t": "partial", "text": "open my mail", "audio_ms": 900}), false, t + s(2.0)));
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
