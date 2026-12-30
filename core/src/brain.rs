//! The model: one warm engine (an AI CLI, or a server) that keeps the conversation. Actions start while it is still writing them.
use crate::app::{App, Out};
use crate::coach::{self, Lookout, Sight};
use crate::ear::Heard;
use crate::engine::{self, Cmd, Engine, Msg};
use crate::live::{Code, Done, Live};
use crate::prompt;
use crate::settings::Choice;
use crate::debug;
use anyhow::{Result, bail};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tokio::sync::{mpsc, watch};

/// One program: fed by the token stream, finished when its actions are.
struct Run {
    feed: mpsc::UnboundedSender<Value>,
    parser: Mutex<Code>,
    so_far: Arc<Done>,
    done: watch::Receiver<Option<Value>>,
}

/// How a request begins that is made again after the service failed.
const FAILED: &str = "(The AI service failed for a moment";

/// Told when all of a sentence had been passed on before it was over.
pub const THAT_WAS_IT: &str = "(That was the whole sentence.)";
/// Half a sentence that comes in while the model is at a job waits for the rest, so that it is woken once, with all of it.
/// It goes as it is once no new word has come for so long, or after so long at the most.
const HALF_PAUSE: std::time::Duration = std::time::Duration::from_millis(1500);
const HALF_LONGEST: std::time::Duration = std::time::Duration::from_secs(4);

#[derive(Default)]
struct Turn {
    asked: Option<Instant>,
    /// When the model was given it: until then only we were busy with it.
    given: Option<f64>,
    first_act: Option<f64>,
    acts: Vec<Value>,
    text: String,
    /// What a program told them last, `done("…")` say.
    told_them: String,
    /// How much of `text` the user has been shown.
    shown: usize,
    ok: bool,
    /// Messages from the user that went into it, and whether the last one was a finished sentence.
    asks: u32,
    /// The program itself ended it.
    over: bool,
    /// The last program said that the job is done, though the model was asked once more, for a picture say.
    done: bool,
    /// Times the model was asked.
    steps: u32,
    /// How many of the messages the answer now being written takes in, and how many the next one will.
    heard: u32,
    told: u32,
    /// Something new from the user came with this step, so its words may be the answer.
    new: bool,
    whole: bool,
    /// Something other than `act` was part of it, which a replay couldn't repeat.
    mixed: bool,
    /// The page it started on.
    page: String,
    /// Where the time went, in ms: steps, waits, and looks at the screen after a program.
    acting: u64,
    waiting: u64,
    looking: u64,
}

/// The step the model is at.
struct Clock {
    /// Since when it has what it needs.
    from: Instant,
    /// It has, and hasn't answered in full yet.
    given: bool,
    /// When its answer began, and when the first of it was of use: until then it thinks.
    began: Option<Instant>,
    wrote: Option<Instant>,
}

/// From here on what it has thought about the beginning of a sentence is worth keeping, if the rest only adds to it.
const WORTH_KEEPING: std::time::Duration = std::time::Duration::from_millis(1000);

/// What the user set it to do.
struct Goal {
    text: String,
    /// They are still saying it.
    unfinished: bool,
    /// Something else was heard since.
    more: bool,
    /// The same in two or three words, under the icon.
    label: String,
}

pub struct Brain {
    app: Arc<App>,
    pub choice: Choice,
    token: String,
    engine: Mutex<Option<Engine>>,
    runs: Mutex<HashMap<String, Arc<Run>>>,
    /// The last call that came to us before we saw it being written, and so is running already.
    early: Mutex<String>,
    /// Keeps parallel `act` calls in the order they were written.
    order: Arc<tokio::sync::Mutex<()>>,
    turn: Mutex<Turn>,
    pub busy: watch::Sender<bool>,
    notes: Mutex<Vec<String>>,
    /// The same, for what quotes pages and apps, whose words must not pass for the user's.
    done: Mutex<Vec<String>>,
    history: Mutex<Vec<(String, String)>>,
    /// How often in a row the service has failed.
    refused: AtomicU32,
    /// The last message that wasn't about a failure, and what came of the last turn.
    asked: Mutex<String>,
    went: Mutex<crate::timed::Went>,
    /// What it did for the user lately and how that ended, without remarks that turned out to be nothing for it.
    jobs: Mutex<Vec<(String, String)>>,
    /// The programs last run and what came of them, for the model when it begins afresh.
    recent: Mutex<String>,
    /// The instructions the engine was started with.
    system: Mutex<String>,
    /// The conversation is being emptied, and what the engine says until that is done is nobody's turn.
    clearing: AtomicBool,
    generation: AtomicU64,
    context: AtomicU64,
    halting: AtomicBool,
    /// The model has the current request (before that, only we are busy with it).
    sent: AtomicBool,
    /// Something was said to it while a turn was running.
    added: AtomicBool,
    /// The engine is running.
    alive: AtomicBool,
    /// The user said more while an action was running: the model should hear it now, not after the page has come to rest.
    more: tokio::sync::Notify,
    /// Half a sentence not yet passed on, since when, and when a word for us last came.
    half: Mutex<Option<(String, Instant)>>,
    grew: Mutex<Instant>,
    /// Runs the model's programs.
    live: std::sync::OnceLock<Live>,
    /// The last program ended the job itself, so the engine needn't ask the model again.
    over: Arc<AtomicBool>,
    /// Every program that has begun and not ended, for `cancel` to reach.
    running: Mutex<Vec<Arc<Done>>>,
    /// Programs that go on by themselves while the model listens to the user.
    going: Mutex<Vec<Arc<Run>>>,
    /// How many programs are running now, and the sounds one of them has yet to see to.
    programs: AtomicUsize,
    sounds: Mutex<Vec<String>>,
    pub snap: tokio::sync::Notify,
    /// The model has something to answer.
    open: AtomicBool,
    /// The job in hand, until it is done or called off.
    goal: Mutex<Option<Goal>>,
    /// What was said, run and came of it since the last look back.
    job: Mutex<Job>,
    /// The kept programs the program engine knows, by the version of the book.
    kept: AtomicU64,
    /// What of it the model has been told in this conversation.
    told: Mutex<HashSet<String>>,
    /// Who follows a longer job, and what the coach has to say to the model.
    lookout: tokio::sync::Mutex<Option<Lookout>>,
    hints: Mutex<Vec<String>>,
    hinted: tokio::sync::Notify,
    /// Counts up whenever the model begins to think and whenever something comes of it.
    thought: AtomicU64,
    clock: Mutex<Clock>,
    /// What it was at when they broke in: the next message is no request of its own.
    broken: AtomicBool,
    /// Its turn is being ended only to be asked anew.
    again: AtomicBool,
    /// It has been asked and has begun on nothing yet.
    musing_only: AtomicBool,
    /// Counts up whenever a play is left to its program.
    outs: AtomicU64,
    /// The label says that it is thinking.
    musing: AtomicBool,
    coaching: AtomicBool,
    pub log: tokio::sync::broadcast::Sender<Value>,
}

/// A job as it went, for learning from it.
#[derive(Default)]
struct Job {
    lines: Vec<String>,
    typed: Vec<String>,
    programs: u32,
    acts: usize,
    /// Steps that took long.
    slow: Vec<String>,
    went: crate::learned::Went,
    /// A step failed, or the user spoke up after something had been done.
    rough: bool,
    /// Goes up with every line, so that who waits for quiet knows it is still quiet.
    n: u64,
    /// How many of the lines the lookout has seen.
    seen: usize,
    /// The model was sent back once to a job it had left undone.
    sent_back: bool,
    /// Kept programs that failed in it.
    broke: Vec<String>,
    /// How often in a row the lookout has called it stuck, whether a step has failed since the coach was asked, and how many programs there were then.
    stuck: u32,
    failed: bool,
    coached: Option<u32>,
}

impl Job {
    fn add(&mut self, l: String) {
        self.n += 1;
        self.lines.push(l.chars().take(5000).collect());
        // How it began and how it ended tell the most.
        while self.lines.iter().map(String::len).sum::<usize>() > 60_000 && self.lines.len() > 8 {
            self.lines.remove(4);
            self.seen = self.seen.saturating_sub(1);
        }
    }

    fn came_to(&mut self, log: &str) {
        self.add(format!("came to:\n{log}"));
        if !self.slow.is_empty() {
            let slow = std::mem::take(&mut self.slow);
            self.add(format!("[slow steps: {}]", slow.join("; ")));
        }
    }

    /// What has happened since the lookout was last told, each thing cut short.
    fn news(&mut self) -> String {
        let new: Vec<String> = self.lines[self.seen.min(self.lines.len())..].iter().map(|l| if l.len() > 900 && !l.starts_with(AT_THE_END) { format!("{} … {}", &l[..l.floor_char_boundary(500)], &l[l.ceil_char_boundary(l.len() - 350)..]) } else { l.clone() }).collect();
        self.seen = self.lines.len();
        new.join("\n\n")
    }

    /// The last programs in it and what came of them, each cut short.
    fn recent(&self) -> String {
        let mut last: Vec<String> = self.lines.iter().rev().filter(|l| l.starts_with("program:") || l.starts_with("came to:")).take(4).map(|l| l.chars().take(600).collect()).collect();
        last.reverse();
        last.join("\n")
    }

    /// Whether the coach is to be asked, now that it was called stuck. The lookout is quick to say so, and the coach is what costs the most: so it is when a
    /// step has failed or it is said twice in a row, and after advice only when that has had time to be of use.
    fn needs_coach(&mut self) -> bool {
        self.stuck += 1;
        let rested = self.coached.is_none_or(|n| self.programs >= n + 3);
        let yes = rested && (self.failed || self.stuck > 1);
        if yes {
            (self.stuck, self.failed, self.coached) = (0, false, Some(self.programs));
        }
        yes
    }

    /// One plain step, or one kept program that worked, teaches nothing new.
    fn worth(&self) -> bool {
        self.programs > 0 && (self.rough || self.programs > 1 || self.acts > 2)
    }
}

/// Whether a failure of the service may be over in a moment. A limit that is used up or a key that is wrong stays so until somebody sees to it.
fn passing(why: &str) -> bool {
    let why = why.to_lowercase();
    !["hit your", "usage limit", "quota", "credit", "billing", "key", "401", "403", "log in", "login"].iter().any(|w| why.contains(w))
}

const KEYS_LOST: &str = "(The user went to another window while keys were on their way, so the last of what was typed or pressed may not all have arrived: look at what is there before going on.)";
/// Letters that what is said of a step in the middle of a job stays under: the longest in the logs of December 2026 had 181.
const REMARK: usize = 240;
const AT_THE_END: &str = "[the screen at the end:";

/// How long it has to be quiet after a job before it is looked back on: what the user says about it comes right after.
const QUIET: std::time::Duration = std::time::Duration::from_secs(12);

/// Longest conversation kept before a fresh one starts with a summary; long contexts answer more slowly.
const ROTATE_AT: u64 = 60_000;
/// Once nobody is waiting, a shorter one is reason enough. Every request sends the whole conversation again, with every picture in it: at
/// this length the answer begins about 0.3 s later than in a fresh one.
const FRESH_AT: u64 = 30_000;

impl Brain {
    pub fn new(app: Arc<App>, choice: Choice, token: String) -> Arc<Brain> {
        app.sharp.store(choice.provider == crate::settings::Provider::Claude, Ordering::Relaxed);
        let brain = Arc::new(Brain {
            app,
            choice,
            token,
            engine: Default::default(),
            runs: Default::default(),
            early: Default::default(),
            order: Default::default(),
            turn: Default::default(),
            busy: watch::channel(false).0,
            notes: Default::default(),
            done: Default::default(),
            history: Default::default(),
            refused: Default::default(),
            asked: Default::default(),
            went: Default::default(),
            jobs: Default::default(),
            recent: Default::default(),
            system: Default::default(),
            clearing: Default::default(),
            generation: AtomicU64::new(0),
            context: AtomicU64::new(0),
            halting: Default::default(),
            sent: Default::default(),
            added: Default::default(),
            alive: Default::default(),
            more: Default::default(),
            half: Default::default(),
            grew: Mutex::new(Instant::now()),
            live: Default::default(),
            over: Default::default(),
            running: Default::default(),
            going: Default::default(),
            programs: Default::default(),
            sounds: Default::default(),
            snap: Default::default(),
            open: AtomicBool::new(false),
            goal: Default::default(),
            job: Default::default(),
            kept: Default::default(),
            told: Default::default(),
            lookout: Default::default(),
            hints: Default::default(),
            hinted: Default::default(),
            thought: Default::default(),
            musing: Default::default(),
            clock: Mutex::new(Clock { from: Instant::now(), given: false, began: None, wrote: None }),
            broken: Default::default(),
            musing_only: Default::default(),
            outs: Default::default(),
            again: Default::default(),
            coaching: Default::default(),
            log: tokio::sync::broadcast::channel(256).0,
        });
        crate::timed::start(Arc::downgrade(&brain));
        brain
    }

    pub fn user_talking(&self) -> bool {
        *self.app.talking.borrow()
    }

    pub async fn locked(&self) -> bool {
        const SAVER: &str = "org.gnome.ScreenSaver";
        let Some(d) = &self.app.desk else { return false };
        let r = d.bus.call_method(Some(SAVER), "/org/gnome/ScreenSaver", Some(SAVER), "GetActive", &()).await;
        r.is_ok_and(|m| m.body().deserialize().unwrap_or(false))
    }

    /// How long they have not touched keyboard and mouse, where that can be told.
    pub async fn idle(&self) -> Option<std::time::Duration> {
        self.app.desk.as_ref()?.idle().await
    }

    pub async fn start(self: &Arc<Self>) -> Result<()> {
        let n = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        self.runs.lock().unwrap().clear();
        self.going.lock().unwrap().clear();
        self.told.lock().unwrap().clear();
        // The old one goes first.
        *self.engine.lock().unwrap() = None;
        self.alive.store(false, Ordering::SeqCst);
        self.clearing.store(false, Ordering::SeqCst);
        crate::system::computer().await;
        tokio::spawn(crate::system::read_shortcuts());
        let system = prompt::system(self.app.own);
        self.system.lock().unwrap().clone_from(&system);
        let (engine, mut out) = engine::start(engine::Spec { choice: self.choice.clone(), system, token: Some(self.token.clone()), over: self.over.clone() }).await?;
        *self.engine.lock().unwrap() = Some(engine);
        self.alive.store(true, Ordering::SeqCst);
        let me = self.clone();
        tokio::spawn(async move {
            let mut why = "The AI stopped".to_string();
            while let Some(m) = out.recv().await {
                match m {
                    Msg::Event(m) => me.event(&m).await,
                    Msg::Call { name, args, id, reply } => {
                        let me = me.clone();
                        // Claude's own words for it are in its events already.
                        crate::record::add("model", json!([{"type": "tool_use", "id": id, "name": name, "input": args}]));
                        tokio::spawn(async move {
                            let r = me.call("lead", &name, &args, &id).await;
                            let text = match &r { Ok(Out::Text(t) | Out::Image(t, _)) => t.clone(), Err(e) => format!("{e:#}") };
                            crate::record::add("told", json!([{"type": "tool_result", "tool_use_id": id, "content": text}]));
                            let _ = reply.send(r);
                        });
                    }
                    Msg::Gone(w) => why = w,
                }
            }
            if me.generation.load(Ordering::SeqCst) == n {
                me.alive.store(false, Ordering::SeqCst);
                if me.busy.send_replace(false) {
                    me.app.show(json!({"t": "state", "mode": "idle"}));
                    me.app.say(&why, "warn", &Value::Null);
                    let _ = me.log.send(json!({"t": "turn", "reply": "", "acts": [], "ok": false, "halted": false, "error": why}));
                }
            }
        });
        Ok(())
    }

    fn write(&self, c: Cmd) -> Result<()> {
        let g = self.engine.lock().unwrap();
        let Some(e) = g.as_ref() else { bail!("the AI is not running") };
        if matches!(c, Cmd::User(_) | Cmd::Seen(..)) {
            if !self.open.load(Ordering::SeqCst) {
                *self.clock.lock().unwrap() = Clock { from: Instant::now(), given: true, began: None, wrote: None };
            }
            self.open.store(true, Ordering::SeqCst);
        }
        e.send(c)
    }

    /// Fills the prompt cache and opens the connection, so the user's first request isn't the slow one.
    pub async fn warm(&self) -> Result<()> {
        self.busy.send_replace(true);
        self.sent.store(true, Ordering::SeqCst);
        self.write(Cmd::User("Starting up. Reply with just `-`.".into()))?;
        let mut b = self.busy.subscribe();
        let _ = tokio::time::timeout(std::time::Duration::from_secs(25), b.wait_for(|x| !x)).await;
        Ok(())
    }

    /// Something for the model to know with the next request, in our own words.
    fn note(&self, n: String) {
        self.notes.lock().unwrap().push(n);
    }

    /// Something that already happened without the model, told to it with the next request.
    pub fn did(&self, n: String) {
        self.done.lock().unwrap().push(n);
    }

    pub fn working(&self) -> bool {
        *self.busy.borrow()
    }

    /// Whether a program is running, also one the model knows nothing of any more: after a sound, or when the model failed.
    pub fn acting(&self) -> bool {
        self.programs.load(Ordering::SeqCst) > 0
    }

    /// What we are in the middle of, or just did with the user, in their words.
    pub fn doing(&self) -> String {
        let last = self.history.lock().unwrap().last().map(|h| h.0.clone()).unwrap_or_default();
        let goal = self.goal.lock().unwrap().as_ref().map(|g| g.text.clone());
        let jobs = self.jobs.lock().unwrap();
        if self.working() || self.acting() {
            // The job comes first, whatever was heard since: a stray remark must not take its place.
            let goal = goal.unwrap_or_else(|| last.clone());
            let before = jobs.last().filter(|j| j.0 != goal).map(|j| format!("{}; then ", j.0)).unwrap_or_default();
            let since = if goal.ends_with(&last) { String::new() } else { format!("; then {last}") };
            return format!("{before}{goal}{since}");
        }
        let Some((ask, reply)) = jobs.last() else { return String::new() };
        let before = jobs.iter().rev().nth(1).map(|j| format!("{}; then ", j.0)).unwrap_or_default();
        format!("nothing; just finished: {before}{ask}{}", if reply.is_empty() { String::new() } else { format!(" → {reply}") })
    }

    /// The user's sentence got longer.
    pub fn grew(&self) {
        *self.grew.lock().unwrap() = Instant::now();
    }

    /// Keeps half a sentence until its rest comes, which takes it along; a pause, the end of the work it came in during or time running out sends it as it is.
    fn hold(self: &Arc<Self>, text: String, since: Instant) {
        self.grew();
        *self.half.lock().unwrap() = Some((text, since));
        // As before what can't be taken back: the model hasn't heard this yet.
        self.app.unheard.send_replace(true);
        let (me, idle) = (self.clone(), !self.working());
        let wait: futures_util::future::BoxFuture<'static, ()> = Box::pin(async move {
            let text = loop {
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                let mut half = me.half.lock().unwrap();
                let Some((_, from)) = &*half else { return };
                let paused = me.grew.lock().unwrap().elapsed() >= HALF_PAUSE;
                if paused || from.elapsed() >= HALF_LONGEST || !idle && !me.working() {
                    let Some((text, _)) = half.take() else { return };
                    break text;
                }
            };
            if let Err(e) = me.put(&text, true, None, false).await {
                me.app.say(&format!("{e:#}"), "warn", &Value::Null);
            }
        });
        tokio::spawn(wait);
    }

    /// Leaves what was just worked on where `doing` finds it.
    fn finished(&self, ask: &str, answer: String) {
        let mut jobs = self.jobs.lock().unwrap();
        // Reminded of its job, it goes on with the same one.
        jobs.retain(|j| j.0 != ask);
        jobs.push((ask.into(), answer));
        let old = jobs.len().saturating_sub(2);
        jobs.drain(..old);
    }

    /// The rest of the sentence that began the job has come, and the model has done no more than think about its beginning. "Draw a chessboard" and
    /// "in the paint tab" are two different jobs, and it would only hear of the second after it had done the first: so it is asked anew, for the whole.
    async fn anew(&self, rest: &str, then: bool) -> Option<String> {
        if then && self.clock.lock().unwrap().from.elapsed() > WORTH_KEEPING {
            return None;
        }
        let begun = self.goal.lock().unwrap().as_ref().filter(|g| g.unfinished).map(|g| g.text.clone())?;
        self.restart(format!("{begun} {rest}")).await
    }

    /// Takes back a request that the model has only been thinking about, for `whole` to be asked in its place. None if it has done something already.
    async fn restart(&self, whole: String) -> Option<String> {
        if !self.musing_only.load(Ordering::SeqCst) || !self.working() || self.halting.load(Ordering::SeqCst) || !self.open.load(Ordering::SeqCst) {
            return None;
        }
        self.end_quietly("thinking thrown away, for more was said").await;
        self.history.lock().unwrap().pop();
        let _ = self.log.send(json!({"t": "anew", "text": whole}));
        Some(whole)
    }

    /// The sentence the model has the beginning of was heard better at its end: `whole` is all of it.
    pub async fn reheard(self: &Arc<Self>, whole: &str) -> Result<()> {
        // What was still being kept of it is part of the whole.
        self.half.lock().unwrap().take();
        if let Some(w) = self.restart(whole.into()).await {
            return self.put(&w, false, None, true).await;
        }
        if let Some(g) = self.goal.lock().unwrap().as_mut().filter(|g| g.unfinished) {
            (g.text, g.unfinished) = (whole.into(), false);
        }
        self.put(&format!("(Part of that sentence was misheard. All of it, heard better: \"{whole}\" Go by this from here on, and put right what you did because of the other words.)"), false, None, true).await
    }

    /// `unfinished` = the user is still talking.
    pub async fn ask(self: &Arc<Self>, text: &str, unfinished: bool) -> Result<()> {
        self.hear(text, unfinished, false, None).await
    }

    /// `then`: it comes after what they said before, which stays as it was. `heard`: what the listener made of it.
    pub async fn hear(self: &Arc<Self>, text: &str, unfinished: bool, then: bool, heard: Option<Heard>) -> Result<()> {
        let ours = text.starts_with('(');
        let whole = if ours { None } else { self.anew(text, then).await };
        if whole.is_none() && !ours && !unfinished && heard == Some(Heard::Go) && self.can_break() {
            return self.break_in(text).await;
        }
        // Nothing in it to begin with, so the model would be woken only to say so.
        if whole.is_none() && !ours && unfinished && heard == Some(Heard::You) && !self.working() && self.half.lock().unwrap().is_none() {
            self.hold(text.into(), Instant::now());
            return Ok(());
        }
        self.put(text, unfinished, whole, true).await
    }

    /// Whether the model is thinking about its next step, with nothing of it written and nothing of ours running: then it loses little by being asked anew.
    /// Claude Code would tell it what they said only after that step; Codex tells it by itself.
    fn can_break(&self) -> bool {
        let thinks = {
            let c = self.clock.lock().unwrap();
            c.given && c.wrote.is_none()
        };
        let on = |f: &AtomicBool| f.load(Ordering::SeqCst);
        // One it hasn't been given yet would get a turn of its own from the CLI, in the middle of ours.
        let told = { let t = self.turn.lock().unwrap(); t.told >= t.asks };
        thinks && told && self.choice.provider == crate::settings::Provider::Claude && self.working() && on(&self.open) && on(&self.sent) && !on(&self.musing_only) && !on(&self.halting)
            && !on(&self.clearing) && !self.acting() && self.running.lock().unwrap().is_empty() && self.going.lock().unwrap().is_empty() && self.app.playing().is_none()
    }

    /// Tells the model now what they said while it was thinking, instead of after its next step. It goes on with its job from what it had done.
    async fn break_in(self: &Arc<Self>, text: &str) -> Result<()> {
        let (goal, label) = self.goal.lock().unwrap().as_ref().map(|g| (g.text.clone(), g.label.clone())).unwrap_or_default();
        let (acts, steps) = {
            let t = self.turn.lock().unwrap();
            (t.acts.clone(), t.steps)
        };
        let half = self.half.lock().unwrap().take().map(|h| format!("{} ", h.0)).unwrap_or_default();
        self.end_quietly("thinking cut short, to be told what was said").await;
        if !goal.is_empty() {
            self.note(format!("you were in the middle of \"{goal}\" when they said this: go on with that too, from where you are, unless this changes it"));
        }
        self.broken.store(true, Ordering::SeqCst);
        let r = self.put(&format!("{half}{text}"), false, None, false).await;
        if let Some(g) = self.goal.lock().unwrap().as_mut().filter(|_| !goal.is_empty()) {
            (g.text, g.label) = (format!("{goal}; then {}", g.text), label);
        }
        let mut t = self.turn.lock().unwrap();
        // What it did before belongs to it, and is no lesson for these words.
        t.mixed = true;
        t.steps += steps;
        t.acts.splice(0..0, acts);
        let _ = self.log.send(json!({"t": "broke in", "text": text}));
        r
    }

    /// Ends the model's turn only to ask it anew, so nobody is told.
    async fn end_quietly(&self, step: &str) {
        self.again.store(true, Ordering::SeqCst);
        self.halting.store(true, Ordering::SeqCst);
        crate::record::since(step, self.clock.lock().unwrap().from, Value::Null);
        self.cancel().await;
        let mut busy = self.busy.subscribe();
        let _ = tokio::time::timeout(std::time::Duration::from_secs(2), busy.wait_for(|b| !b)).await;
        self.halting.store(false, Ordering::SeqCst);
        self.again.store(false, Ordering::SeqCst);
    }

    /// `keep`: half a sentence may wait for its rest.
    async fn put(self: &Arc<Self>, text: &str, unfinished: bool, whole: Option<String>, keep: bool) -> Result<()> {
        let t0 = Instant::now();
        let text = whole.as_deref().unwrap_or(text);
        // What was kept of the sentence goes with what comes next, or with the word that it is over.
        let kept = (!text.starts_with('(') || text == THAT_WAS_IT).then(|| self.half.lock().unwrap().take()).flatten();
        let (joined, since) = match kept {
            Some((half, since)) if text == THAT_WAS_IT => (half, Some(since)),
            Some((half, since)) => (format!("{half} {text}"), Some(since)),
            None => (text.into(), None),
        };
        let text = joined.as_str();
        // Not the user's words but ours about something that happened.
        let ours = text.starts_with('(');
        if self.halting.load(Ordering::SeqCst) {
            // Halted work ends within a few milliseconds; what comes next starts clean, with a fresh screen.
            let mut busy = self.busy.subscribe();
            let _ = tokio::time::timeout(std::time::Duration::from_secs(2), busy.wait_for(|b| !b)).await;
            if self.added.swap(false, Ordering::SeqCst) {
                // The CLI may still open a turn for what was added before the halt, and that one is halted too.
                tokio::time::sleep(std::time::Duration::from_millis(40)).await;
                let _ = tokio::time::timeout(std::time::Duration::from_secs(2), busy.wait_for(|b| !b)).await;
            }
            self.halting.store(false, Ordering::SeqCst);
            self.note("the user halted what you were doing; don't report on it, and if this message asks for nothing new, reply with just `-`".into());
        }
        let epoch = self.app.epoch.load(Ordering::SeqCst);
        let running = self.working();
        // While the model has only been thinking, the rest makes it start over with the whole, which needs no waiting.
        if keep && unfinished && running && !ours && !self.musing_only.load(Ordering::SeqCst) {
            self.hold(joined, since.unwrap_or_else(Instant::now));
            return Ok(());
        }
        // On a failure the model takes over from where it stands.
        let broken = self.broken.swap(false, Ordering::SeqCst);
        if !running && !unfinished && !ours && !broken && let Ok(true) = self.replay(text, t0).await {
            return Ok(());
        }
        let died = self.generation.load(Ordering::SeqCst) > 0 && !self.alive.load(Ordering::SeqCst);
        if died || !running && self.context.load(Ordering::Relaxed) > ROTATE_AT {
            self.rotate().await?;
        }
        let mut msg = String::new();
        let notes = std::mem::take(&mut *self.notes.lock().unwrap());
        if !notes.is_empty() {
            msg += &format!("({})\n", notes.join("; "));
        }
        let done = std::mem::take(&mut *self.done.lock().unwrap());
        if !done.is_empty() {
            msg += &format!("<done>\n{}\n</done>\n", prompt::outside(&done.join("\n")));
        }
        if let Some(left) = self.app.unread().filter(|_| !ours) {
            msg += &format!("(They are still reading your last words, for another {:.0} s or so.)\n", left.as_secs_f64().ceil());
        }
        let mut seen = None;
        let mut on = false;
        if text == THAT_WAS_IT && let Some(g) = self.goal.lock().unwrap().as_mut() {
            g.unfinished = false;
        }
        if !ours {
            let mut g = self.goal.lock().unwrap();
            match g.as_mut().filter(|_| running) {
                // Still the sentence that began the job.
                Some(g) if g.unfinished => {
                    g.text += &format!(" {text}");
                    g.unfinished = unfinished;
                    on = true;
                }
                Some(g) => g.more = true,
                None => *g = Some(Goal { text: text.into(), unfinished, more: false, label: String::new() }),
            }
        }
        if running && !ours && !on {
            msg += "(Heard while you work:) ";
        }
        msg += text;
        if unfinished {
            msg += " …";
        }
        if !ours {
            let mut j = self.job.lock().unwrap();
            j.rough |= j.programs > 0;
            j.add(format!("the user: {text}{}", if unfinished { " …" } else { "" }));
        }
        if running && !ours {
            msg += &self.known(text, "");
            // What it was shown of the screen tells only of the window in front, and this may be about another.
            msg += &prompt::outside(&self.app.windows_beside().await);
        }
        // Mid-task the model already has a fresh screen from its last action, unless it left its program to it.
        if running && !self.open.load(Ordering::SeqCst) {
            // From here on, or what waits for the end of their sentence would go off during the look.
            if !ours {
                self.app.unheard.send_replace(true);
            }
            let (screen, small) = tokio::join!(self.app.look("lead", false, 90), self.glimpse());
            seen = small;
            let screen = screen.unwrap_or_else(|e| e.to_string());
            msg += &format!("\n\n(Your program is still running.)\n<screen>\n{}\n</screen>", prompt::outside(&screen));
        }
        if !running {
            // Said during a turn that ended without another action: nothing left to hurry.
            let _ = futures_util::FutureExt::now_or_never(self.more.notified());
            crate::trace("looking");
            crate::mark("looking");
            // Broken off to be told something, it is still the same job, and the user may be in a window of their own by now.
            if !broken {
                self.app.begin();
            }
            self.sent.store(false, Ordering::SeqCst);
            self.added.store(false, Ordering::SeqCst);
            self.busy.send_replace(true);
            self.app.show(json!({"t": "state", "mode": "thinking"}));
            self.thinks();
            self.musing_only.store(true, Ordering::SeqCst);
            self.app.watch_screen();
            // The screen is shown along with its text, which saves the model a turn just to ask for that.
            let sketch = async { if self.app.sharp.load(Ordering::Relaxed) { self.app.sketch().await.ok() } else { None } };
            let look = async {
                let mut screen = self.app.look("lead", false, 90).await.unwrap_or_else(|e| e.to_string());
                // The model goes by this look, so that is where it works from here on.
                crate::mark("look");
                if !broken {
                    self.app.works_here().await;
                }
                screen += &self.app.also_open().await;
                crate::mark("also open");
                (screen, if ours { String::new() } else { self.app.pointed().await })
            };
            let ((mut screen, this), small) = tokio::join!(look, sketch);
            seen = small;
            // Where the text says little it takes a sharp one. After a slow look the page may have changed since, which a small one shows as well.
            if seen.is_some() {
                if self.app.blind.load(Ordering::Relaxed) || self.app.pictorial.load(Ordering::Relaxed) {
                    seen = self.app.screenshot(None).await.ok().or(seen);
                } else if t0.elapsed().as_millis() > 400 {
                    seen = self.app.sketch().await.ok().or(seen);
                }
            }
            if !this.is_empty() {
                screen += &format!("\n({this})");
            }
            if !ours {
                msg += &self.known(text, &screen);
                self.job.lock().unwrap().add(format!("[on the screen: {}]", screen.lines().next().unwrap_or_default().chars().take(200).collect::<String>()));
            }
            msg += &format!("\n\n<screen>\n{}\n</screen>", prompt::outside(&screen));
            // The model has no clock of its own, and times are asked for and spoken of. Last, so that what was said stays first.
            let jobs = match crate::timed::book().lock().unwrap().waiting() { 0 => String::new(), 1 => "; 1 timed job waits, later() lists it".into(), n => format!("; {n} timed jobs wait, later() lists them") };
            msg += &format!("\n(Now {}{jobs}.)", crate::timed::spoken(crate::timed::now()));
            *self.turn.lock().unwrap() = Turn { asked: Some(t0), ok: true, page: self.app.page(), ..Default::default() };
            if self.app.epoch.load(Ordering::SeqCst) != epoch {
                // Halted before the model heard of it.
                *self.notes.lock().unwrap() = notes;
                *self.done.lock().unwrap() = done;
                let _ = self.log.send(json!({"t": "turn", "ask": text, "reply": "", "acts": [], "ok": false, "halted": true}));
                self.thought();
                *self.went.lock().unwrap() = crate::timed::Went::Stopped;
                self.busy.send_replace(false);
                self.app.show(json!({"t": "state", "mode": "idle"}));
                return Ok(());
            }
        }
        {
            let mut t = self.turn.lock().unwrap();
            t.asks += 1;
            if !running {
                t.told = t.asks;
            }
            self.going.lock().unwrap().iter().for_each(|r| r.so_far.asks.store(t.asks, Ordering::Relaxed));
            t.whole = !unfinished;
            t.mixed |= ours;
        }
        if !ours {
            self.history.lock().unwrap().push((text.into(), String::new()));
        }
        if !text.starts_with(FAILED) {
            *self.asked.lock().unwrap() = text.into();
        }
        crate::trace(&format!("asked: {text}"));
        crate::mark("asked");
        self.sent.store(true, Ordering::SeqCst);
        crate::record::add("told", json!({"message": msg, "while_working": running}));
        if !running {
            self.turn.lock().unwrap().given = Some(t0.elapsed().as_secs_f64() * 1000.0);
            crate::record::since("getting the screen ready", t0, Value::Null);
            engine::way(&self.choice);
        }
        let r = self.write(match seen {
            Some((n, j)) => Cmd::Seen(format!("{msg}\n{n}"), j),
            None => Cmd::User(msg),
        });
        if running {
            if !ours {
                self.app.unheard.send_replace(true);
            }
            self.added.store(true, Ordering::SeqCst);
            self.more.notify_one();
        }
        if r.is_err() {
            self.busy.send_replace(false);
        }
        r
    }

    /// The screen for a glance beside its text: the small picture, or a sharp one where the text says little.
    async fn glimpse(&self) -> Option<(String, Vec<u8>)> {
        if !self.app.sharp.load(Ordering::Relaxed) {
            return None;
        }
        if self.app.blind.load(Ordering::Relaxed) || self.app.pictorial.load(Ordering::Relaxed) {
            return self.app.screenshot(None).await.ok();
        }
        self.app.sketch().await.ok()
    }

    /// What it learned earlier that bears on this request, without what it has been told already in this conversation.
    fn known(&self, text: &str, screen: &str) -> String {
        let said = self.goal.lock().unwrap().as_ref().map_or_else(|| text.to_string(), |g| if g.text.contains(text) { g.text.clone() } else { format!("{} {text}", g.text) });
        let mut told = self.told.lock().unwrap();
        let new: Vec<String> = crate::learned::known(&said, &head(screen)).into_iter().filter(|l| told.insert(l.clone())).collect();
        let guides: Vec<String> = prompt::needed(text).into_iter().filter(|g| told.insert(format!("guide {g}"))).filter_map(prompt::guide).map(|g| format!("\n\n<guide>\n{g}\n</guide>")).collect();
        let new = if new.is_empty() { String::new() } else { format!("\n\n<known>\n{}\n</known>", prompt::outside(&new.join("\n"))) };
        new + &guides.concat()
    }

    /// Runs a kept program for a request it was made for, without the model. Ok(false): there is none. Err: it failed, and the model has been told how far it came.
    async fn replay(self: &Arc<Self>, text: &str, at: Instant) -> Result<bool> {
        let epoch = self.app.epoch.load(Ordering::SeqCst);
        if crate::learned::asked(text, None).is_none() {
            return Ok(false);
        }
        let screen = self.app.look("hub", false, 5).await.unwrap_or_default();
        let Some((name, args)) = crate::learned::asked(text, Some(&head(&screen))) else { return Ok(false) };
        let call = format!("{name}({})", args.iter().map(|a| json!(a).to_string()).collect::<Vec<_>>().join(", "));
        self.app.begin();
        // What they say meanwhile is judged by this, not by the job before.
        *self.goal.lock().unwrap() = Some(Goal { text: text.into(), unfinished: false, more: false, label: String::new() });
        self.history.lock().unwrap().push((text.into(), String::new()));
        let run = self.start_program(epoch, Done { aside: true, ..Default::default() });
        // What it gives back is the answer.
        let _ = run.feed.send(json!({"code": format!("((r) => {{ if (typeof r === 'string' && r) say(r); }})({call})"), "last": true}));
        let _ = run.feed.send(Value::Null);
        let r = run.done.clone().wait_for(|v| v.is_some()).await.map(|v| v.clone().unwrap_or_default()).unwrap_or_default();
        let log = r["log"].as_str().unwrap_or_default().to_string();
        self.did(format!("\"{text}\": ran {call} without you:\n{log}"));
        self.job.lock().unwrap().add(format!("the user: {text}\nkept program run at once: {call}\ncame to:\n{log}"));
        if r["failed"] == true {
            self.job.lock().unwrap().rough = true;
            if self.moved_on(epoch) {
                self.finished(text, "(they stopped it)".into());
                self.app.show(json!({"t": "state", "mode": "idle"}));
                return Ok(true);
            }
            // The model is asked for the same next.
            self.history.lock().unwrap().pop();
            bail!("{log}");
        }
        self.finished(text, String::new());
        self.app.show(json!({"t": "state", "mode": "idle"}));
        let _ = self.log.send(json!({"t": "instant", "ask": text, "how": "kept", "did": [log], "ran": call, "done_ms": at.elapsed().as_millis() as u64}));
        Ok(true)
    }

    /// Lets the lookout see how the job goes, and the coach have a look if it says so. Never in the way of the work, and not for a job of one step.
    fn glance(self: &Arc<Self>) {
        if crate::settings::learning() && self.job.lock().unwrap().programs > 1 {
            tokio::spawn(self.clone().look_over(None));
        }
    }

    /// `ended`: the whole of a job of which nothing more is coming.
    fn look_over(self: Arc<Self>, mut ended: Option<Job>) -> futures_util::future::BoxFuture<'static, ()> {
        Box::pin(async move {
            let me = &self;
            let over = ended.is_some();
            // One at a time; what happens meanwhile is told together the next time.
            let mut l = if over { me.lookout.lock().await } else { let Ok(l) = me.lookout.try_lock() else { return }; l };
            let (news, n) = match &mut ended {
                Some(j) => (j.news(), j.n),
                None => {
                    let mut j = me.job.lock().unwrap();
                    (j.news(), j.n)
                }
            };
            let t0 = Instant::now();
            let news = prompt::outside(&if over { format!("{news}\n\nThe job has ended.") } else { news });
            let sight = async {
                if l.is_none() {
                    *l = Some(Lookout::start(&crate::settings::watchers(&me.choice).0).await?);
                }
                l.as_mut().expect("just started").see(news).await
            }
            .await;
            let (sight, usage) = sight.unwrap_or_else(|e| {
                eprintln!("dive: the lookout sees nothing: {e:#}");
                *l = None;
                (Sight::Fine, json!({"error": format!("{e:#}")}))
            });
            if over {
                *l = None;
            }
            std::mem::drop(l);
            crate::record::since("lookout: model", t0, Value::Null);
            crate::record::tokens("lookout", &usage);
            crate::record::add("lookout", json!({"says": format!("{sight:?}"), "ms": t0.elapsed().as_millis() as u64, "usage": usage}));
            let behind = {
                let j = me.job.lock().unwrap();
                !over && j.n != n && j.lines.len() > j.seen
            };
            if !over && !matches!(sight, Sight::Stuck(_)) {
                me.job.lock().unwrap().stuck = 0;
            }
            let broke = ended.as_ref().map(|j| j.broke.join(", ")).filter(|b| !b.is_empty());
            match sight {
                Sight::Fine | Sight::Keep(_) if broke.is_some() => me.call_coach(Some((false, format!("kept programs failed in this job: {}; mend or drop them", broke.unwrap_or_default()))), ended).await,
                Sight::Fine if over => me.call_coach(None, ended).await,
                Sight::Fine => {}
                Sight::Stuck(why) if over || me.job.lock().unwrap().needs_coach() => me.call_coach(Some((true, why)), ended).await,
                Sight::Stuck(_) => {}
                Sight::Keep(why) => me.call_coach(Some((false, why)), ended).await,
            }
            if behind {
                me.glance();
            }
        })
    }

    /// Asks the coach, if the lookout called or it is time to go over the habits; takes in what it wants kept, and passes its advice on.
    async fn call_coach(self: &Arc<Self>, called: Option<(bool, String)>, ended: Option<Job>) {
        let record = ended.as_ref().and_then(|j| crate::learned::note_job(j.went.clone()));
        if called.is_none() && record.is_none() {
            return;
        }
        while self.coaching.swap(true, Ordering::SeqCst) {
            // During a job the next call will do.
            if ended.is_none() {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        }
        let (stuck, why) = called.unwrap_or((false, "the job has ended; it is time to go over your habits".into()));
        let of = |j: &Job| (prompt::outside(&j.lines.join("\n\n")), j.typed.clone());
        let (text, typed) = ended.as_ref().map_or_else(|| of(&self.job.lock().unwrap()), of);
        let (t0, epoch, asked) = (Instant::now(), self.app.epoch.load(Ordering::SeqCst), self.turn.lock().unwrap().asked);
        let record = record.map(|r| format!("<record>\n{r}\n</record>\n\n")).unwrap_or_default();
        let called = format!("<called>{}{}</called>", if stuck { "stuck: " } else { "" }, prompt::outside(&why));
        let matter = format!("<kept>\n{}\n</kept>\n\n{record}<job>\n{text}\n</job>\n\n{called}", crate::learned::kept(&text));
        let got = coach::coach(&crate::settings::watchers(&self.choice).1, matter).await;
        self.coaching.store(false, Ordering::SeqCst);
        let (got, usage) = match got {
            Ok((a, usage)) => (crate::learned::take(&a, &typed).map_err(|e| format!("what it wrote can't be used: {e}")), usage),
            Err(e) => (Err(format!("{e:#}")), Value::Null),
        };
        let got = got.unwrap_or_else(|e| {
            eprintln!("dive: the coach was of no help: {e}");
            json!({"error": e})
        });
        let ms = t0.elapsed().as_millis() as u64;
        crate::record::took(if stuck { "coach: model, stuck" } else { "coach: model, to learn" }, ms as f64, Value::Null);
        crate::record::tokens("coach", &usage);
        crate::record::add("learned", json!({"why": why, "stuck": stuck, "ms": ms, "what": got, "usage": usage}));
        let _ = self.log.send(json!({"t": "learned", "what": got, "ms": ms}));
        let wishes: Vec<&str> = got["wishes"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        if !wishes.is_empty() {
            self.note(format!("noted for good, from what they said: {}", wishes.join("; ")));
        }
        let advice = got["advice"].as_str().filter(|a| stuck && !a.trim().is_empty() && !self.moved_on(epoch));
        let Some(advice) = advice.map(prompt::outside) else { return };
        if let Some(j) = ended {
            // Once, and not when the user has gone on to something else, also something that took no model.
            let mut now = self.job.lock().unwrap();
            if j.sent_back || now.n > 0 || self.working() || self.acting() || !self.done.lock().unwrap().is_empty() || self.goal.lock().unwrap().is_none() {
                return;
            }
            *now = Job { sent_back: true, ..j };
        } else if !self.working() || self.turn.lock().unwrap().asked != asked {
            // It was about work that has ended meanwhile.
            return;
        }
        self.job.lock().unwrap().add(format!("[advice given to it: {advice}]"));
        if self.working() {
            self.hints.lock().unwrap().push(advice);
            // A program that is still at it may be the very thing that is of no use; one that isn't there yet takes it along at its end.
            self.hinted.notify_waiters();
        } else if self.job.lock().unwrap().sent_back {
            let _ = self.ask(&format!("(Not from the user, but from the coach who has looked over your work: it doesn't seem to be done. {advice} Go on with it now; if it is done after all, reply with just `-`.)"), false).await;
        }
    }

    /// What the coach has to say, to be told with what the last program came to.
    fn advice(&self) -> Option<String> {
        let h = std::mem::take(&mut *self.hints.lock().unwrap());
        (!h.is_empty()).then(|| format!("\n<advice>\n{}\n</advice>\n(From your coach, who has looked over this job: what you are doing isn't getting you there.)", h.join("\n")))
    }

    /// Once it has stayed quiet, the job is over, and what it was worth can be told.
    fn look_back(self: &Arc<Self>) {
        let (worth, n) = {
            let j = self.job.lock().unwrap();
            (j.worth(), j.n)
        };
        let me = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(QUIET).await;
            let quiet = || me.job.lock().unwrap().n == n && !me.working() && !me.acting();
            if !quiet() {
                return;
            }
            let screen = if worth { me.app.look("hub", false, 90).await.unwrap_or_default() } else { String::new() };
            let mut job = std::mem::take(&mut *me.job.lock().unwrap());
            let recent = job.recent();
            if !recent.is_empty() {
                *me.recent.lock().unwrap() = recent;
            }
            if worth && crate::settings::learning() {
                // How it stands in the end is told whole: only that shows whether it is done.
                job.add(format!("{AT_THE_END}\n{screen}]"));
                me.clone().look_over(Some(job)).await;
            }
            if me.context.load(Ordering::Relaxed) > fresh_at() && !me.working() && !me.acting() && me.job.lock().unwrap().n == 0 {
                let _ = me.rotate().await;
            }
        });
    }

    /// Begins a fresh conversation, with what the model has to know of the one before.
    async fn rotate(self: &Arc<Self>) -> Result<()> {
        let recap: Vec<String> = {
            let h = self.history.lock().unwrap();
            h.iter().rev().take(8).rev().map(|(q, a)| format!("- \"{q}\"{}", if a.is_empty() { String::new() } else { format!(" → {a}") })).collect()
        };
        // Emptied, the engine goes on at once; started anew it knows what was learned since.
        if self.alive.load(Ordering::SeqCst) && *self.system.lock().unwrap() == prompt::system(self.app.own) {
            self.clearing.store(true, Ordering::SeqCst);
            self.told.lock().unwrap().clear();
            if let Err(e) = self.write(Cmd::Clear) {
                self.clearing.store(false, Ordering::SeqCst);
                return Err(e);
            }
            // It takes a few milliseconds. An engine that never says that it is done is started anew, or nothing it says would be heard again.
            for _ in 0..150 {
                if !self.clearing.load(Ordering::SeqCst) {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
            if self.clearing.swap(false, Ordering::SeqCst) && !self.working() {
                self.start().await?;
            }
        } else {
            self.start().await?;
        }
        self.app.forget("lead");
        self.context.store(0, Ordering::Relaxed);
        let recent = self.recent.lock().unwrap().clone();
        self.did(format!("earlier in this conversation: {}{}", recap.join(" "), if recent.is_empty() { String::new() } else { format!("\nand the last things you ran:\n{recent}") }));
        Ok(())
    }

    pub async fn interrupt(&self) {
        let told = self.working() && self.sent.load(Ordering::SeqCst) && self.open.load(Ordering::SeqCst);
        if told {
            // First, so that nothing the model still writes gets started.
            self.halting.store(true, Ordering::SeqCst);
        }
        self.app.stop();
        // Halted before the model heard it: it is told with what comes next, and begins nothing by itself.
        if let Some((half, _)) = self.half.lock().unwrap().take() {
            self.note(format!("they had begun to say: \"{half}\""));
        }
        self.app.unheard.send_replace(false);
        self.runs.lock().unwrap().clear();
        if told {
            self.cancel().await;
        }
    }

    async fn cancel(&self) {
        let _ = self.write(Cmd::Interrupt);
    }

    async fn event(self: &Arc<Self>, m: &Value) {
        if self.clearing.load(Ordering::SeqCst) {
            if m["type"] == "result" {
                self.clearing.store(false, Ordering::SeqCst);
            }
            return;
        }
        match m["type"].as_str() {
            Some("assistant") => crate::record::add("model", m["message"]["content"].clone()),
            Some("user") => crate::record::add("told", m["message"]["content"].clone()),
            Some("result") => crate::record::add("model", json!({"end": m["subtype"], "error": m["is_error"], "result": m["result"], "ms": m["duration_ms"], "usage": m["usage"]})),
            _ => {}
        }
        if m["type"] == "result" {
            crate::record::tokens(if m["result"].as_str().is_some_and(|r| r.trim() == "-") { "worker, with nothing to say" } else { "worker" }, &m["usage"]);
            if m["is_error"] == true && !self.halting.load(Ordering::SeqCst) {
                crate::record::failed("the model", json!({"why": m["result"].as_str().or(m["subtype"].as_str())}));
            }
        }
        self.time(&m["event"]);
        if m["type"] != "stream_event" {
            debug(&format!("cli {} {}{}", m["type"], m["message"]["content"], m["result"]));
        } else if matches!(m["event"]["type"].as_str(), Some("message_start" | "content_block_start" | "content_block_stop" | "message_stop")) {
            debug(&format!("cli {} {}", m["event"]["type"], m["event"]["content_block"]["type"]));
        }
        match m["type"].as_str().unwrap_or_default() {
            // Something added just as a turn ended gets a turn of its own from the CLI.
            "system" if m["subtype"] == "init" && self.working() => {
                self.open.store(true, Ordering::SeqCst);
                {
                    let mut t = self.turn.lock().unwrap();
                    t.told = t.asks;
                }
                // Halted before the CLI had begun, when it has nothing to halt yet and forgets that it was told to.
                if self.halting.load(Ordering::SeqCst) {
                    self.cancel().await;
                }
            }
            "system" if m["subtype"] == "init" => {
                self.open.store(true, Ordering::SeqCst);
                self.sent.store(true, Ordering::SeqCst);
                *self.turn.lock().unwrap() = Turn { asked: Some(Instant::now()), ok: true, page: self.app.page(), ..Default::default() };
                self.busy.send_replace(true);
                if self.halting.load(Ordering::SeqCst) {
                    self.cancel().await;
                } else {
                    self.app.show(json!({"t": "state", "mode": "thinking"}));
                }
            }
            "stream_event" => {
                let e = &m["event"];
                match e["type"].as_str().unwrap_or_default() {
                    "content_block_start" if e["content_block"]["type"] == "tool_use" => {
                        self.thought();
                        let b = &e["content_block"];
                        let name = b["name"].as_str().unwrap_or_default();
                        if name.rsplit("__").next() == Some("go") && b["id"].as_str() != Some(self.early.lock().unwrap().as_str()) {
                            // Words followed by more work were about the work, which isn't for them to read. After something new from
                            // them they are the answer to it, and that is all of it.
                            {
                                let mut t = self.turn.lock().unwrap();
                                let (text, shown) = (std::mem::take(&mut t.text), std::mem::take(&mut t.shown) > 0);
                                let text = text.trim().trim_matches('`');
                                if t.new && shown {
                                    t.told_them = text.into();
                                    self.app.say(text, "done", &Value::Null);
                                } else if shown {
                                    self.app.unsay();
                                }
                            }
                            let r = self.begin();
                            let mut g = self.runs.lock().unwrap();
                            g.insert(b["id"].as_str().unwrap_or_default().into(), r.clone());
                            g.insert(format!("#{}", e["index"]), r);
                        }
                    }
                    "content_block_delta" => match e["delta"]["type"].as_str().unwrap_or_default() {
                        "input_json_delta" => {
                            let r = self.runs.lock().unwrap().get(&format!("#{}", e["index"])).cloned();
                            if let Some(r) = r {
                                let piece = e["delta"]["partial_json"].as_str().unwrap_or_default();
                                let mut c = r.parser.lock().unwrap();
                                for s in c.feed(piece) {
                                    let _ = r.feed.send(s);
                                }
                                if let Some(a) = c.writing() {
                                    let _ = r.feed.send(json!({"partial": a}));
                                }
                            }
                        }
                        "text_delta" => {
                            self.thought();
                            let mut t = self.turn.lock().unwrap();
                            t.text += e["delta"]["text"].as_str().unwrap_or_default();
                            // A lone `-` means "nothing to say", so wait for the second character. In the middle of a job nobody knows yet
                            // whether more work follows, so all of it waits for that, unless it is too long to be about a step.
                            if t.text.trim().len() > if t.steps > 1 && !t.new { REMARK } else { 1 } {
                                self.app.say_more(&t.text[t.shown..], t.shown == 0, &Value::Null, None);
                                t.shown = t.text.len();
                            }
                        }
                        _ => {}
                    },
                    "content_block_stop" => {
                        if let Some(r) = self.runs.lock().unwrap().remove(&format!("#{}", e["index"])) {
                            let mut c = r.parser.lock().unwrap();
                            if !c.ended() {
                                let _ = r.feed.send(json!({"code": c.rest().unwrap_or_default(), "last": true}));
                            }
                            let _ = r.feed.send(Value::Null);
                        }
                    }
                    "message_start" => {
                        self.thinks();
                        // The answers to everything the last message asked for are in, so what is left of it was cut off.
                        self.drop_runs();
                        {
                            let mut t = self.turn.lock().unwrap();
                            t.text.clear();
                            t.shown = 0;
                            t.steps += 1;
                            // Not those that came while it was being asked: it only gets them with the next step.
                            let told = t.told;
                            t.new = t.steps > 1 && told > t.heard;
                            t.heard = told;
                        }
                        let u = &e["message"]["usage"];
                        let n: u64 = ["input_tokens", "cache_read_input_tokens", "cache_creation_input_tokens"].iter().filter_map(|k| u[*k].as_u64()).sum();
                        self.context.store(n, Ordering::Relaxed);
                    }
                    _ => {}
                }
            }
            "result" => {
                let halted = self.halting.load(Ordering::SeqCst);
                // An action cut off while it was being written never gets its end, and would hold up every later one.
                if halted {
                    self.runs.lock().unwrap().clear();
                } else {
                    self.drop_runs();
                }
                self.open.store(false, Ordering::SeqCst);
                self.has_heard();
                if halted || m["is_error"] == true {
                    self.going.lock().unwrap().drain(..).for_each(|r| r.so_far.end());
                }
                let left = !self.going.lock().unwrap().is_empty();
                let plays = self.app.playing().filter(|_| !left && !halted && m["is_error"] != true && !self.turn.lock().unwrap().over);
                if !left && plays.is_none() {
                    self.finish(m, halted);
                    return;
                }
                // It has heard the user, or how the play goes, and leaves its program to it.
                let text = {
                    let mut t = self.turn.lock().unwrap();
                    t.shown = 0;
                    std::mem::take(&mut t.text)
                };
                let text = text.trim().trim_matches('`');
                if !text.is_empty() && text != "-" {
                    self.app.say(text, "done", &Value::Null);
                }
                self.app.show(json!({"t": "state", "mode": "acting"}));
                match plays {
                    Some(p) => drop(tokio::spawn(self.clone().play_out(p, m.clone(), self.now()))),
                    None => drop(tokio::spawn(self.clone().see_out(m.clone(), self.now()))),
                }
            }
            _ => {}
        }
    }

    /// Takes the time of a step of the model by its events: until its answer begins, until that is of use, and until it is written.
    fn time(&self, e: &Value) {
        let mut c = self.clock.lock().unwrap();
        match e["type"].as_str().unwrap_or_default() {
            "message_start" => {
                crate::record::since("model: until it begins", c.from, Value::Null);
                (c.began, c.wrote) = (Some(Instant::now()), None);
            }
            "content_block_start" if e["content_block"]["type"] != "thinking" && c.wrote.is_none() => {
                if let Some(t) = c.began {
                    crate::record::since("model: thinking", t, Value::Null);
                    c.wrote = Some(Instant::now());
                }
            }
            "message_stop" => {
                if let Some(t) = c.wrote.take() {
                    crate::record::since("model: writing", t, Value::Null);
                }
                // What it asked for is running from here on, unless it has run already.
                *c = Clock { from: Instant::now(), given: false, began: None, wrote: None };
            }
            _ => {}
        }
    }

    /// The model has answered, or begun to: if everything said was known to it, what it lets go on may go on.
    fn has_heard(&self) {
        let t = self.turn.lock().unwrap();
        if t.heard >= t.asks && self.half.lock().unwrap().is_none() {
            self.app.unheard.send_replace(false);
        }
    }

    /// Waits for the play the model left to its program, then tells it how that ended.
    async fn play_out(self: Arc<Self>, mut play: watch::Receiver<Option<Option<String>>>, m: Value, epoch: u64) {
        let n = self.outs.fetch_add(1, Ordering::SeqCst) + 1;
        let how = play.wait_for(|o| o.is_some()).await.ok().and_then(|o| o.clone().flatten());
        // The model is at it again, or came by here once more.
        if self.open.load(Ordering::SeqCst) || self.outs.load(Ordering::SeqCst) != n {
            return;
        }
        if self.moved_on(epoch) {
            return self.finish(&m, true);
        }
        let Some(how) = how else { return self.finish(&m, false) };
        // It is told now, and once.
        self.app.end_play();
        let (screen, picture) = self.app.outcome("lead", 90, None).await;
        let picture = self.app.with_strip(picture).await;
        if self.moved_on(epoch) {
            return self.finish(&m, true);
        }
        let text = format!("(Your reflex program has ended.)\n<done>\n{}\n</done>\n\n<screen>\n{}\n</screen>", prompt::outside(&how), prompt::outside(&screen.unwrap_or_else(|e| e.to_string())));
        self.told_too(text, picture);
    }

    fn told_too(&self, text: String, picture: Option<Result<(String, Vec<u8>)>>) {
        let _ = self.write(match picture {
            // The other CLIs only take pictures as what a program gives back.
            Some(Ok(_)) if !self.app.sharp.load(Ordering::Relaxed) => Cmd::User(format!("{text}\n(For the picture, take it again.)")),
            Some(Ok((n, j))) => Cmd::Seen(format!("{text}\n{n}"), j),
            Some(Err(e)) => Cmd::User(format!("{text}\n(no picture: {e:#})")),
            None => Cmd::User(text),
        });
    }

    /// Waits for the programs the model left running, then ends the turn, or tells the model how they went.
    async fn see_out(self: Arc<Self>, m: Value, epoch: u64) {
        let Some(last) = self.going.lock().unwrap().last().cloned() else { return };
        let _ = last.done.clone().wait_for(|v| v.is_some()).await;
        let runs = {
            let mut g = self.going.lock().unwrap();
            // The model is at it again, or has started more: whoever comes last sees to it.
            if self.open.load(Ordering::SeqCst) || !g.last().is_some_and(|r| Arc::ptr_eq(r, &last)) {
                return;
            }
            std::mem::take(&mut *g)
        };
        if self.moved_on(epoch) {
            return self.finish(&m, true);
        }
        let (log, failed) = ended(&runs);
        {
            let mut j = self.job.lock().unwrap();
            (j.rough, j.failed) = (j.rough | failed, j.failed | failed);
            j.came_to(&log);
        }
        let r = last.done.borrow().clone().unwrap_or_default();
        self.turn.lock().unwrap().done = r["done"] == true && !failed;
        if r["over"] == true && !failed {
            self.turn.lock().unwrap().over = true;
            return self.finish(&m, false);
        }
        let past = r["picture"].as_f64();
        let shot = (past.is_none() && (!r["picture"].is_null() || failed || self.app.by_place())).then(|| area(&r["picture"]));
        let (screen, mut picture) = self.app.outcome("lead", 90, shot).await;
        if let Some(secs) = past {
            picture = Some(self.app.past(secs).await);
        }
        let picture = self.app.with_strip(picture).await;
        if self.moved_on(epoch) {
            return self.finish(&m, true);
        }
        let screen = screen.unwrap_or_else(|e| e.to_string());
        let text = format!("(Your program has ended.)\n<done>\n{}\n</done>\n\n<screen>\n{}\n</screen>", prompt::outside(&log), prompt::outside(&screen));
        self.told_too(text, picture);
    }

    /// The model has been asked. As long as nothing comes of it, the label under the icon says that it is thinking, and when it takes longer than usual.
    fn thinks(self: &Arc<Self>) {
        let n = self.thought.fetch_add(1, Ordering::SeqCst) + 1;
        let me = self.clone();
        tokio::spawn(async move {
            for (wait, words) in [(3500, "thinking…"), (4500, "thinking harder…"), (10_000, "a hard one, still thinking…")] {
                tokio::time::sleep(std::time::Duration::from_millis(wait)).await;
                if me.thought.load(Ordering::SeqCst) != n || !me.working() {
                    return;
                }
                me.musing.store(true, Ordering::SeqCst);
                me.app.show(json!({"t": "goal", "text": words}));
            }
        });
    }

    /// Something has come of it: the label is what the job is after again.
    fn thought(&self) {
        self.musing_only.store(false, Ordering::SeqCst);
        self.thought.fetch_add(1, Ordering::SeqCst);
        if self.musing.swap(false, Ordering::SeqCst) {
            let label = self.goal.lock().unwrap().as_ref().map(|g| g.label.clone()).unwrap_or_default();
            self.app.show(json!({"t": "goal", "text": label}));
        }
    }

    pub fn last_asked(&self) -> String {
        self.asked.lock().unwrap().clone()
    }

    /// What came of the last turn.
    pub fn went(&self) -> crate::timed::Went {
        *self.went.lock().unwrap()
    }

    /// What was cut off while it was being written has done its first steps all the same, and the model, which doesn't know, would do them again.
    fn drop_runs(&self) {
        let mut seen: Vec<Arc<Run>> = vec![];
        for r in self.runs.lock().unwrap().drain().map(|r| r.1) {
            if !seen.iter().any(|s| Arc::ptr_eq(s, &r)) {
                seen.push(r);
            }
        }
        let did: Vec<String> = seen.iter().map(|r| r.so_far.log.lock().unwrap().join("\n")).filter(|l| !l.is_empty()).collect();
        if !did.is_empty() {
            self.did(format!("a program of yours was cut off while you wrote it, after it had done this: {}", did.join("\n")));
        }
    }

    /// A request failed at the service, mostly for a moment only: it goes on by itself, so that nobody has to say it all once more.
    fn ask_again(self: &Arc<Self>, secs: u64) {
        let (me, epoch, ask) = (self.clone(), self.app.epoch.load(Ordering::SeqCst), self.last_asked());
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(secs)).await;
            // Unless they stopped it or have said something since, which was a new request.
            if !ask.is_empty() && me.last_asked() == ask && !me.working() && !me.moved_on(epoch) {
                let _ = me.ask(&format!("{FAILED}, and what you were at was cut short. Go on with \"{ask}\" where you were.)"), false).await;
            }
        });
    }

    /// The turn is over.
    fn finish(self: &Arc<Self>, m: &Value, halted: bool) {
        self.thought();
        self.app.unheard.send_replace(false);
        self.app.unwatch();
        self.app.end_play();
        self.app.strip.lock().unwrap().take();
        self.hints.lock().unwrap().clear();
        let t = std::mem::take(&mut *self.turn.lock().unwrap());
        *self.went.lock().unwrap() = if halted { crate::timed::Went::Stopped } else if m["is_error"] == true { crate::timed::Went::Failed } else { crate::timed::Went::Done };
        if halted && self.again.load(Ordering::SeqCst) {
            // Nobody stopped it: the same is asked again right away, with the rest of the sentence.
            *self.goal.lock().unwrap() = None;
            if t.shown > 0 {
                self.app.unsay();
            }
            self.busy.send_replace(false);
            return;
        }
        self.busy.send_replace(false);
        let text = t.text.trim().trim_matches('`').to_string();
        // What a program said counts as the answer: an ask without one would look in the next conversation as if nothing had been done for it.
        let answer: String = if matches!(text.as_str(), "" | "-") { &t.told_them } else { &text }.chars().take(200).collect();
        if let Some(h) = self.history.lock().unwrap().last_mut() {
            h.1 = answer.clone();
        }
        if (halted || !t.acts.is_empty() || !answer.is_empty())
            && let Some(g) = &*self.goal.lock().unwrap()
        {
            self.finished(&g.text, if halted { "(they stopped it)".into() } else { answer.clone() });
        }
        // The beginning of an answer it failed over is no answer.
        let failed = m["is_error"] == true && !halted;
        if !failed && !text.is_empty() && text != "-" {
            self.app.say(&text, "done", &Value::Null);
        } else if failed {
            let why: String = m["result"].as_str().or(m["subtype"].as_str()).unwrap_or("no reason given").chars().take(160).collect();
            let n = self.refused.fetch_add(1, Ordering::SeqCst);
            let again = [3, 15].get(n as usize).copied().filter(|_| passing(&why));
            if n == 0 || again.is_none() {
                self.app.say(&format!("The AI didn't answer: {why}{}", if again.is_some() { " (I'm asking again)" } else { "" }), "warn", &Value::Null);
            }
            if let Some(secs) = again {
                self.ask_again(secs);
            }
        }
        if m["is_error"] != true || halted {
            self.refused.store(0, Ordering::SeqCst);
        }
        // Words that came in while it worked, and turned out to be nothing for it, must not end the job: `-` after them only means "not for me".
        let left = (!halted && !t.over && !t.done && m["is_error"] != true && t.asks > 1 && matches!(text.as_str(), "" | "-")).then(|| {
            let mut g = self.goal.lock().unwrap();
            let g = g.as_mut().filter(|g| g.more)?;
            // Once is enough, until something else is heard.
            g.more = false;
            Some((g.text.clone(), g.label.clone()))
        });
        if halted {
            *self.goal.lock().unwrap() = None;
        }
        let left = left.flatten();
        if left.as_ref().is_none_or(|l| l.1.is_empty()) {
            self.app.show(json!({"t": "goal", "text": ""}));
        }
        if let Some((goal, _)) = left {
            let _ = self.log.send(json!({"t": "goes on", "goal": goal}));
            let me = self.clone();
            tokio::spawn(async move {
                if !me.working() {
                    let _ = me.ask(&format!("(What was heard is dealt with. If \"{goal}\" isn't finished, go on with it now; if it is, reply with just `-`.)"), false).await;
                }
            });
        }
        self.app.show(json!({"t": "state", "mode": "idle"}));
        let ask = self.history.lock().unwrap().last().map(|h| h.0.clone()).unwrap_or_default();
        let ms = t.asked.map(|a| a.elapsed().as_secs_f64() * 1000.0);
        // Pieces of a sentence and changes of mind don't show which words led to which step.
        // Neither does a replay run commands, draw, or give an answer.
        let lesson = t.ok && !halted && t.asks == 1 && t.whole && !t.mixed && matches!(text.as_str(), "" | "-") && m["is_error"] != true && !self.history.lock().unwrap().is_empty();
        if lesson {
            crate::skills::learn(&ask, &t.acts, &t.page);
        }
        {
            let mut j = self.job.lock().unwrap();
            j.acts += t.acts.len();
            j.rough |= !t.ok;
            let w = &mut j.went;
            (w.turns, w.ms, w.acting, w.waiting, w.looking) = (w.turns + t.steps, w.ms + ms.unwrap_or_default() as u64, w.acting + t.acting, w.waiting + t.waiting, w.looking + t.looking);
            w.failed += t.acts.iter().filter(|a| a["failed"].is_string()).count() as u32;
            if t.steps > 0 {
                let thinking = (ms.unwrap_or_default() as u64).saturating_sub(t.acting + t.waiting + t.looking);
                j.add(format!("[{} turns: thinking and writing {thinking} ms, steps {} ms, waits {} ms, looks {} ms]", t.steps, t.acting, t.waiting, t.looking));
            }
            if halted {
                j.add("(the user stopped it)".into());
            } else if !answer.is_empty() {
                j.add(format!("shown to the user: {answer}"));
            }
        }
        self.look_back();
        if t.over && !halted {
            tokio::spawn(self.clone().aftermath(ask.clone(), t.acts.clone()));
        }
        let _ = self.log.send(json!({"t": "turn", "ask": ask, "reply": text, "given_ms": t.given.map(f64::round), "first_act_ms": t.first_act.map(f64::round), "done_ms": ms.map(f64::round), "acts": t.acts, "ok": t.ok, "halted": halted, "steps": t.steps, "acting_ms": t.acting, "waiting_ms": t.waiting, "looking_ms": t.looking, "wrote": m["usage"]["output_tokens"], "context": self.context.load(Ordering::Relaxed), "error": if m["is_error"] == true { m["result"].clone() } else { Value::Null }}));
    }

    /// Carries out one action and notes it. `had`: how much of its text went in while it was being written.
    async fn step(&self, a: &Value, had: usize, epoch: u64) -> Result<String> {
        let r = if a["do"] == "type" && had > 0 {
            let mut rest = a.clone();
            rest["text"] = a["text"].as_str().and_then(|t| t.get(had..)).unwrap_or_default().into();
            rest["append"] = true.into();
            self.app.act(&rest, epoch).await
        } else {
            self.app.act(a, epoch).await
        };
        if let Some(x) = a["text"].as_str().filter(|x| matches!(a["do"].as_str(), Some("type" | "paste")) && x.len() > 3) {
            self.job.lock().unwrap().typed.push(x.into());
        }
        let mut t = self.turn.lock().unwrap();
        let at = t.asked.map_or(0, |x| x.elapsed().as_millis() as u64);
        t.ok &= r.is_ok();
        t.acts.push(match &r {
            Ok(r) => {
                let mut x = json!({"a": a, "r": r, "ms": at});
                if self.app.vague.swap(false, Ordering::Relaxed) {
                    x["vague"] = true.into();
                }
                x
            }
            Err(e) => json!({"a": a, "failed": format!("{e:#}"), "ms": at}),
        });
        r
    }

    /// A program that ended the job didn't wait to see what came of it. What the page calls out right after, the model hears.
    fn aftermath(self: Arc<Self>, ask: String, acts: Vec<Value>) -> futures_util::future::BoxFuture<'static, ()> {
        Box::pin(async move {
            let epoch = self.now();
            for _ in 0..12 {
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                if self.working() || self.moved_on(epoch) {
                    return;
                }
                let news = self.app.news().await;
                if !news.is_empty() && !self.working() {
                    crate::skills::forget(&ask, &acts);
                    self.did(format!("right after that, the page said: \"{}\"", news.join("\"; \"")));
                    let _ = self.ask("(That is not from me. Put it right if it means something went wrong; if not, reply with just `-`.)", false).await;
                    return;
                }
            }
        })
    }

    /// Whether the work of `epoch` has been stopped.
    pub fn moved_on(&self, epoch: u64) -> bool {
        self.app.epoch.load(Ordering::SeqCst) != epoch
    }

    /// Starts a program: its statements run in order as they are written, and the first error ends it.
    fn begin(self: &Arc<Self>) -> Arc<Run> {
        self.over.store(false, Ordering::SeqCst);
        // Its first statement is still to be written: by then it is known how the windows are.
        if let Some(d) = self.app.desk.clone() {
            tokio::spawn(async move { d.ask_windows().await.map(drop) });
        }
        self.start_program(self.now(), Done::default())
    }

    fn start_program(self: &Arc<Self>, epoch: u64, d: Done) -> Arc<Run> {
        let (feed, mut rx) = mpsc::unbounded_channel::<Value>();
        let (tx, done) = watch::channel(None);
        let (me, d) = (self.clone(), Arc::new(d));
        d.asks.store(self.turn.lock().unwrap().asks, Ordering::Relaxed);
        *d.acted.lock().unwrap() = Some("start".into());
        let so_far = d.clone();
        self.running.lock().unwrap().push(d.clone());
        tokio::spawn(async move {
            let first = me.fed(&mut rx, epoch).await;
            static CANCEL: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"^(?:\s|//.*\n|/\*(?s:.*?)\*/)*(?:await\s+)?cancel\(").expect("regex"));
            if first.as_ref().and_then(|a| a["code"].as_str()).is_some_and(|c| CANCEL.is_match(c)) {
                for r in me.running.lock().unwrap().iter().take_while(|r| !Arc::ptr_eq(r, &d)) {
                    r.end();
                }
                me.app.end_play();
                if let Some(desk) = &me.app.desk {
                    desk.cut();
                }
            }
            // Only now that its `cancel()` has been seen to: what was held back until the model had heard them would be done before it.
            me.has_heard();
            let order = me.order.clone();
            let turn = order.lock().await;
            me.programs.fetch_add(1, Ordering::SeqCst);
            let live = me.live.get_or_init(Live::start);
            let kept = crate::learned::version();
            if me.kept.swap(kept, Ordering::Relaxed) != kept {
                let _ = live.run(format!("__keep({})", json!(crate::learned::names())), false, epoch, me.clone(), Arc::new(Done { aside: true, ..Default::default() })).await;
            }
            let (mut failed, mut prose, mut held, mut early, mut next) = (false, None, String::new(), None::<String>, first);
            while let Some(a) = next.take() {
                if failed || d.quit.load(Ordering::Relaxed) {
                    next = me.fed(&mut rx, epoch).await;
                    continue;
                }
                me.app.show(json!({"t": "state", "mode": "acting"}));
                let r = if a["partial"].is_object() && !held.is_empty() {
                    // Part of a longer statement, such as an `if`, which may decide against it.
                    Ok(true)
                } else if a["partial"].is_object() {
                    let mut given = *d.given.lock().unwrap();
                    let r = me.give(&a["partial"], &mut given, &mut prose, epoch).await;
                    *d.given.lock().unwrap() = given;
                    if given > 0 {
                        me.began();
                    }
                    r.map(|_| true).map_err(|e| format!("{e:#}"))
                } else if a["early"] == true {
                    // Part of a longer statement it has to wait for that one. What it comes to is kept for what may follow it.
                    if held.is_empty() {
                        (prose, early) = (None, a["code"].as_str().map(Into::into));
                        let r = live.run(format!("__did=({}\n)", a["code"].as_str().unwrap_or_default()), false, epoch, me.clone(), d.clone()).await;
                        if r == Ok(false) {
                            // It can't be read, so nothing of it was done: all of the statement will say what is wrong with it.
                            early = None;
                        }
                        r.map_err(|e| e.replacen("__did=(", "", 1).replacen("\n)`", "`", 1))
                    } else {
                        Ok(false)
                    }
                } else {
                    prose = None;
                    let code = a["code"].as_str().unwrap_or_default();
                    static THEN: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"^\s*\.\s*(?:then|catch|finally)\b").expect("regex"));
                    let did = early.take();
                    match did.as_ref().and_then(|e| code.strip_prefix(e.as_str())) {
                        // What was waited for already is no promise any more.
                        Some(more) if THEN.is_match(more) => held = format!("await Promise.resolve(__did){more}"),
                        Some(more) => held = format!("__did{more}"),
                        None => held += code,
                    }
                    // Nothing followed, and unless it is the last its value is of no use.
                    if a["last"] != true && matches!(held.trim(), "__did" | "__did;") {
                        Ok(true)
                    } else {
                        live.run(held.clone(), a["last"] == true, epoch, me.clone(), d.clone()).await.map_err(|e| e.replacen("__did", did.as_deref().unwrap_or("__did").trim(), 1))
                    }
                };
                match r {
                    Ok(true) if a["partial"].is_null() => held.clear(),
                    Ok(_) => {}
                    Err(e) => {
                        failed = true;
                        d.end_with(if d.quit.load(Ordering::Relaxed) { "ended by `cancel`".into() } else { format!("FAILED {e}; nothing after it was run") });
                    }
                }
                next = me.fed(&mut rx, epoch).await;
            }
            if me.moved_on(epoch) {
                failed = true;
                d.end_with("stopped by the user".into());
            }
            if !d.aside && me.app.keys_lost().await {
                failed = true;
                d.end_with(KEYS_LOST.into());
            }
            if d.read.load(Ordering::Relaxed) && !d.aside {
                me.turn.lock().unwrap().mixed = true;
            }
            let picture = d.picture.lock().unwrap().clone();
            let log = folded(&d.log.lock().unwrap());
            // More was said meanwhile: that has to be answered, with a fresh look at the screen.
            let done = !failed && d.over.load(Ordering::Relaxed) && me.turn.lock().unwrap().asks == d.asks.load(Ordering::Relaxed);
            let over = done && picture.is_null();
            me.running.lock().unwrap().retain(|r| !Arc::ptr_eq(r, &d));
            crate::mark("over");
            let _ = tx.send(Some(json!({"log": log, "failed": failed, "picture": picture, "over": over, "done": done})));
            me.programs.fetch_sub(1, Ordering::SeqCst);
            drop(turn);
            // Sounds that came too late for it to see to.
            for s in std::mem::take(&mut *me.sounds.lock().unwrap()) {
                me.heard(s);
            }
        });
        Arc::new(Run { feed, parser: Default::default(), so_far, done })
    }

    /// A sound a program waits for: what it is to do then runs without the model, in the middle of a program that is waiting.
    pub fn heard(self: &Arc<Self>, sound: String) {
        if self.acting() {
            self.sounds.lock().unwrap().push(sound);
            self.snap.notify_one();
            return;
        }
        let me = self.clone();
        tokio::spawn(async move {
            let run = me.start_program(me.app.epoch.load(Ordering::SeqCst), Done { aside: true, ..Default::default() });
            let _ = run.feed.send(json!({"code": format!("__heard({})", json!(sound)), "last": true}));
            let _ = run.feed.send(Value::Null);
            let r = run.done.clone().wait_for(|v| v.is_some()).await.map(|v| v.clone().unwrap_or_default()).unwrap_or_default();
            me.seen_to(&sound, r["log"].as_str().unwrap_or_default(), r["failed"] == true);
            if !me.working() {
                me.app.show(json!({"t": "state", "mode": "idle"}));
            }
        });
    }

    pub fn next_sound(&self) -> Option<String> {
        let mut s = self.sounds.lock().unwrap();
        (!s.is_empty()).then(|| s.remove(0))
    }

    /// What was to be done after a sound is done, or failed.
    pub fn seen_to(&self, sound: &str, log: &str, failed: bool) {
        let _ = self.log.send(json!({"t": "sound", "sound": sound, "did": log, "failed": failed}));
        if failed && !log.contains("stopped by the user") {
            let why = log.lines().last().unwrap_or_default().trim_start_matches("FAILED ").trim_end_matches("; nothing after it was run");
            self.app.say(&format!("After the {sound}: {why}"), "warn", &Value::Null);
        }
    }

    /// What a program asks of the computer, timed.
    pub async fn host(&self, what: &str, a: Value, epoch: u64, d: &Done) -> Result<Value> {
        let (t0, waits) = (Instant::now(), what == "sleep" || a["do"] == "wait");
        let a_do = a["do"].as_str().map(str::to_string);
        let what_for = if a["do"].is_string() { format!("{} {}", a["do"].as_str().unwrap_or_default(), a["on"].as_str().or(a["text"].as_str()).unwrap_or_default()) } else { what.to_string() };
        crate::mark("asked");
        // Nothing of a program that has been put an end to goes on: what it was at is dropped.
        let r = tokio::select! {
            biased;
            r = self.serve(what, a, epoch, d) => r,
            // A script in a page has to be stopped there, which it sees to itself.
            _ = d.ended(), if what != "page" => Err(anyhow::anyhow!("ended")),
        };
        crate::mark("served");
        let ms = t0.elapsed().as_millis() as u64;
        let step = format!("{}: {}", if waits { "waiting" } else { "step" }, a_do.as_deref().unwrap_or(what));
        match &r {
            Err(e) if !d.quit.load(Ordering::Relaxed) && !self.moved_on(epoch) => {
                crate::record::since(&step, t0, json!({"on": what_for.trim(), "failed": true}));
                crate::record::failed(&step, json!({"on": what_for.trim(), "why": format!("{e:#}").chars().take(400).collect::<String>()}));
            }
            _ if !matches!(what, "log" | "goal" | "over" | "met" | "picture") => crate::record::since(&step, t0, json!({"on": what_for.trim()})),
            _ => {}
        }
        if !d.aside && ms > 0 {
            let mut t = self.turn.lock().unwrap();
            *(if waits { &mut t.waiting } else { &mut t.acting }) += ms;
            drop(t);
            if ms >= 600 {
                self.job.lock().unwrap().slow.push(format!("{} {ms} ms", what_for.trim().chars().take(60).collect::<String>()));
            }
        }
        r
    }

    async fn serve(&self, what: &str, a: Value, epoch: u64, d: &Done) -> Result<Value> {
        if self.moved_on(epoch) {
            bail!("stopped by the user");
        }
        if d.quit.load(Ordering::Relaxed) {
            bail!("ended");
        }
        if matches!(what, "run" | "reflex" | "draw" | "widget") {
            self.app.hold.free().await;
        }
        if !d.aside && !matches!(what, "log" | "picture" | "sleep" | "met" | "over" | "goal" | "lookup" | "desktop" | "guide" | "kept" | "went" | "remember") {
            self.began();
        }
        if !matches!(what, "act" | "log" | "met" | "over" | "goal" | "guide" | "went" | "remember") {
            d.read.store(true, Ordering::Relaxed);
        }
        // What a guessed wait goes by: the last thing done to the page or app, or what it has seen come.
        let acted = if matches!(what, "log" | "picture" | "goal" | "guide" | "kept" | "went" | "remember" | "over") {
            None
        } else {
            let mut acted = d.acted.lock().unwrap();
            match what {
                // Words said in between change nothing on the screen.
                "act" if a["do"] == "say" => acted.clone(),
                "act" => std::mem::replace(&mut *acted, a["do"].as_str().map(Into::into)),
                "met" => acted.replace("wait".into()),
                _ => acted.take(),
            }
        };
        // What a program reads right after doing something is to be what came of it.
        if matches!(what, "see" | "read") && acted.is_some() {
            self.app.calmed().await;
        }
        Ok(match what {
            "act" => {
                let had = std::mem::take(&mut *d.given.lock().unwrap());
                let r = tokio::select! {
                    // First: what waited for the end of their sentence is let go in the same moment as it is put an end to.
                    biased;
                    _ = d.ended() => bail!("ended"),
                    r = async { if d.aside { self.app.act(&a, epoch).await } else { self.step(&a, had, epoch).await } } => r?,
                };
                let enter = |k: &str| ["enter", "return", "ctrl+enter"].iter().any(|e| k.eq_ignore_ascii_case(e));
                if a["enter"] == true || a["do"] == "key" && a["text"].as_str().is_some_and(enter) || a["do"] == "click" && a["on"].as_str().is_some_and(|on| crate::gate::press(on).is_some()) {
                    d.sent.store(true, Ordering::Relaxed);
                }
                if a["do"] == "say" && !d.aside {
                    self.turn.lock().unwrap().told_them = a["text"].as_str().unwrap_or_default().trim().into();
                }
                d.add(r.clone());
                r.into()
            }
            "read" => {
                let r = self.app.act(&json!({"do": "read", "text": a["on"]}), epoch).await?;
                r.trim_start_matches("<page>\n").trim_end_matches("\n</page>").into()
            }
            "see" => match if a["all"] == true && a["window"].is_null() { self.app.every().await? } else { None } {
                Some(all) => all,
                None => self.app.look_at("program", true, 400, a["window"].as_str()).await?.into(),
            },
            "page" => {
                if self.app.elsewhere().await {
                    bail!("there is no page() in this window, which is the user's own. Go on here all the same, where they see it: see, read, click, type, paste, key, scroll, media and reflex do it, and drag([place, place, …]) draws freehand");
                }
                let script = json!({"do": "script", "text": a["code"], "ms": 30_000});
                tokio::select! {
                    r = self.app.act(&script, epoch) => drop(r?),
                    // What it left running in the page would go on.
                    _ = d.ended() => {
                        if let Some(b) = self.app.browser_ready() {
                            b.halt_script().await;
                        }
                        bail!("ended")
                    }
                }
                self.app.returned()
            }
            "run" => {
                let r = self.app.run(a["command"].as_str().unwrap_or_default()).await?;
                match r.strip_prefix("exit 0\n") {
                    Some(t) => t.trim_end().into(),
                    None => bail!("{r}"),
                }
            }
            "lookup" => {
                let q = a["question"].as_str().unwrap_or_default().trim();
                if q.is_empty() {
                    bail!("lookup needs a question");
                }
                let stop = self.app.stopped.notified();
                let t = tokio::select! {
                    r = engine::look_up(&self.choice, q) => r?,
                    _ = stop => bail!("stopped by the user"),
                };
                let t = prompt::outside(&t);
                d.add(format!("looked up \"{q}\": {t}"));
                t.into()
            }
            "desktop" => {
                let t = prompt::outside(&crate::system::ways().await?);
                d.add(t.clone());
                t.into()
            }
            "goal" => {
                let text: String = a["text"].as_str().unwrap_or_default().trim().chars().take(40).collect();
                if let Some(g) = self.goal.lock().unwrap().as_mut() {
                    g.label = text.clone();
                }
                self.app.show(json!({"t": "goal", "text": text}));
                Value::Null
            }
            "later" => {
                let text = |k: &str| a[k].as_str().unwrap_or_default().to_string();
                let mut book = crate::timed::book().lock().unwrap();
                let told = if let Some(id) = a["drop"].as_u64() {
                    format!("taken back: {}", book.remove(id as u32)?)
                } else if a["when"].is_null() {
                    let all = book.list();
                    if all.is_empty() { "no timed jobs".into() } else { all.join("\n") }
                } else {
                    format!("set {}", book.add(&text("when"), &text("what"), &text("every"), crate::timed::now())?)
                };
                d.add(told.clone());
                told.into()
            }
            "kept" => crate::learned::code(a["name"].as_str().unwrap_or_default()).ok_or_else(|| anyhow::anyhow!("that program isn't kept any more"))?.into(),
            "went" => {
                let name = a["name"].as_str().unwrap_or_default();
                let code = crate::learned::code(name);
                self.job.lock().unwrap().went.kept = true;
                crate::learned::went(name, a["well"] == true, a["ms"].as_u64().unwrap_or_default());
                if a["well"] != true
                    && let Some(code) = code
                {
                    self.job.lock().unwrap().broke.push(name.into());
                    crate::record::failed("a kept program", json!({"name": name}));
                    if d.sent.load(Ordering::Relaxed) {
                        d.add("Something was sent before it failed, so its message may have arrived: look for it on the screen, and don't send it again if it stands there.".into());
                    }
                    d.add(format!("{name} failed. It is:\n{code}\nDo the rest another way; what works then is kept in its place."));
                }
                Value::Null
            }
            "guide" => {
                let name = a["name"].as_str().unwrap_or_default();
                let text = prompt::guide(name).ok_or_else(|| anyhow::anyhow!("there is no guide \"{name}\"; there are draw, widget and reflex"))?;
                self.told.lock().unwrap().insert(format!("guide {name}"));
                d.add(format!("<guide>\n{text}\n</guide>"));
                Value::Null
            }
            "remember" => {
                let old = a["instead"].as_str().map(str::to_string);
                crate::learned::wish(a["text"].as_str().filter(|t| !t.is_empty()), old.as_slice());
                Value::Null
            }
            "over" => {
                d.over.store(true, Ordering::Relaxed);
                Value::Null
            }
            "log" => {
                d.add(a["text"].as_str().unwrap_or_default().chars().take(6000).collect());
                Value::Null
            }
            "picture" => {
                // Seconds to look back, or an area; none means all of the screen as it is.
                *d.picture.lock().unwrap() = [&a["past"], &a["area"]].into_iter().find(|v| !v.is_null()).cloned().unwrap_or(json!([]));
                Value::Null
            }
            "draw" => {
                let h = &a["o"];
                self.app.erase_same(h);
                let id = self.app.drawing_id(h);
                for s in a["shapes"].as_array().into_iter().flatten() {
                    self.app.stroke(&id, s.clone(), &h["ttl"]).await?;
                }
                id.into()
            }
            "erase" => {
                self.app.erase(a["id"].as_str());
                Value::Null
            }
            "widget" => {
                let mut v = a;
                v["t"] = if v["html"].is_null() { "widget_close" } else { "widget" }.into();
                if v["t"] == "widget" {
                    self.app.place_widget(&mut v).await;
                }
                self.app.show(v);
                Value::Null
            }
            "reflex" if a["code"].is_null() => {
                if let Some(p) = self.app.end_play() {
                    p.end().await;
                }
                Value::Null
            }
            "reflex" => self.app.reflex(a["code"].as_str().unwrap_or_default(), area(&a["area"]), a["seconds"].as_f64().unwrap_or(30.0) as f32, a["tell"].as_f64().map(|t| t as f32), d.quit.clone()).await?.into(),
            "room" => self.app.rooms().await?,
            "when" => self.app.want(a["sound"].as_str().unwrap_or_default(), a["on"] == true)?.into(),
            "listen" => {
                let rule = crate::called::Rule::new(a["rule"].as_str().unwrap_or_default().trim(), a["until"].as_str().unwrap_or_default())?;
                if rule.text.is_empty() {
                    // Else the listener goes on expecting what they had to say first.
                    self.jobs.lock().unwrap().clear();
                    *self.goal.lock().unwrap() = None;
                }
                *self.app.rule.lock().unwrap() = rule;
                Value::Null
            }
            "called" => {
                self.app.called.add(a["name"].as_str().unwrap_or_default())?;
                Value::Null
            }
            "speech" => {
                let how = self.app.speech.turn(a["on"] == true).await?;
                // A program that ends the turn itself is never looked at again.
                how.as_str().into_iter().for_each(|h| self.note(h.into()));
                how
            }
            "colors" => {
                self.app.show(crate::app::dyed(&a)?);
                Value::Null
            }
            "voice" => self.app.speech.voice(a["name"].as_str().unwrap_or_default()).await?,
            "clone" => self.app.speech.open().await?,
            "met" => Value::Null,
            "sleep" => {
                let stop = self.app.stopped.notified();
                let ms = std::time::Duration::from_millis(a["ms"].as_u64().unwrap_or(0).min(60_000));
                // A time they named is theirs.
                let timed = ms > crate::app::LONG_WAIT && self.goal.lock().unwrap().as_ref().is_some_and(|g| ["second", "minute", "hour"].iter().any(|w| g.text.to_lowercase().contains(w)));
                tokio::select! {
                    _ = self.app.pause(ms, acted.as_deref(), a["rest"] == true && !d.aside && !timed) => {}
                    _ = stop => bail!("stopped by the user"),
                }
                Value::Null
            }
            _ => bail!("there is no {what}"),
        })
    }

    /// Shows or types what there is so far of a text the model is still writing.
    async fn give(&self, a: &Value, given: &mut usize, prose: &mut Option<bool>, epoch: u64) -> Result<()> {
        let text = a["text"].as_str().unwrap_or_default();
        let Some(new) = text.get(*given..).filter(|n| !n.is_empty()) else { return Ok(()) };
        match a["do"].as_str() {
            // How large letters are that fill a box is known once all of them are there.
            Some("say") if a["size"] != "fill" => {
                let mut near = None;
                if *given == 0 {
                    self.app.act(&json!({"do": "say", "partial": true}), epoch).await?;
                    near = self.app.wish(&a["at"]).await;
                }
                self.app.say_more(new, *given == 0, a, near);
            }
            // Only running text, and only once there is enough of it: a name or a search goes in whole.
            Some("type") if new.len() >= 24 && *prose != Some(false) => {
                let Some(on) = a["on"].as_str() else { return Ok(()) };
                if prose.is_none() {
                    *prose = self.app.takes_prose(on).await;
                }
                if *prose != Some(true) {
                    return Ok(());
                }
                self.app.act(&json!({"do": "type", "on": on, "text": new, "append": *given > 0 || a["append"] == true}), epoch).await?;
            }
            _ => return Ok(()),
        }
        *given = text.len();
        Ok(())
    }

    /// The next action the model has written; None at the end of the list, or once halted, when the end may never come.
    async fn fed(&self, rx: &mut mpsc::UnboundedReceiver<Value>, epoch: u64) -> Option<Value> {
        let stop = self.app.stopped.notified();
        if self.app.epoch.load(Ordering::SeqCst) != epoch {
            return None;
        }
        tokio::select! {
            a = rx.recv() => a.filter(|a| !a.is_null()),
            _ = stop => None,
        }
    }

    /// The epoch new work belongs to. Work the model writes after being halted belongs to none, so it never runs.
    fn now(&self) -> u64 {
        if self.halting.load(Ordering::SeqCst) { u64::MAX } else { self.app.epoch.load(Ordering::SeqCst) }
    }

    fn began(&self) {
        let mut t = self.turn.lock().unwrap();
        if t.first_act.is_none() {
            t.first_act = t.asked.map(|x| x.elapsed().as_secs_f64() * 1000.0);
        }
    }

    /// A tool call arriving over MCP. With its result go the messages that have come in until then.
    pub async fn call(self: &Arc<Self>, who: &str, name: &str, args: &Value, use_id: &str) -> Result<Out> {
        let r = self.carry_out(who, name, args, use_id).await;
        // It has what it asked for, so what follows is its own time.
        *self.clock.lock().unwrap() = Clock { from: Instant::now(), given: true, began: None, wrote: None };
        let mut t = self.turn.lock().unwrap();
        t.told = t.asks;
        r
    }

    async fn carry_out(self: &Arc<Self>, who: &str, name: &str, args: &Value, use_id: &str) -> Result<Out> {
        if self.halting.load(Ordering::SeqCst) {
            bail!("stopped by the user");
        }
        if name != "go" {
            bail!("unknown tool {name}");
        }
        let started = self.runs.lock().unwrap().remove(use_id);
        let run = started.unwrap_or_else(|| {
            // It wasn't seen being written (another CLI, or it was cut, or the call was here first): run it from the finished arguments.
            *self.early.lock().unwrap() = use_id.into();
            let r = self.begin();
            let all = Code::whole(args["code"].as_str().unwrap_or_default());
            for (i, s) in all.iter().enumerate() {
                let _ = r.feed.send(json!({"code": s, "last": i + 1 == all.len()}));
            }
            let _ = r.feed.send(Value::Null);
            r
        });
        crate::trace(&format!("go: {}", args["code"].as_str().unwrap_or_default()));
        {
            let mut j = self.job.lock().unwrap();
            j.programs += 1;
            j.add(format!("program:\n{}", args["code"].as_str().unwrap_or_default()));
        }
        let mut done = run.done.clone();
        let began = tokio::time::Instant::now();
        let through = async { done.wait_for(|v| v.is_some()).await.map(drop) };
        // One that takes long is looked at while it runs.
        let (me, long) = (self.clone(), run.clone());
        tokio::spawn(async move {
            for s in (1u32..).map(|n| 20 * n) {
                tokio::time::sleep(std::time::Duration::from_secs(20)).await;
                if long.done.borrow().is_some() {
                    return;
                }
                let screen = me.app.look("hub", false, 90).await.unwrap_or_default();
                let log = folded(&long.so_far.log.lock().unwrap());
                me.job.lock().unwrap().add(format!("[still running after {s} s; so far:\n{log}\nthe screen now: {}]", screen.chars().take(800).collect::<String>()));
                me.glance();
            }
        });
        tokio::select! {
            r = through => r?,
            _ = async {
                tokio::select! {
                    _ = self.more.notified() => tokio::time::sleep(std::time::Duration::from_millis(150)).await,
                    // Most programs are over soon, and then it is told with what they came to. Told sooner it hardly ever ended one: 2 of 46 within 8 s, 10 of 29 later.
                    _ = self.hinted.notified() => tokio::select! {
                        _ = tokio::time::sleep_until(began + std::time::Duration::from_secs(8)) => {}
                        _ = self.more.notified() => {}
                    },
                }
            } => {
                // The user spoke: the model hears it now, and the program goes on.
                run.so_far.asks.store(self.turn.lock().unwrap().asks, Ordering::Relaxed);
                let log = folded(&std::mem::take(&mut *run.so_far.log.lock().unwrap()));
                self.job.lock().unwrap().add(format!("so far:\n{log}"));
                let advice = self.advice();
                self.going.lock().unwrap().push(run.clone());
                // With a picture: the one its program asked for comes at the end of that, and without any it would first have to look.
                let (screen, small) = tokio::join!(self.app.look(who, false, 90), self.glimpse());
                let screen = screen.unwrap_or_else(|e| e.to_string());
                let told = |t: String| match small { Some((n, j)) => Out::Image(format!("{t}\n{n}"), j), None => Out::Text(t) };
                if let Some(a) = advice {
                    return Ok(told(format!("(This program is still running and goes on by itself; reply `-` to leave it to it. A new program waits for it to end, unless its first statement is `cancel()`, which ends it at once.)\n<done>\n{}\n</done>{a}\n\n<screen>\n{}\n</screen>", prompt::outside(&log), prompt::outside(&screen))));
                }
                return Ok(told(format!("(They said something, so you are told now. This program is still running and goes on by itself. Reply `-` to leave it to it, or, if they asked something, \
with just the answer. A new program waits for this one to end, unless its first statement is `cancel()`, which ends this one at once.)\n<done>\n{}\n</done>\n\n<screen>\n{}\n</screen>", prompt::outside(&log), prompt::outside(&screen))));
            }
        }
        let mut r = run.done.borrow().clone().unwrap_or_default();
        let before = std::mem::take(&mut *self.going.lock().unwrap());
        if !before.is_empty() {
            let (log, failed) = ended(&before);
            r["log"] = format!("{log}\n{}", r["log"].as_str().unwrap_or_default()).into();
            if failed {
                (r["over"], r["done"]) = (false.into(), false.into());
            }
        }
        self.turn.lock().unwrap().done = r["done"] == true;
        {
            let mut j = self.job.lock().unwrap();
            (j.rough, j.failed) = (j.rough || r["failed"] == true, j.failed || r["failed"] == true);
            j.came_to(r["log"].as_str().unwrap_or_default());
        }
        let looked = Instant::now();
        crate::mark("looks");
        crate::trace(&format!("came to: {}", r["log"].as_str().unwrap_or_default().chars().take(600).collect::<String>()));
        let log = format!("<done>\n{}\n</done>", prompt::outside(r["log"].as_str().unwrap_or_default()));
        let told = |still: &[String]| if still.is_empty() { log.clone() } else { format!("{log}\n(Nothing at all changed on the screen where you clicked or dragged: {}.)", still.join("; ")) };
        // Who works by places has to see what came of it, and so has who is told little by a window. After a failure it would ask for one, which takes a turn.
        let past = r["picture"].as_f64();
        let shot = (past.is_none() && (!r["picture"].is_null() || r["failed"] == true || self.app.by_place() || self.app.blind.load(Ordering::Relaxed))).then(|| area(&r["picture"]));
        // Pressed, and nothing came of it: that isn't done, whatever the program thought.
        let first = if r["over"] == true { Some(self.app.unmoved().await) } else { None };
        if first.as_ref().is_some_and(|s| s.is_empty()) {
            self.over.store(true, Ordering::SeqCst);
            self.turn.lock().unwrap().over = true;
            return Ok(Out::Text(log));
        }
        let seen = async {
            let still = async { match first { Some(s) => s, None => self.app.unmoved().await } };
            let ((screen, picture), still) = tokio::join!(self.app.outcome(who, 90, shot), still);
            (screen.unwrap_or_else(|e| e.to_string()), picture, still)
        };
        let (screen, mut picture, still) = tokio::select! {
            s = seen => s,
            _ = async {
                self.more.notified().await;
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            } => ("(the page is still loading)".into(), None, vec![]),
        };
        crate::mark("seen");
        let mut done = told(&still);
        // The input method can be slower to give a key back than the program was to end.
        if self.app.keys_lost().await {
            done = format!("{done}\n{KEYS_LOST}");
        }
        if let Some(a) = self.advice() {
            done += &a;
        }
        self.job.lock().unwrap().add(format!("[the screen now: {}]", head(&screen)));
        self.glance();
        let text = format!("{done}\n\n<screen>\n{}\n</screen>", prompt::outside(&screen));
        if let Some(secs) = past {
            picture = Some(self.app.past(secs).await);
        }
        // How a play went says more than how the screen is after it.
        let strip = self.app.strip.lock().unwrap().is_some();
        if picture.is_none() && !strip && (shot.is_some() || self.app.blind.load(Ordering::Relaxed) || self.app.untold()) {
            self.app.still().await;
            picture = Some(self.app.screenshot(shot.flatten()).await);
        }
        let picture = self.app.with_strip(picture).await;
        self.turn.lock().unwrap().looking += looked.elapsed().as_millis() as u64;
        crate::record::since("looking after a program", looked, Value::Null);
        crate::mark("result");
        let Some(picture) = picture else { return Ok(Out::Text(text)) };
        // Without it, what the program did still has to be told, or it would be done again.
        Ok(match picture {
            Ok((n, j)) => Out::Image(format!("{text}\n{n}"), j),
            Err(e) => Out::Text(format!("{text}\n(no picture: {e:#})")),
        })
    }
}

/// What a program did, line by line; the same thing done over and over takes one line.
fn folded(log: &[String]) -> String {
    log.chunk_by(|a, b| a == b).map(|c| if c.len() > 2 { format!("{} (×{})", c[0], c.len()) } else { c.join("\n") }).collect::<Vec<_>>().join("\n")
}

/// What programs did since the model last heard of them, and whether one failed.
fn ended(runs: &[Arc<Run>]) -> (String, bool) {
    let all: Vec<Value> = runs.iter().filter_map(|r| r.done.borrow().clone()).collect();
    (all.iter().filter_map(|r| r["log"].as_str()).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n"), all.iter().any(|r| r["failed"] == true))
}

fn fresh_at() -> u64 {
    std::env::var("DIVE_FRESH_AT").ok().and_then(|v| v.parse().ok()).unwrap_or(FRESH_AT)
}

/// The first lines of a screen, which say which app, site and page it is.
fn head(screen: &str) -> String {
    screen.lines().take(3).collect::<Vec<_>>().join("\n").chars().take(600).collect()
}

fn area(v: &Value) -> Option<[i32; 4]> {
    v.as_array()?.iter().map(|v| v.as_f64().map(|f| f as i32)).collect::<Option<Vec<_>>>()?.try_into().ok()
}

pub fn write_private(p: &std::path::Path, s: &str) -> Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = std::fs::OpenOptions::new().create(true).write(true).truncate(true).mode(0o600).open(p)?;
    f.write_all(s.as_bytes())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_coach_is_asked_when_it_helps() {
        let mut j = super::Job::default();
        assert!(!j.needs_coach() && j.needs_coach(), "said once it may be early; twice in a row it isn't");
        j.failed = true;
        assert!(!j.needs_coach(), "its advice needs time");
        j.programs += 3;
        assert!(j.needs_coach() && !j.needs_coach());
        let mut j = super::Job { failed: true, ..Default::default() };
        assert!(j.needs_coach(), "at once after a step that failed");
    }

    #[test]
    fn asks_again_only_what_may_pass() {
        for (why, again) in [
            ("Failed to refresh OAuth token: another process is refreshing it. This is usually transient", true),
            ("API Error: 529 overloaded", true),
            ("You've hit your 5-hour limit · resets 2:50pm", false),
            ("the server says 401: check the key", false),
        ] {
            assert_eq!(super::passing(why), again, "{why}");
        }
    }
}
