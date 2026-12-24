//! Answers said aloud, when the user wants that: hands what is written on the screen to `voice/dive_speak.py`, which it starts when there is
//! something to say, and keeps apart what we say from what the user says.
use crate::app::App;
use crate::paths;
use anyhow::{Result, bail};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{broadcast, mpsc, watch};

/// How long after they were said our own words can still come back through the microphone.
const ECHO: Duration = Duration::from_secs(4);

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
    child: Option<tokio::process::Child>,
}

pub struct Speech {
    kept: Mutex<Kept>,
    flow: Mutex<Flow>,
    part: Mutex<Part>,
    /// The voices there are, once it has said so.
    voices: watch::Sender<Option<Vec<String>>>,
    /// What was said aloud lately, and until when it may be heard.
    said: Mutex<Vec<(Instant, Vec<String>)>>,
    /// Something is being said, or about to be.
    talking: AtomicBool,
    /// The microphone belongs to the panel in which the user records their voice.
    taken: AtomicBool,
    at: Mutex<Option<(PathBuf, String)>>,
    /// To the voice part.
    ears: Mutex<Option<broadcast::Sender<Value>>>,
}

fn file() -> PathBuf {
    paths::data().join("speech.json")
}

fn words(text: &str) -> Vec<String> {
    crate::matching::norm(text).split_whitespace().map(Into::into).collect()
}

/// Whether what was heard is what we said: nearly all of its words are there, in the same order.
fn within(heard: &[String], said: &[String]) -> bool {
    let mut row = vec![0usize; heard.len() + 1];
    for s in said {
        let mut left = 0;
        for (i, h) in heard.iter().enumerate() {
            let above = row[i + 1];
            row[i + 1] = if h == s { left + 1 } else { above.max(row[i]) };
            left = above;
        }
    }
    !heard.is_empty() && row[heard.len()] * 5 >= heard.len() * 4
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
        Speech { kept: Mutex::new(kept), flow: Default::default(), part: Default::default(), voices: watch::channel(None).0, said: Default::default(), talking: AtomicBool::new(false), taken: AtomicBool::new(false), at: Default::default(), ears: Default::default() }
    }
}

impl Speech {
    /// Follows what is shown on the screen, for as long as the core runs.
    pub fn start(app: &Arc<App>, sock: PathBuf, token: String, ears: broadcast::Sender<Value>) {
        let me = &app.speech;
        *me.at.lock().unwrap() = Some((sock, token));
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
        if p.to.is_some() || p.child.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None))) {
            return;
        }
        let Some((sock, token)) = self.at.lock().unwrap().clone() else { return };
        let repo = paths::repo();
        let python = std::env::var_os("DIVE_SPEAK_PYTHON").map_or_else(|| repo.join("stt/.venv/bin/python"), Into::into);
        match tokio::process::Command::new(python).arg(repo.join("voice/dive_speak.py")).env("DIVE_SOCK", sock).env("DIVE_TOKEN", token).stdin(std::process::Stdio::null()).kill_on_drop(true).spawn() {
            Ok(c) => p.child = Some(c),
            Err(e) => {
                p.waiting.clear();
                eprintln!("dive: voice/dive_speak.py: {e}");
            }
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

    /// Whether these heard words are our own, coming back from the speakers. `clean`: the echo filter knows the room, so what little is left
    /// (one or two words, such as "stop") is rather the user's.
    pub fn own(&self, heard: &str, clean: bool) -> bool {
        let now = Instant::now();
        let mut said = self.said.lock().unwrap();
        said.retain(|s| s.0 > now);
        let heard = words(heard);
        if said.is_empty() || clean && heard.len() < 3 {
            return false;
        }
        within(&heard, &said.iter().flat_map(|s| s.1.clone()).collect::<Vec<_>>())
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
    pub fn left(&self, app: &App, loud: bool, muted: bool) {
        self.part.lock().unwrap().to = None;
        self.voices.send_replace(None);
        self.quiet(loud);
        if self.taken.swap(false, Ordering::SeqCst) {
            app.show(json!({"t": "clone", "state": ""}));
            self.ear(json!({"t": "mic", "on": !muted}));
        }
    }

    fn quiet(&self, loud: bool) {
        // A video may still be playing, and then the filter stays.
        if self.talking.swap(false, Ordering::SeqCst) && !loud {
            self.duck(false);
        }
    }

    /// What it reports. `loud`: something else is playing; `muted`: the user has the microphone off.
    pub fn message(&self, app: &App, m: &Value, loud: bool, muted: bool) {
        match m["t"].as_str().unwrap_or_default() {
            "ready" => {
                let v = m["voices"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(Into::into)).collect();
                self.voices.send_replace(Some(v));
            }
            "saying" => {
                let text = m["text"].as_str().unwrap_or_default();
                let w = words(text);
                let long = Duration::from_millis(500 * w.len() as u64) + ECHO;
                self.said.lock().unwrap().push((Instant::now() + long, w));
            }
            "quiet" => self.quiet(loud),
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
                eprintln!("dive: {}", m["detail"].as_str().unwrap_or("speaking failed"));
                self.quiet(loud);
            }
            _ => {}
        }
    }

    /// From the panel: record, stop, play, use, delete, close.
    pub fn panel(&self, what: &str) {
        self.send(json!({"t": "clone", "do": what}));
    }

    // -- what the model can call ----------------------------------------------------------------------------------------
    pub fn turn(&self, on: bool) -> Result<Value> {
        self.keep(|k| k.on = on)?;
        if !on {
            self.hush();
            return Ok(Value::Null);
        }
        self.wake(&mut self.part.lock().unwrap());
        Ok(HOW.into())
    }

    /// Takes the voice of that name, and tells which there are.
    pub async fn voice(&self, name: &str) -> Result<Value> {
        self.wake(&mut self.part.lock().unwrap());
        let mut v = self.voices.subscribe();
        let all = match tokio::time::timeout(Duration::from_secs(30), v.wait_for(|v| v.is_some())).await {
            Ok(Ok(v)) => v.clone().unwrap_or_default(),
            _ => bail!("the program that speaks didn't start"),
        };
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
        assert!(within(&words("meeting moved to thursday at three"), &said));
        assert!(within(&words("the meeting moved to Thursday at tree and Anna will join"), &said), "one misheard word");
        assert!(!within(&words("open the meeting on thursday and send it"), &said));
        assert!(!within(&words("three phone Thursday"), &said), "another order");
        assert!(!within(&[], &said));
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
