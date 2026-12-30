//! Listens along with the user: a warm model of its own reads what has been said so far, while they are still talking, and
//! judges from its meaning whether it is for us and whether what is running should halt.
use crate::engine::{self, Cmd, Engine, Msg};
use crate::record;
use crate::settings::{Choice, Provider};
use anyhow::{Result, bail};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Heard {
    /// For us, and the running work should halt now.
    Stop,
    /// For us, and there is something to begin on, though more may be coming.
    Go,
    You,
    Room,
    More,
}

struct Worker {
    engine: Engine,
    out: mpsc::UnboundedReceiver<Msg>,
    used: u32,
}

impl Heard {
    pub fn ours(self) -> bool {
        matches!(self, Heard::Stop | Heard::Go | Heard::You)
    }
}

/// One utterance as it grows.
#[derive(Default)]
struct Utterance {
    /// Some of it was clearly for us.
    ours: bool,
    id: u64,
    /// Newest text already judged, with its verdict.
    judged: String,
    heard: Option<Heard>,
    /// What was asked about it: the words without "um" and what was going on, with the verdict once it is there.
    seen: Vec<(String, Option<Heard>)>,
}

/// Sounds that say nothing, so with one more of them a sentence means what it meant.
const NOISE: [&str; 11] = ["um", "uh", "umm", "uhm", "hmm", "mm", "mhm", "erm", "ah", "er", "huh"];

/// `text` without the sounds that say nothing.
pub fn plainly(text: &str) -> String {
    text.split_whitespace().filter(|w| !NOISE.contains(&w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase().as_str())).collect::<Vec<_>>().join(" ")
}

pub struct Ear {
    choice: Arc<Choice>,
    /// Several, so a longer version of the sentence doesn't wait for the answer about the shorter one.
    workers: Vec<Arc<tokio::sync::Mutex<Option<Worker>>>>,
    now: Mutex<Utterance>,
    /// Counts what has been handed in, so words that are already outdated aren't judged.
    asked: AtomicU64,
    pub on: std::sync::atomic::AtomicBool,
    pub last_ms: AtomicU64,
    /// The last try found no listener that could answer.
    pub down: std::sync::atomic::AtomicBool,
}

const SURE: &str = "\nLook again, now that the sentence is over: on `stop` the whole job is thrown away, on `room` it goes on. A plain order to halt, with nobody else spoken to, is for the assistant, also in the middle of other talk. So is anything against what it is doing. Words to or about a person, or that carry on the talk around it, are room. Words about something other than its work, such as the sound, the light or the food, don't end it either: you if it could see to them, else room.";

/// How long a verdict may take. The service has slow minutes, with 4 to 6 seconds each; giving up then loses them all, and costs a new process every time.
const PATIENCE: Duration = Duration::from_secs(9);

/// The engine is replaced now and then, so whatever it gathers over a long day goes with it.
const RENEW_AFTER: u32 = 150;

impl Ear {
    pub fn new(choice: Choice) -> Ear {
        // Each is a process of its own, and Antigravity's takes about 300 MB.
        let n = if choice.provider == Provider::Gemini { 2 } else { 3 };
        Ear { choice: choice.into(), workers: (0..n).map(|_| Default::default()).collect(), now: Default::default(), asked: Default::default(), on: false.into(), last_ms: Default::default(), down: false.into() }
    }

    pub async fn start(&self) -> Result<()> {
        let all = futures_util::future::join_all((0..self.workers.len()).map(|i| self.renew(i))).await;
        // One is enough to go on with; the others are tried again when they are needed.
        self.on.store(true, Ordering::Relaxed);
        let mut first = Ok(());
        for r in all {
            match r {
                Ok(()) => return Ok(()),
                e => first = first.and(e),
            }
        }
        first
    }

    async fn renew(&self, i: usize) -> Result<()> {
        *self.workers[i].lock().await = Some(open(&self.choice).await?);
        Ok(())
    }

    /// The verdict on `text`, the words of utterance `utt` so far. None when no model is there to judge.
    /// With `newest`, it is dropped (None) if more words arrive before its turn comes.
    pub async fn judge(&self, utt: u64, doing: &str, text: &str, newest: bool) -> Option<Heard> {
        if !self.on.load(Ordering::Relaxed) {
            return None;
        }
        let t = Instant::now();
        // What was said and shown before is told with how long ago that was, which changes by itself.
        let key = format!("{}\n{}", doing.split("\nLately:").next().unwrap_or_default(), crate::matching::norm(&plainly(text)));
        if newest && utt > 0 {
            let mut n = self.now.lock().unwrap();
            if n.id < utt {
                *n = Utterance { id: utt, ..Default::default() };
            }
            if n.id == utt {
                if let Some(had) = n.seen.iter().find(|s| s.0 == key).map(|s| s.1) {
                    if had.is_some() && text.len() >= n.judged.len() && had != Some(Heard::More) {
                        (n.judged, n.heard) = (text.into(), had);
                    }
                    return had;
                }
                n.seen.push((key.clone(), None));
            }
        }
        // Not asked after all, so the same words may be again.
        let forget_it = || self.now.lock().unwrap().seen.retain(|s| s.0 != key || s.1.is_some());
        let mine = self.asked.fetch_add(1, Ordering::SeqCst) + 1;
        let msg = format!("Doing: {}\nNow: \"{text}\"", if doing.is_empty() { "nothing" } else { doing });
        let give_up = tokio::time::Instant::now() + PATIENCE;
        let mut w = loop {
            let free = futures_util::future::select_all(self.workers.iter().map(|w| Box::pin(w.clone().lock_owned())));
            let mut w = tokio::select! {
                (w, ..) = free => w,
                _ = tokio::time::sleep_until(give_up) => {
                    self.down.store(true, Ordering::Relaxed);
                    forget_it();
                    return None;
                }
            };
            if w.is_some() {
                break w;
            }
            // It failed to start; this keeps it out of the way while it is tried again.
            let choice = self.choice.clone();
            tokio::spawn(async move {
                *w = open(&choice).await.ok();
                if w.is_none() {
                    tokio::time::sleep(Duration::from_secs(5)).await;
                }
            });
        };
        if newest && self.asked.load(Ordering::SeqCst) != mine {
            forget_it();
            return None;
        }
        record::since("listener: waited its turn", t, Value::Null);
        let asked = Instant::now();
        let heard = match w.as_mut() {
            Some(x) => match tokio::time::timeout(PATIENCE, ask(x, &msg)).await {
                Ok(h) => h.ok(),
                Err(_) => None,
            },
            None => None,
        };
        // Each sentence is judged on its own: earlier verdicts sway later ones. The worker is made ready again
        // after the answer is out; one that is out of step or gone is replaced, and this sentence let through.
        let choice = self.choice.clone();
        tokio::spawn(async move {
            let fresh = match w.as_mut() {
                Some(x) if heard.is_some() && x.used < RENEW_AFTER => forget(x).await,
                _ => false,
            };
            if !fresh {
                *w = open(&choice).await.ok();
            }
        });
        let Some(heard) = heard else {
            record::failed("listener", json!({"utt": utt, "after": asked.elapsed().as_millis() as u64}));
            forget_it();
            return None;
        };
        record::since("listener: model", asked, json!({"utt": utt, "as": format!("{heard:?}")}));
        self.down.store(false, Ordering::Relaxed);
        self.last_ms.store(t.elapsed().as_millis() as u64, Ordering::Relaxed);
        let mut n = self.now.lock().unwrap();
        // Typed words (0) come whole; there is nothing to remember about them.
        if n.id < utt {
            *n = Utterance { id: utt, ..Default::default() };
        }
        // Answers can overtake each other; the one about the longest text counts.
        n.ours |= n.id == utt && matches!(heard, Heard::You | Heard::Go);
        if let Some(s) = n.seen.iter_mut().find(|s| s.0 == key) {
            s.1 = Some(heard);
        }
        if n.id == utt && text.len() >= n.judged.len() {
            n.judged = text.into();
            // "Too early to tell" about more words doesn't undo what was already clear.
            if heard != Heard::More || n.heard.is_none() {
                n.heard = Some(heard);
            }
        }
        Some(heard)
    }

    /// Asked again before the work is ended for it: is it really meant to stop? Nothing goes on meanwhile, so there is no hurry of a second.
    pub async fn sure(&self, utt: u64, doing: &str, text: &str) -> Option<Heard> {
        self.judge(utt, &format!("{doing}{SURE}"), text, false).await
    }

    /// They called us by name, so nobody needs to judge whom these words are for. `on`: there is something to begin with.
    pub fn named(&self, utt: u64, text: &str, on: bool) -> Heard {
        let v = if on { Heard::Go } else { Heard::You };
        let mut n = self.now.lock().unwrap();
        if n.id < utt {
            *n = Utterance { id: utt, ..Default::default() };
        }
        n.ours |= n.id == utt;
        if n.id == utt && text.len() >= n.judged.len() {
            (n.judged, n.heard) = (text.into(), Some(v));
        }
        v
    }

    /// The verdict on exactly these words, if they were judged while they were being said.
    pub fn judged(&self, utt: u64, text: &str) -> Option<Heard> {
        let n = self.now.lock().unwrap();
        (utt > 0 && n.id == utt && n.judged == text).then_some(n.heard).flatten()
    }

    /// Whether any part of the utterance was taken for us.
    pub fn ours(&self, utt: u64) -> bool {
        let n = self.now.lock().unwrap();
        n.id == utt && n.ours
    }

    /// What is already known about an utterance that is still going.
    pub fn known(&self, utt: u64) -> Option<Heard> {
        let n = self.now.lock().unwrap();
        (n.id == utt).then_some(n.heard).flatten()
    }
}

async fn open(choice: &Choice) -> Result<Worker> {
    let (engine, out) = engine::start(engine::Spec { choice: choice.clone(), system: include_str!("ear.txt").into(), token: None, over: Default::default() }).await?;
    let mut w = Worker { engine, out, used: 0 };
    // The first answer opens the connection, so the first real one is quick.
    tokio::time::timeout(Duration::from_secs(25), ask(&mut w, "Doing: nothing\nNow: \"hello\"")).await??;
    Ok(w)
}

/// Empties the conversation, without a model.
async fn forget(w: &mut Worker) -> bool {
    matches!(tokio::time::timeout(Duration::from_secs(3), send(w, Cmd::Clear)).await, Ok(Ok(_)))
}

async fn ask(w: &mut Worker, msg: &str) -> Result<Heard> {
    w.used += 1;
    match send(w, Cmd::User(msg.into())).await?.trim().to_lowercase().trim_end_matches('.') {
        "stop" => Ok(Heard::Stop),
        "go" => Ok(Heard::Go),
        "you" => Ok(Heard::You),
        "room" => Ok(Heard::Room),
        "more" => Ok(Heard::More),
        _ => bail!("the listener gave no verdict"),
    }
}

/// What the engine writes in answer.
async fn send(w: &mut Worker, c: Cmd) -> Result<String> {
    // What is left of an answer nobody waited for is not this one.
    while w.out.try_recv().is_ok() {}
    w.engine.send(c)?;
    let mut text = String::new();
    while let Some(m) = w.out.recv().await {
        match m {
            Msg::Event(m) => {
                text += m["event"]["delta"]["text"].as_str().unwrap_or_default();
                if m["type"] == "result" {
                    record::tokens("listener", &m["usage"]);
                    if m["is_error"] == true {
                        bail!("the listener failed: {}", m["result"].as_str().unwrap_or("no reason given"));
                    }
                    return Ok(text);
                }
            }
            Msg::Gone(why) => bail!("{why}"),
            Msg::Call { .. } => bail!("the listener has no tools"),
        }
    }
    bail!("the listener stopped")
}
