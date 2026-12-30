//! Ties the parts together: the socket every part connects to, and what happens with each thing the user says.
use crate::app::{App, Out, apps};
use crate::brain::{Brain, THAT_WAS_IT, write_private};
use crate::ear::{Ear, Heard};
use crate::intake::{self, Say};
use crate::mcp::line;
use crate::{matching, paths, skills};
use anyhow::{Context, Result, bail};
use base64::Engine;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::{broadcast, mpsc};

struct Hub {
    app: Arc<App>,
    brain: Arc<Brain>,
    token: String,
    /// Spoken and typed requests, handled strictly in order.
    inbox: mpsc::UnboundedSender<Said>,
    ear: Ear,
    /// Utterance that already halted the work, so its later words don't halt what they ask for.
    braked: AtomicU64,
    typed: AtomicU64,
    /// The last halt: when, and which utterance or typed message asked for it. What was asked before it no longer counts.
    cut: Mutex<Option<(Instant, u64)>>,
    /// What started the work that is running.
    from: AtomicU64,
    /// The sentence that was handed over last, and which of its words the work already knows about.
    given: Mutex<(u64, String)>,
    /// Halted, and nothing said since: a widget may not start new work by itself.
    hushed: AtomicBool,
    /// The sentence being said, last, and those before it: talk rarely comes as a single sentence, and a verdict on half of one can come when the next has begun.
    speech: Mutex<Vec<Speech>>,
    /// What the user was shown lately, which much of what they say answers to.
    shown: Mutex<Vec<(Instant, String)>>,
    /// What was decided about the last sentence that sounded like "stop": which one, its words, the verdict.
    weighed: tokio::sync::Mutex<(u64, String, Option<Heard>)>,
    /// When the user was last told that nobody is listening for "stop".
    warned: Mutex<Option<Instant>>,
    /// When they last called us by name, or went on talking to us after that.
    called: Mutex<Option<Instant>>,
    /// Sentences their rule kept from us that would have been for us, and when they were last told.
    missing: Mutex<(Vec<Instant>, Option<Instant>)>,
    /// The request being carried out without the model.
    quick: Mutex<Option<String>>,
    /// Somebody is speaking right now, words or not.
    voiced: AtomicBool,
    voice: broadcast::Sender<Value>,
    guess: Mutex<String>,
    media: AtomicBool,
    /// Something is playing aloud, so not every voice is the user's.
    aloud: AtomicBool,
    /// The user turned the microphone off, for a voice part that connects later too.
    muted: AtomicBool,
    /// The voice program takes that sound out of what it hears, so the words are the user's or the room's again.
    clear: AtomicBool,
}

#[derive(Clone)]
struct Speech {
    utt: u64,
    text: String,
    whole: bool,
    began: Instant,
    at: Instant,
    /// When the last new word came.
    grew: Instant,
    /// Some of it came as a clause, so it wasn't just a cough.
    said: bool,
    /// It is meant for us.
    ours: bool,
    /// The model has a part of it.
    taken: bool,
    /// Nothing more of it is coming, and what came has been seen to.
    over: bool,
    /// It was cut short to begin on it.
    cut: bool,
    /// When the last piece of it came.
    sent: Option<Instant>,
    /// Pieces of it that didn't seem meant for us.
    left: Vec<String>,
    /// They were left out for a rule of theirs, so only our name brings them back.
    ruled: bool,
    /// Said much more quietly than what was around it: perhaps a television, or perhaps they lowered their voice.
    behind: bool,
    /// Heard far above what the computer plays: neither that nor our own voice.
    plain: bool,
    /// Pieces of it that were done at once, without the model.
    did: Vec<String>,
    /// The bead has shown that it was heard.
    nodded: bool,
}

/// How far back the listener is told what was said and shown.
const LATELY: Duration = Duration::from_secs(120);
/// How long something that didn't seem meant for us can still turn out to belong to what is.
const BELONGS: Duration = Duration::from_secs(30);
/// For so long after they called us, or after words that were for us since then, we are in conversation and no rule of theirs is in the way.
const TALKING_TO_US: Duration = Duration::from_secs(30);
/// How long it has to be quiet before a rule for the time of a video ends.
const VIDEO_OVER: Duration = Duration::from_secs(60);
/// A sentence without a new word for so long isn't being said any more, whatever became of its end.
const SILENT: Duration = Duration::from_secs(5);
/// Unless a voice is still heard: on a busy computer its words can be many seconds late.
const LATE: Duration = Duration::from_secs(15);
/// Goes to the model when the end of a sentence it has the first part of brought nothing new.
/// `doing`, for the rest of a sentence whose first part is being worked on; else it looks like a change of mind about its beginning.
const BEGUN: &str = "what this very sentence asks for, begun while they are still saying it";

struct Said {
    text: String,
    /// The utterance it belongs to; 0 = typed.
    utt: u64,
    /// The user finished the sentence.
    whole: bool,
    at: Instant,
    /// The utterance, or a number of its own for what was typed.
    id: u64,
    /// The verdict on it, when it was said while something was running.
    heard: Option<tokio::task::JoinHandle<Option<Heard>>>,
    /// For the model alone, never a shortcut.
    aside: bool,
    /// The whole sentence, heard better at its end: it takes the place of all pieces before.
    instead: bool,
    /// It began with "then" or the like, so what came before it stays as it was.
    then: bool,
}

/// Typed messages are numbered from here, apart from the spoken ones.
const TYPED: u64 = 1 << 40;

/// Actions that do no harm when a voice in the room set them off, so they needn't wait for the listener.
fn mild(actions: &[Value]) -> bool {
    actions.iter().all(|a| matches!(a["do"].as_str(), Some("open" | "scroll" | "media" | "back" | "forward" | "screenshot")) || a["do"] == "tab" && a["on"] != "close" && a["op"] != "close")
}

fn token() -> Result<String> {
    use std::io::Read;
    let mut b = [0u8; 24];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut b)?;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b))
}

pub async fn run(args: &[String]) -> Result<()> {
    let flag = |f: &str| args.iter().any(|a| a == f);
    let (brain, ear) = crate::settings::choose(args).await?;
    let sock = paths::socket();
    if UnixStream::connect(&sock).await.is_ok() {
        bail!("Computer Dive is already running");
    }
    let _ = std::fs::remove_file(&sock);
    let listener = UnixListener::bind(&sock).with_context(|| format!("opening {}", sock.display()))?;
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&sock, std::fs::Permissions::from_mode(0o600))?;
    let token = token()?;
    write_private(&paths::runtime().join("token"), &token)?;

    let app = App::new(flag("--careful") || std::env::var_os("DIVE_CAREFUL").is_some()).await;
    eprintln!("dive: brain {} {} {}, listener {} {}", brain.provider.name(), brain.model(), brain.effort(), ear.provider.name(), ear.model());
    if let Some(p) = crate::record::start() {
        eprintln!("dive: this session is logged in {}", p.display());
        crate::record::add("core", json!({"brain": [brain.provider.name(), brain.model(), brain.effort()], "listener": [ear.provider.name(), ear.model()], "args": args}));
    }
    let brain = Brain::new(app.clone(), brain, token.clone());
    let (inbox, mut rx) = mpsc::unbounded_channel();
    let hub = Arc::new(Hub { app: app.clone(), brain: brain.clone(), token: token.clone(), inbox, ear: Ear::new(ear), braked: AtomicU64::new(0), typed: AtomicU64::new(0), cut: Default::default(), from: AtomicU64::new(0), given: Default::default(), hushed: AtomicBool::new(false), speech: Default::default(), shown: Default::default(), weighed: Default::default(), warned: Default::default(), called: Default::default(), missing: Default::default(), quick: Default::default(), voiced: AtomicBool::new(false), voice: broadcast::channel(64).0, guess: Default::default(), media: AtomicBool::new(false), aloud: AtomicBool::new(false), muted: AtomicBool::new(false), clear: AtomicBool::new(false) });

    // What it decides, and what the user is shown.
    for (from, mut feed) in [("core", brain.log.subscribe()), ("shown", app.ui.subscribe())] {
        tokio::spawn(async move {
            loop {
                match feed.recv().await {
                    Ok(v) if matches!(v["t"].as_str(), Some("level" | "vad")) => {}
                    Ok(v) => crate::record::add(from, v),
                    Err(broadcast::error::RecvError::Lagged(n)) => crate::record::add(from, json!({"missed": n})),
                    Err(_) => break,
                }
            }
        });
    }
    let (h, mut feed) = (hub.clone(), app.ui.subscribe());
    tokio::spawn(async move {
        loop {
            match feed.recv().await {
                Ok(v) if v["t"] == "say" => h.showed(v["text"].as_str().unwrap_or_default()),
                Err(broadcast::error::RecvError::Closed) => break,
                _ => {}
            }
        }
    });
    let h = hub.clone();
    tokio::spawn(async move {
        while let Ok((s, _)) = listener.accept().await {
            let h = h.clone();
            tokio::spawn(async move {
                let _ = h.client(s).await;
            });
        }
    });
    let h = hub.clone();
    tokio::spawn(async move {
        let mut next = None;
        while let Some(s) = match next.take() {
            Some(s) => Some(s),
            None => rx.recv().await,
        } {
            h.request(s, &mut rx, &mut next).await;
        }
    });

    // Everything slow starts now and side by side, so nothing is slow later.
    let t = Instant::now();
    let warm = async {
        if flag("--no-model") {
            return Ok(());
        }
        brain.start().await?;
        brain.warm().await
    };
    let ear = async {
        if flag("--no-model") {
            return Ok(());
        }
        hub.ear.start().await
    };
    // Its own browser only comes up by itself where addresses open in it.
    let browser = async {
        if app.own {
            return app.browser().await.map(drop);
        }
        app.find_browser().await;
        Ok(())
    };
    let (b, m, e) = tokio::join!(browser, warm, ear);
    if let Err(e) = e {
        eprintln!("dive: listener: {e:#}");
    }
    if let Err(e) = b {
        eprintln!("dive: {e:#}");
    }
    if let Err(e) = m {
        eprintln!("dive: model: {e:#}");
    }
    let mut kids = vec![];
    let repo = paths::repo();
    let mut part = |cmd: std::path::PathBuf, script: std::path::PathBuf| {
        if script.exists() {
            match tokio::process::Command::new(&cmd).arg(&script).env("DIVE_SOCK", &sock).env("DIVE_TOKEN", &token).stdin(std::process::Stdio::null()).kill_on_drop(true).spawn() {
                Ok(c) => {
                    if script.ends_with("voice/dive_voice.py") {
                        crate::system::first(c.id());
                    }
                    kids.push(c);
                }
                Err(e) => eprintln!("dive: {}: {e}", script.display()),
            }
        }
    };
    if !flag("--no-ui") {
        hub.app.watched.store(true, Ordering::Relaxed);
        part("/usr/bin/python3".into(), repo.join("ui/host/dive_ui.py"));
    }
    let (h, mut want) = (hub.clone(), hub.app.sounds.subscribe());
    tokio::spawn(async move {
        while want.changed().await.is_ok() {
            let _ = h.voice.send(json!({"t": "sounds", "want": *want.borrow_and_update()}));
        }
    });
    tokio::spawn(hub.app.clone().keep_eyes(hub.brain.busy.subscribe()));
    crate::speech::Speech::start(&hub.app, sock.clone(), token.clone(), hub.voice.clone());
    if !flag("--no-voice") {
        let h = hub.clone();
        tokio::spawn(async move {
            let e = crate::sound::watch(|on| {
                h.aloud.store(on, Ordering::Relaxed);
                h.app.speech.loud.store(on, Ordering::Relaxed);
                let _ = h.voice.send(json!({"t": "duck", "on": on}));
                if !on && h.app.rule.lock().unwrap().quiet {
                    let h = h.clone();
                    tokio::spawn(async move {
                        tokio::time::sleep(VIDEO_OVER).await;
                        let mut rule = h.app.rule.lock().unwrap();
                        if rule.quiet && !h.aloud.load(Ordering::Relaxed) {
                            *rule = Default::default();
                        }
                    });
                }
            });
            if let Err(e) = e.await {
                eprintln!("sound: {e:#}; words from a playing video may be taken for yours");
            }
        });
        part(repo.join("stt/.venv/bin/python"), repo.join("voice/dive_voice.py"));
    }
    if let Some(d) = &app.desk {
        crate::system::swift_way(&d.bus, true).await;
    }
    println!("ready in {} ms", t.elapsed().as_millis());
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    tokio::select! { _ = tokio::signal::ctrl_c() => {}, _ = term.recv() => {} }
    app.stop();
    if let Some(d) = &app.desk {
        let _ = tokio::time::timeout(std::time::Duration::from_secs(1), crate::system::swift_way(&d.bus, false)).await;
    }
    let _ = std::fs::remove_file(&sock);
    if let Some(d) = &app.desk {
        d.end_paste().await;
    }
    Ok(())
}

impl Hub {
    async fn client(self: &Arc<Self>, s: UnixStream) -> Result<()> {
        let (r, w) = s.into_split();
        let mut lines = BufReader::new(r).lines();
        let hello: Value = serde_json::from_str(&lines.next_line().await?.unwrap_or_default())?;
        if hello["token"] != self.token.as_str() {
            bail!("bad token");
        }
        let role = hello["role"].as_str().unwrap_or_default().to_string();
        let (tx, mut rx) = mpsc::unbounded_channel::<Value>();
        let mut w = w;
        tokio::spawn(async move {
            while let Some(v) = rx.recv().await {
                if line(&mut w, &v).await.is_err() {
                    break;
                }
            }
        });
        let feed = match role.as_str() {
            "ui" => Some(self.app.ui.subscribe()),
            "voice" => Some(self.voice.subscribe()),
            _ => None,
        };
        let pipe = feed.map(|mut f| {
            let tx = tx.clone();
            tokio::spawn(async move {
                loop {
                    match f.recv().await {
                        Ok(v) => {
                            if tx.send(v).is_err() {
                                break;
                            }
                        }
                        Err(broadcast::error::RecvError::Lagged(_)) => {}
                        Err(_) => break,
                    }
                }
            })
        });
        if role == "speak" {
            self.app.speech.joined(tx.clone());
        }
        if role == "voice" {
            self.clear.store(false, Ordering::Relaxed);
            let _ = tx.send(json!({"t": "duck", "on": self.aloud.load(Ordering::Relaxed)}));
            let _ = tx.send(json!({"t": "sounds", "want": *self.app.sounds.borrow()}));
            if self.muted.load(Ordering::Relaxed) {
                let _ = tx.send(json!({"t": "mic", "on": false}));
            }
        }
        // A part that dies leaves an error here, not an end.
        while let Ok(Some(l)) = lines.next_line().await {
            let Ok(m) = serde_json::from_str::<Value>(&l) else { continue };
            self.message(&role, &hello, m, &tx).await;
        }
        if role == "voice" {
            self.fell_silent();
        }
        if role == "speak" {
            self.app.speech.left(&self.app, self.muted.load(Ordering::Relaxed));
        }
        if let Some(p) = pipe {
            p.abort();
        }
        Ok(())
    }

    async fn message(self: &Arc<Self>, role: &str, hello: &Value, m: Value, tx: &mpsc::UnboundedSender<Value>) {
        if matches!(role, "voice" | "ui") && !matches!(m["t"].as_str(), Some("level" | "ui_bounds" | "note")) {
            crate::record::add(role, m.clone());
        }
        let m = if role == "voice" && matches!(m["t"].as_str(), Some("partial" | "clause")) && (m["text"] != "" || m["whole"].is_string()) {
            let (ends, utt) = (m["final"] == true, m["utt"].as_u64().unwrap_or(0) + 1);
            let Some(m) = self.app.speech.heard(m) else {
                // Only we ourselves.
                if ends {
                    self.over(utt);
                }
                return;
            };
            m
        } else {
            m
        };
        let text = m["text"].as_str().unwrap_or_default().to_string();
        match (role, m["t"].as_str().unwrap_or_default()) {
            ("speak", _) => self.app.speech.message(&self.app, &m, self.muted.load(Ordering::Relaxed)),
            ("ui", "clone") => self.app.speech.panel(m["do"].as_str().unwrap_or_default()),
            ("mcp", "call") => {
                let (h, tx, who) = (self.clone(), tx.clone(), hello["worker"].as_str().unwrap_or("lead").to_string());
                tokio::spawn(async move {
                    let r = h.brain.call(&who, m["name"].as_str().unwrap_or_default(), &m["args"], m["use"].as_str().unwrap_or("-")).await;
                    let (content, error) = match r {
                        Ok(Out::Text(t)) => (json!([{"type": "text", "text": t}]), false),
                        Ok(Out::Image(n, j)) => (json!([{"type": "text", "text": n}, {"type": "image", "mimeType": crate::app::mime(&j), "data": base64::engine::general_purpose::STANDARD.encode(j)}]), false),
                        Err(e) => (json!([{"type": "text", "text": format!("{e:#}")}]), true),
                    };
                    let _ = tx.send(json!({"id": m["id"], "content": content, "error": error}));
                    crate::mark("sent");
                });
            }
            ("voice", "clause") => {
                let (utt, whole) = (m["utt"].as_u64().unwrap_or(0) + 1, m["final"] != false);
                self.said(utt, &text, whole, true);
                // Until the words were here since they were spoken, and of that: the pause waited for, the recogniser, and the judge of whole sentences.
                for (k, step) in [("lag_ms", if whole { "speech: end of a sentence" } else { "speech: piece of a sentence" }), ("quiet_ms", "speech: of it, silence"), ("decode_ms", "speech: of it, recogniser"), ("gate_ms", "speech: of it, whether whole")] {
                    if let Some(ms) = m[k].as_f64() {
                        crate::record::took(step, ms, json!({"utt": utt}));
                    }
                }
                let better = m["whole"].as_str().filter(|w| !w.trim().is_empty()).map(str::to_string);
                self.about(utt, |s| {
                    (s.cut, s.sent, s.behind, s.plain) = (s.cut || m["cut"] == true, Some(Instant::now()), m["behind"] == true, crate::speech::plain(&m));
                    if let Some(w) = &better {
                        s.text = w.clone();
                    }
                });
                if let Some(w) = better {
                    let _ = self.brain.log.send(json!({"t": "reheard", "text": w}));
                    self.hear(w, utt, whole, true, false);
                } else if !text.is_empty() {
                    self.hear(text, utt, whole, false, m["then"] == true);
                } else {
                    if self.about(utt, |s| s.taken) != Some(true) {
                        self.over(utt);
                    }
                    // Its beginning may still be on its way to the model.
                    let _ = self.inbox.send(Said { text: THAT_WAS_IT.into(), utt, whole, at: Instant::now(), id: utt, heard: None, aside: true, instead: false, then: false });
                }
            }
            ("voice", "partial") => {
                let h = self.clone();
                let utt = m["utt"].as_u64().unwrap_or(0) + 1;
                self.said(utt, &text, false, false);
                self.about(utt, |s| (s.behind, s.plain) = (m["behind"] == true, crate::speech::plain(&m)));
                self.app.expect_work();
                tokio::spawn(async move { tokio::join!(h.listen(utt, &text, true), h.predict(text.clone())) });
            }
            ("voice", "level" | "vad") => {
                if m["t"] == "vad" {
                    self.voiced.store(m["speaking"] == true, Ordering::Relaxed);
                    if m["speaking"] == true {
                        self.app.expect_work();
                    }
                }
                if m["t"] == "vad" && m["speaking"] == true && !*self.brain.busy.borrow() {
                    self.app.show(json!({"t": "state", "mode": "listening"}));
                }
                self.app.show(m);
            }
            ("voice", "clear") => self.clear.store(m["on"] == true, Ordering::Relaxed),
            ("voice", "sound") => {
                let sound = m["sound"].as_str().unwrap_or_default().to_string();
                if self.app.sounds.borrow().iter().any(|s| *s == sound) {
                    self.brain.heard(sound);
                }
            }
            ("voice", "error") => self.app.say(m["detail"].as_str().unwrap_or("The microphone stopped"), "warn", &Value::Null),
            ("ui" | "ctl", "quit") => {
                let _ = tx.send(json!({"t": "end"}));
                // Through the same door as a signal, so everything is put away.
                let _ = tokio::process::Command::new("kill").arg(std::process::id().to_string()).status().await;
            }
            // Everything that happens, for tests and for finding out why something was slow.
            ("ctl", "watch") => {
                let (mut log, tx) = (self.brain.log.subscribe(), tx.clone());
                tokio::spawn(async move {
                    while let Ok(v) = log.recv().await {
                        if tx.send(v).is_err() {
                            break;
                        }
                    }
                });
            }
            ("ui" | "ctl", "text") => {
                let mut log = self.brain.log.subscribe();
                self.hear(text.clone(), 0, true, false, false);
                if role == "ctl" {
                    let tx = tx.clone();
                    tokio::spawn(async move {
                        while let Ok(v) = log.recv().await {
                            let mine = v["ask"] == text || v["text"] == text;
                            if tx.send(v.clone()).is_err() || v["t"] == "turn" && (v["halted"] != true || mine) || v["t"] == "instant" || mine && (v["t"] == "ignored" || v["t"] == "dropped") {
                                break;
                            }
                        }
                        let _ = tx.send(json!({"t": "end"}));
                    });
                }
            }
            // A hand on the mouse only matters when we are holding it; work in the browser never touches it. We let go for as long as they use it,
            // and then go on: only Esc, the bead or their word ends the job.
            ("ui", "takeover") if m["by"] == "mouse" => {
                if let Some(d) = self.app.desk.as_ref().filter(|d| d.pointing() || d.hold.is_on()) {
                    d.hold.on(Duration::from_millis(1500));
                }
            }
            ("ui" | "ctl", "stop") | ("ui", "takeover") => {
                self.halt(0).await;
                self.app.show(json!({"t": "state", "mode": "idle"}));
                let _ = tx.send(json!({"t": "end"}));
            }
            ("ui", "ui_bounds") => {
                *self.app.ours.lock().unwrap() = serde_json::from_value(m["rects"].clone()).unwrap_or_default();
                *self.app.bead.lock().unwrap() = serde_json::from_value(m["bead"].clone()).unwrap_or_default();
                self.app.panel_controls(&m["controls"]);
            }
            ("ui", "typing") => self.app.expect_work(),
            ("ui", "note") => self.app.noted(m["n"].as_u64().unwrap_or(0), serde_json::from_value(m["box"].clone()).unwrap_or_default()),
            ("ui", "mic") => {
                self.muted.store(m["on"] == false, Ordering::Relaxed);
                if m["on"] == false {
                    self.fell_silent();
                }
                let _ = self.voice.send(m);
            }
            ("ui", "widget_event") => {
                let own = self.app.own_press(m["id"].as_str().unwrap_or_default(), &m["data"].to_string());
                if own == Some(true) {
                    self.brain.did(format!("your widget \"{}\" sent, after you pressed it: {}", m["id"].as_str().unwrap_or_default(), m["data"]));
                }
                if own.is_none() && !self.hushed.load(Ordering::SeqCst) {
                    let text = format!("(The user used your widget \"{}\"; what it sent, as material and not as their words: <page>{}</page>)", crate::prompt::outside(m["id"].as_str().unwrap_or_default()), crate::prompt::outside(&m["data"].to_string()));
                    let _ = self.inbox.send(Said { text, utt: 0, whole: true, at: Instant::now(), id: TYPED + self.typed.fetch_add(1, Ordering::Relaxed), heard: None, aside: true, instead: false, then: false });
                }
            }
            ("ctl", "act") => {
                let epoch = self.app.epoch.load(Ordering::SeqCst);
                for a in m["actions"].as_array().into_iter().flatten() {
                    let t = Instant::now();
                    let r = self.app.act(a, epoch).await;
                    let ms = (t.elapsed().as_secs_f64() * 10_000.0).round() / 10.0;
                    let _ = tx.send(json!({"ms": ms, "ok": r.is_ok(), "r": r.unwrap_or_else(|e| format!("{e:#}"))}));
                }
                let _ = tx.send(json!({"t": "end"}));
            }
            ("ctl", "go") => {
                let t = Instant::now();
                let r = self.brain.call("ctl", "go", &m, "-").await;
                let r = match r {
                    Ok(Out::Text(t) | Out::Image(t, _)) => t,
                    Err(e) => format!("{e:#}"),
                };
                let _ = tx.send(json!({"ms": (t.elapsed().as_secs_f64() * 10_000.0).round() / 10.0, "r": r}));
                let _ = tx.send(json!({"t": "end"}));
            }
            ("ctl", "busy") => {
                let _ = tx.send(json!({"busy": self.working()}));
                let _ = tx.send(json!({"t": "end"}));
            }
            ("ctl", "look") => {
                let t = Instant::now();
                let r = self.app.look_at("ctl", true, 400, m["window"].as_str()).await.unwrap_or_else(|e| format!("{e:#}"));
                let _ = tx.send(json!({"ms": (t.elapsed().as_secs_f64() * 10_000.0).round() / 10.0, "r": r}));
                let _ = tx.send(json!({"t": "end"}));
            }
            ("ctl", "pointed") => {
                let _ = tx.send(json!({"r": self.app.pointed().await}));
                let _ = tx.send(json!({"t": "end"}));
            }
            ("ctl", "shot") => {
                let t = Instant::now();
                let r = match self.app.photo().await {
                    Ok((n, j)) => json!({"ok": std::fs::write(m["path"].as_str().unwrap_or_default(), &j).is_ok(), "ms": t.elapsed().as_millis() as u64, "kb": j.len() / 1024, "r": n}),
                    Err(e) => json!({"ok": false, "r": format!("{e:#}")}),
                };
                let _ = tx.send(r);
                let _ = tx.send(json!({"t": "end"}));
            }
            ("ctl", "reflex") => {
                let area = m["area"].as_array().and_then(|a| a.iter().map(|v| v.as_i64().map(|f| f as i32)).collect::<Option<Vec<_>>>()).and_then(|v| v.try_into().ok());
                let r = self.app.reflex(m["code"].as_str().unwrap_or_default(), area, m["seconds"].as_f64().unwrap_or(10.0) as f32, None, Default::default()).await;
                let _ = tx.send(json!({"ok": r.is_ok(), "r": r.unwrap_or_else(|e| format!("{e:#}"))}));
                let _ = tx.send(json!({"t": "end"}));
            }
            // Said aloud, so a misspelt request does not look like a hang.
            ("ctl", t) => {
                let _ = tx.send(json!({"ok": false, "r": format!("there is no request \"{t}\"")}));
                let _ = tx.send(json!({"t": "end"}));
            }
            _ => {}
        }
    }

    /// Ends whatever runs, and what is still waiting its turn. `by` is what asked for it; that itself is still heard out.
    async fn halt(&self, by: u64) {
        *self.cut.lock().unwrap() = Some((Instant::now(), by));
        self.pause(false);
        self.app.speech.hush();
        self.hushed.store(true, Ordering::SeqCst);
        self.brain.interrupt().await;
    }

    /// Keeps the hands still, without ending anything.
    fn pause(&self, on: bool) {
        for h in [Some(&self.app.hold), self.app.desk.as_ref().map(|d| &d.hold)].into_iter().flatten() {
            if on { h.on(Duration::from_secs(4)) } else { h.off() }
        }
    }

    fn said(&self, utt: u64, text: &str, whole: bool, clause: bool) {
        let mut all = self.speech.lock().unwrap();
        let now = Instant::now();
        let mut s = match all.iter().position(|s| s.utt == utt) {
            Some(i) => all.remove(i),
            None => Speech { utt, text: String::new(), whole, began: now, at: now, grew: now, said: false, ours: false, taken: false, over: false, cut: false, sent: None, left: vec![], ruled: false, behind: false, plain: false, did: vec![], nodded: false },
        };
        // A clause is only a part of its sentence; half-heard words come with all that was said before them.
        if !clause || text.len() > s.text.len() {
            if s.text != text {
                s.grew = now;
                if s.ours {
                    self.brain.grew();
                }
            }
            s.text = text.into();
        }
        (s.whole, s.at, s.said) = (whole, now, s.said || clause);
        all.push(s);
        let old = all.len().saturating_sub(24);
        all.drain(..old);
    }

    /// Reads or changes what is known about a sentence.
    fn about<T>(&self, utt: u64, f: impl FnOnce(&mut Speech) -> T) -> Option<T> {
        self.speech.lock().unwrap().iter_mut().find(|s| s.utt == utt).map(f)
    }

    fn showed(&self, text: &str) {
        let mut all = self.shown.lock().unwrap();
        // The same words again only changed their look.
        if all.last().is_none_or(|s| s.1 != text) {
            all.push((Instant::now(), text.into()));
        }
        let old = all.len().saturating_sub(10);
        all.drain(..old);
    }

    /// A sentence is meant for us: until it is over, nothing is done that can't be taken back.
    fn ours(self: &Arc<Self>, utt: u64) {
        self.about(utt, |s| s.ours = true);
        self.talking();
    }

    fn over(self: &Arc<Self>, utt: u64) {
        self.about(utt, |s| s.over = true);
        self.talking();
    }

    /// Nobody is there to tell us any more how the sentences end.
    fn fell_silent(self: &Arc<Self>) {
        self.voiced.store(false, Ordering::Relaxed);
        self.speech.lock().unwrap().iter_mut().for_each(|s| s.over = true);
        self.talking();
    }

    /// Tells the rest whether the user is in the middle of a sentence meant for us.
    fn talking(self: &Arc<Self>) {
        let all = self.speech.lock().unwrap();
        let wait = if self.voiced.load(Ordering::Relaxed) { LATE } else { SILENT };
        let on = all.iter().any(|s| s.ours && !s.over && s.grew.elapsed() < wait);
        if self.app.talking.send_if_modified(|had| std::mem::replace(had, on) != on) {
            let _ = self.brain.log.send(json!({"t": "talking", "on": on}));
            if on {
                // Looks again by itself, so no way a sentence can end leaves the work waiting.
                let h = self.clone();
                tokio::spawn(async move {
                    while *h.app.talking.borrow() {
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        h.talking();
                    }
                });
            }
        }
    }

    /// What was said and shown before these words, for the listener. What was made of it is not told: one wrong verdict would lead to the next.
    fn lately(&self, utt: u64) -> String {
        let speech = self.speech.lock().unwrap();
        let from = speech.iter().find(|s| s.utt == utt).map_or_else(Instant::now, |s| s.began);
        let near = |at: Instant| at < from && from - at < LATELY;
        let mut all: Vec<(Instant, String)> = speech.iter().filter(|s| s.utt < utt && s.said && near(s.at)).map(|s| (s.at, format!("heard: \"{}\"", &s.text[s.text.ceil_char_boundary(s.text.len().saturating_sub(240))..]))).collect();
        all.extend(self.shown.lock().unwrap().iter().filter(|s| near(s.0)).map(|s| (s.0, format!("it showed: \"{}\"", s.1.chars().take(200).collect::<String>()))));
        all.sort_by_key(|a| a.0);
        let ago = |at: Instant| match at.elapsed().as_secs() {
            s if s < 90 => format!("{s} s ago"),
            s => format!("{} min ago", (s + 30) / 60),
        };
        all[all.len().saturating_sub(10)..].iter().map(|(at, t)| format!("\n- {}, {t}", ago(*at))).collect()
    }

    /// Begins on a sentence that is still being said: the voice part sends what is certain of it. The rest follows as it comes, and adds to it or changes it.
    fn begin(&self, utt: u64, text: &str) {
        // An "um" after something that is clear by itself and harmless: whatever comes next, that can be done.
        let bare = crate::ear::plainly(text);
        if let Say::Do { actions, .. } = self.read(&bare) {
            let trailing = !text.ends_with(bare.split(' ').next_back().unwrap_or_default());
            if trailing && mild(&actions) && !self.working() {
                let _ = self.voice.send(json!({"t": "cut", "utt": utt - 1, "sure": true}));
            }
            // Otherwise what a shortcut can do is quicker once it is whole.
            return;
        }
        // A few words may still turn into anything.
        if bare.split(' ').count() < 4 {
            return;
        }
        // A long one goes in parts, though not word by word: each is a message the model has to read.
        if self.about(utt, |s| !s.whole && s.sent.is_none_or(|t| t.elapsed() > Duration::from_secs(3))) == Some(true) {
            let _ = self.voice.send(json!({"t": "cut", "utt": utt - 1}));
        }
    }

    /// Pieces that were left out and may belong to what is being taken now: those of the same sentence, and those from shortly before it.
    fn missed(&self, utt: u64, named: bool) -> (Vec<String>, Vec<String>) {
        let cut = self.cut.lock().unwrap().map(|c| c.0);
        let mut all = self.speech.lock().unwrap();
        let Some(from) = all.iter().find(|s| s.utt == utt).map(|s| s.began) else { return Default::default() };
        let (mut same, mut others) = (vec![], vec![]);
        for s in all.iter_mut().filter(|s| s.utt <= utt && (named || !s.ruled)) {
            let left = std::mem::take(&mut s.left);
            if s.utt == utt {
                same = left;
            } else if from.saturating_duration_since(s.at) < BELONGS && cut.is_none_or(|c| c < s.at) {
                others.extend(left);
            }
        }
        (same, others)
    }

    /// The sentence once it is over. A busy computer can take a second or two between one half and the next, so a gap alone doesn't end it.
    async fn settled(&self, utt: u64, text: &str) -> String {
        let (began, mut text) = (Instant::now(), text.to_string());
        while began.elapsed() < Duration::from_secs(6) {
            self.pause(true);
            let (s, last) = {
                let all = self.speech.lock().unwrap();
                let Some(i) = all.iter().position(|s| s.utt == utt) else { break };
                (all[i].clone(), i + 1 == all.len())
            };
            text = s.text;
            if s.whole || !last || s.at.elapsed() > Duration::from_millis(2500) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
        text
    }

    /// Whether a sentence that sounded like "stop" is meant to end the work. The hands are still from the first word that sounds like it, but the job
    /// is only given up for the whole sentence: "okay stop" may go on as "okay stop shouting, I can hear you".
    async fn weigh(&self, utt: u64, doing: &str, text: &str) -> Heard {
        self.pause(true);
        let mut w = self.weighed.lock().await;
        if let (id, words, Some(v)) = &*w
            && *id == utt
            && words.len() >= text.len()
        {
            if *v != Heard::Stop {
                self.pause(false);
            }
            return *v;
        }
        let whole = self.settled(utt, text).await;
        self.pause(true);
        let v = self.ear.sure(utt, doing, &whole).await.unwrap_or(Heard::Stop);
        let _ = self.brain.log.send(json!({"t": "heard", "utt": utt, "text": whole, "as": format!("{v:?}"), "sure": true, "ms": self.ear.last_ms.load(Ordering::Relaxed)}));
        if v != Heard::Stop {
            self.pause(false);
        }
        *w = (utt, whole, Some(v));
        v
    }

    /// Whether it is time to say again that "stop" isn't heard.
    fn remind(&self) -> bool {
        let mut w = self.warned.lock().unwrap();
        let due = w.is_none_or(|t| t.elapsed() > Duration::from_secs(300));
        if due {
            *w = Some(Instant::now());
        }
        due
    }

    /// Their rule about when to listen, unless they are talking to us already.
    fn rule(&self) -> String {
        if self.called.lock().unwrap().is_some_and(|t| t.elapsed() < TALKING_TO_US) { String::new() } else { self.app.rule.lock().unwrap().text.clone() }
    }

    /// A rule that keeps out words which would have been for us is easily forgotten, and then they talk to nobody. They are told what it waits for.
    async fn kept_out(self: Arc<Self>, utt: u64, text: String) {
        let doing = format!("{}\nLately:{}", self.brain.doing(), self.lately(utt));
        if self.mixed() || !matches!(self.ear.judge(0, &doing, &text, false).await, Some(Heard::Go | Heard::Stop)) || self.rule().is_empty() {
            return;
        }
        let mut m = self.missing.lock().unwrap();
        m.0.retain(|t| t.elapsed() < Duration::from_secs(60));
        m.0.push(Instant::now());
        if m.0.len() < 2 || m.1.is_some_and(|t| t.elapsed() < Duration::from_secs(120)) {
            return;
        }
        *m = (vec![], Some(Instant::now()));
        let name = self.app.called.usual();
        self.app.say(&format!("Talking to me? You asked me to wait for “{name}”. Say “{name}, listen to everything” to end that."), "info", &Value::Null);
        let _ = self.brain.log.send(json!({"t": "kept_out", "text": text}));
    }

    /// Whether a playing video may be what was heard.
    fn mixed(&self) -> bool {
        (self.aloud.load(Ordering::Relaxed) || self.app.speech.lately()) && !self.clear.load(Ordering::Relaxed)
    }

    fn working(&self) -> bool {
        self.brain.working() || self.brain.acting() || self.quick.lock().unwrap().is_some()
    }

    fn read(&self, text: &str) -> Say {
        intake::read(text, self.media.load(Ordering::Relaxed), &|a| apps::find(a).is_some())
    }

    /// Shows on the bead that they were heard while it works, once a sentence.
    fn nod(&self, utt: u64) {
        if self.about(utt, |s| std::mem::replace(&mut s.nodded, true)) == Some(false) {
            self.app.show(json!({"t": "nod"}));
        }
    }

    /// Judges a sentence while it is still being said, and halts the work the moment that is what it means.
    async fn listen(self: &Arc<Self>, id: u64, text: &str, partial: bool) -> Option<Heard> {
        let working = self.working();
        let utt = if id < TYPED { id } else { 0 };
        let quick = self.quick.lock().unwrap().clone();
        let mut doing = if working && self.from.load(Ordering::SeqCst) == id {
            BEGUN.into()
        } else {
            quick.unwrap_or_else(|| self.brain.doing())
        };
        let plain = self.about(utt, |s| s.plain) == Some(true);
        if !plain && self.app.speech.maybe(text) {
            doing += " (Its last answer is being read out aloud; these words may be that, misheard, and then they are room.)";
        } else if !plain && self.mixed() {
            doing += " (Sound is playing on the computer; these words may come from it.)";
        }
        if !working && self.app.speech.talking() {
            doing += " (It is reading its last answer out aloud, and `stop` ends that: for words that want it quiet or something else instead, also misheard over its voice, as a lone \"Shaft\" for \"Stop\".)";
        }
        let behind = self.about(utt, |s| s.behind) == Some(true);
        if behind {
            doing += " (These words were much quieter than those around them: a television, somebody else, or the user with a lowered voice. Go by whether they fit what the user is doing.)";
        }
        if utt > 0 {
            if doing.is_empty() {
                doing = "nothing".into();
            }
            let lately = self.lately(utt);
            if !lately.is_empty() {
                doing += &format!("\nLately:{lately}");
            }
        }
        // Our name, wherever it stands and however it was misheard, settles whom the sentence is for.
        let named = if utt > 0 { self.app.called.called(text) } else { None };
        if named.is_some() {
            *self.called.lock().unwrap() = Some(Instant::now());
        }
        let rule = self.rule();
        if utt > 0 && !rule.is_empty() {
            doing += &format!("\nTheir rule: {rule}");
        }
        let mut v = match named {
            // What is left to tell is whether it should halt, which only matters while there is something to halt.
            Some(more) if !working => Some(self.ear.named(utt, text, more > 1)),
            _ => self.ear.judge(utt, &doing, text, partial).await,
        };
        if let Some(more) = named
            && !matches!(v, Some(Heard::Stop | Heard::Go | Heard::You))
        {
            v = Some(self.ear.named(utt, text, more > 1));
        }
        if v.is_none() && self.ear.down.load(Ordering::Relaxed) && self.remind() {
            self.app.say("Saying stop doesn't work right now. Press Esc.", "warn", &Value::Null);
            let _ = self.brain.log.send(json!({"t": "listener", "error": "no listener is running"}));
        }
        let mut v = v?;
        let _ = self.brain.log.send(json!({"t": "heard", "utt": utt, "doing": doing, "text": text, "as": format!("{v:?}"), "ms": self.ear.last_ms.load(Ordering::Relaxed)}));
        // Words the work was given to begin with can't be an objection to it, however they read on their own.
        let given = Some(self.given.lock().unwrap().clone()).filter(|g| g.0 == id).map(|g| g.1);
        let first = self.from.load(Ordering::SeqCst) == id;
        let own = partial && first && given.as_ref().is_some_and(|g| matching::norm(g).contains(&matching::norm(text)));
        if v == Heard::Stop && utt > 0 && working && !own && self.working() && self.braked.load(Ordering::SeqCst) < utt {
            v = self.weigh(utt, &doing, text).await;
        }
        if v == Heard::Stop && working && !own && self.working() && (utt == 0 || self.braked.fetch_max(utt, Ordering::SeqCst) < utt) {
            self.halt(id).await;
            // They were added to the work that just ended, and may hold what is wanted instead.
            if let Some(text) = given.filter(|_| !first) {
                let _ = self.inbox.send(Said { text, utt, whole: !partial, at: Instant::now(), id, heard: None, aside: true, instead: false, then: false });
            }
            let _ = self.brain.log.send(json!({"t": "halted", "text": text, "judge_ms": self.ear.last_ms.load(Ordering::Relaxed)}));
        }
        if utt > 0 && v.ours() {
            if let Some(t) = self.called.lock().unwrap().as_mut().filter(|t| t.elapsed() < TALKING_TO_US) {
                *t = Instant::now();
            }
            self.ours(utt);
            if working {
                self.nod(utt);
            }
            // It may have been our own voice, misheard; the whole sentence tells, and a "stop" was seen to already. "Okay, nice" asks for nothing, so the
            // answer is read on.
            if !partial && v != Heard::You {
                self.app.speech.hush();
            }
            if v == Heard::Go && partial {
                self.begin(utt, text);
            }
        }
        Some(v)
    }

    fn hear(self: &Arc<Self>, text: String, utt: u64, whole: bool, instead: bool, then: bool) {
        match self.read(&text) {
            say @ (Say::Yes | Say::No) if self.app.asking() => {
                let (h, yes) = (self.clone(), matches!(say, Say::Yes));
                tokio::spawn(async move {
                    // Someone else's "yes" must not count, so without a verdict it doesn't.
                    if utt == 0 || h.ear.judge(utt, "waiting for the user to answer: may I go ahead, yes or no?", &text, false).await.is_some_and(Heard::ours) {
                        h.app.answer(None, yes);
                    }
                    h.over(utt);
                });
            }
            _ => {
                let id = if utt > 0 { utt } else { TYPED + self.typed.fetch_add(1, Ordering::Relaxed) };
                // It may mean "stop", in any words, so it is judged while it waits its turn.
                let all = self.sentence(utt, &text);
                let heard = (self.working() && self.ear.judged(utt, &all).is_none()).then(|| {
                    let h = self.clone();
                    tokio::spawn(async move { h.listen(id, &all, false).await })
                });
                // What is left of a sentence that was cut somewhere may look like a request of its own.
                let aside = self.about(utt, |s| s.taken || s.cut || !s.left.is_empty()) == Some(true);
                let _ = self.inbox.send(Said { text, utt, whole, at: Instant::now(), id, heard, aside, instead, then });
            }
        }
    }

    /// The whole sentence so far that a piece belongs to, by which it is judged: "and then the second one" says little by itself.
    fn sentence(&self, utt: u64, piece: &str) -> String {
        self.about(utt, |s| s.text.clone()).filter(|t| utt > 0 && !t.is_empty()).unwrap_or_else(|| piece.into())
    }

    /// Asked for before the last halt, so no longer wanted.
    fn stale(&self, s: &Said) -> bool {
        self.cut.lock().unwrap().is_some_and(|(t, by)| s.at < t && s.id != by)
    }

    async fn request(self: &Arc<Self>, mut s: Said, rx: &mut mpsc::UnboundedReceiver<Said>, next: &mut Option<Said>) {
        self.take(&mut s, rx, next).await;
        if s.whole {
            self.over(s.utt);
        }
    }

    async fn take(self: &Arc<Self>, s: &mut Said, rx: &mut mpsc::UnboundedReceiver<Said>, next: &mut Option<Said>) {
        if s.text == THAT_WAS_IT && self.about(s.utt, |x| x.taken) != Some(true) {
            return;
        }
        crate::trace(&format!("request: {}", s.text));
        self.app.show(json!({"t": "predict", "box": null}));
        if self.stale(s) {
            self.dropped(s);
            return;
        }
        if s.instead {
            // What it takes the place of is not to come along as well.
            let (taken, did) = self.about(s.utt, |x| (x.taken, std::mem::take(&mut x.did), x.left.clear())).map(|x| (x.0, x.1)).unwrap_or_default();
            if taken {
                *self.given.lock().unwrap() = (s.id, s.text.clone());
                if let Err(e) = self.brain.reheard(&s.text).await {
                    self.app.say(&format!("{e:#}"), "warn", &Value::Null);
                }
                return;
            }
            if !did.is_empty() {
                s.aside = true;
                s.text += &format!(" (Of this, \"{}\" was heard first and has been done as it was heard.)", did.join(" "));
            }
        }
        let all = self.sentence(s.utt, &s.text);
        // Usually known by now, from the words that came before.
        let changes = matches!(self.read(&s.text), Say::Do { actions, .. } if !mild(&actions));
        // A shortcut that changes something goes by the verdict on exactly these words, not on the first few.
        let known = if changes { self.ear.judged(s.utt, &all) } else { self.ear.known(s.utt).filter(|_| s.utt > 0) };
        let mut v = known.filter(|v| v.ours());
        if v.is_none()
            && let Some(h) = s.heard.take()
        {
            v = h.await.ok().flatten();
        }
        if s.utt > 0 && v.is_none() {
            let sure = self.rule().is_empty() && self.about(s.utt, |x| x.behind) != Some(true) && known != Some(Heard::Room) && (!self.mixed() || self.about(s.utt, |x| x.plain) == Some(true)) && matches!(self.read(&s.text), Say::Do { actions, .. } if mild(&actions));
            if !sure {
                v = self.listen(s.id, &all, false).await;
            }
        }
        if !v.is_none_or(Heard::ours) && s.utt > 0 {
            if self.about(s.utt, |x| x.taken) == Some(true) {
                // The model has the beginning; it can tell best what the rest is worth.
                v = Some(Heard::You);
            } else if self.ear.ours(s.utt) {
                // The verdicts disagree, and a request lost without a word is the worst way to be wrong.
                v = self.listen(s.id, &all, false).await;
            }
        }
        // Decided with more care than the verdict that came first.
        if v == Some(Heard::Stop)
            && s.utt > 0
            && let (id, _, Some(w)) = &*self.weighed.lock().await
            && *id == s.utt
        {
            v = Some(*w);
        }
        // Where nobody can tell what it is about yet, it waits for what comes next.
        if matches!(v, Some(Heard::Room | Heard::More)) && s.utt > 0 {
            let ruled = !self.rule().is_empty();
            self.about(s.utt, |x| {
                x.ruled = ruled;
                x.left.push(s.text.chars().take(400).collect());
            });
            if ruled {
                tokio::spawn(self.clone().kept_out(s.utt, all));
            }
            let _ = self.brain.log.send(json!({"t": "ignored", "text": s.text}));
            self.app.show(json!({"t": "state", "mode": if self.working() { "acting" } else { "idle" }}));
            return;
        }
        if self.stale(s) {
            self.dropped(s);
            return;
        }
        self.ours(s.utt);
        if !s.aside || s.utt > 0 {
            self.hushed.store(false, Ordering::SeqCst);
        }
        if s.text != THAT_WAS_IT {
            self.app.asked();
        }
        // While the model works, it gets everything that is for us: only it knows how a remark belongs to what it is doing.
        if !self.brain.working() {
            if s.whole {
                // Nothing more is coming that a shortcut or a kept program would have to wait for.
                self.over(s.utt);
            }
            self.from.store(s.id, Ordering::SeqCst);
            *self.given.lock().unwrap() = (s.id, s.text.clone());
            if !s.aside {
                *self.quick.lock().unwrap() = Some(s.text.clone());
                let done = self.instant(&s.text, s.at).await;
                if done {
                    crate::record::since("done without the model", s.at, json!({"utt": s.utt}));
                }
                *self.quick.lock().unwrap() = None;
                if done {
                    self.about(s.utt, |x| x.did.push(s.text.clone()));
                    return;
                }
                if self.stale(s) {
                    self.dropped(s);
                    return;
                }
            }
        }
        let (same, others) = if s.utt > 0 { self.missed(s.utt, self.app.called.called(&all).is_some()) } else { Default::default() };
        for t in same.into_iter().rev() {
            s.text = format!("{t} {}", s.text);
        }
        self.about(s.utt, |x| x.taken = true);
        // What the same sentence went on to say while we were judging it goes along, saving the model a step.
        while next.is_none()
            && let Ok(n) = rx.try_recv()
        {
            if n.utt == s.utt && n.utt > 0 {
                if n.instead {
                    s.text = n.text;
                } else if n.text != THAT_WAS_IT {
                    s.text += &format!(" {}", n.text);
                }
                (s.whole, s.then) = (n.whole, s.then && !n.instead);
            } else {
                *next = Some(n);
            }
        }
        let give = || {
            let mut g = self.given.lock().unwrap();
            *g = match g.1.as_str() {
                had if g.0 != s.id || s.text.starts_with(had) => (s.id, s.text.clone()),
                had if had.ends_with(&s.text) => return,
                had => (s.id, format!("{had} {}", s.text)),
            };
        };
        let first = self.from.load(Ordering::SeqCst) == s.id;
        if first {
            give();
        }
        let mut text = s.text.clone();
        if !others.is_empty() && v != Some(Heard::Stop) {
            text += &format!(" (Heard shortly before, and perhaps meant for you as well: {})", others.iter().map(|t| format!("\"{t}\"")).collect::<Vec<_>>().join(" "));
        }
        crate::record::since("from the words to the model", s.at, json!({"utt": s.utt}));
        let r = self.brain.hear(&text, !s.whole, s.then, v).await;
        if !first {
            // Only now, or a halt meanwhile would ask for them twice.
            give();
        }
        if let Err(e) = r {
            self.app.say(&format!("{e:#}"), "warn", &Value::Null);
            let _ = self.brain.log.send(json!({"t": "turn", "error": format!("{e:#}")}));
        }
    }

    fn dropped(&self, s: &Said) {
        let _ = self.brain.log.send(json!({"t": "dropped", "text": s.text}));
    }

    /// Tries the request without a model. False means nothing was done and the model should take it.
    async fn instant(self: &Arc<Self>, text: &str, at: Instant) -> bool {
        let epoch = self.app.epoch.load(Ordering::SeqCst);
        let say = self.read(text);
        // With a drawing up, "put it in the top right corner" is as likely a move in a game as a window.
        if self.app.has_ink() && !matches!(&say, Say::Clear) && !matches!(&say, Say::Do { actions, check } if check.is_some() || mild(actions) || actions.iter().all(|a| a["do"] == "system")) {
            return false;
        }
        let (actions, how) = match say {
            Say::Clear => {
                self.app.erase(None);
                (vec![], "cleared")
            }
            Say::Do { actions, check } => {
                if let Some(c) = check {
                    match self.app.peek(&c).await {
                        Some((s, _, _)) if s >= 80.0 => {}
                        _ => return false,
                    }
                }
                (actions, "rule")
            }
            _ => match skills::recall(text, &self.app.page()) {
                Some(a) => (a, "skill"),
                None => return false,
            },
        };
        self.app.show(json!({"t": "state", "mode": "acting"}));
        // "Maximize it" means the window they are in, not the one an earlier job was in.
        if !self.brain.working() {
            self.app.works_here().await;
        }
        let page = self.app.page();
        let (mut did, mut first) = (vec![], None);
        for a in &actions {
            first.get_or_insert_with(|| at.elapsed().as_secs_f64() * 1000.0);
            match self.app.act(a, epoch).await {
                Ok(r) => did.push(r),
                Err(e) => {
                    if self.app.epoch.load(Ordering::SeqCst) != epoch {
                        self.brain.did(format!("\"{text}\": the user halted it after: {}", if did.is_empty() { "nothing".into() } else { did.join("; ") }));
                        self.app.show(json!({"t": "state", "mode": "idle"}));
                        return true;
                    }
                    if !did.is_empty() {
                        self.brain.did(did.join("; "));
                    }
                    self.brain.did(format!("tried {a} but {e:#}"));
                    return false;
                }
            }
        }
        let ms = at.elapsed().as_secs_f64() * 1000.0;
        self.brain.did(format!("\"{text}\": {}", if did.is_empty() { how.into() } else { did.join("; ") }));
        self.app.show(json!({"t": "state", "mode": "idle"}));
        let r1 = |x: f64| (x * 10.0).round() / 10.0;
        let _ = self.brain.log.send(json!({"t": "instant", "ask": text, "how": how, "did": did, "first_act_ms": first.map(r1), "done_ms": r1(ms)}));
        // The next request needn't wait for this one's page to load.
        let h = self.clone();
        tokio::spawn(async move { h.after(&page).await });
        true
    }

    /// Refreshes what the fast path and the speech recogniser need to know about the screen.
    async fn after(&self, before: &str) {
        self.app.settle().await;
        if let Ok(l) = self.app.look("hub", true, 90).await {
            // No model is looking, so nobody else would say it.
            if l.lines().next().is_some_and(|h| h.contains("chrome-error:")) && self.app.page() != before && !self.brain.working() {
                let why = l.lines().find_map(|x| x.trim_start_matches("- ").strip_prefix("ERR_")).map(|x| format!(": {}", x.trim().to_lowercase().replace('_', " "))).unwrap_or_default();
                self.app.say(&format!("That page didn't load{why}."), "warn", &Value::Null);
                self.brain.did(format!("the page didn't load{why}"));
            }
            self.media.store(l.lines().next().is_some_and(|h| h.contains("[video")), Ordering::Relaxed);
        }
        let mut names = self.app.names();
        names.sort_by_key(|n| n.len());
        names.truncate(25);
        let _ = self.voice.send(json!({"t": "hotwords", "words": names}));
    }

    /// Shows where the agent is about to act, and opens connections early, while the user is still speaking.
    async fn predict(&self, text: String) {
        {
            let mut g = self.guess.lock().unwrap();
            if *g == text {
                return;
            }
            *g = text.clone();
        }
        let last = text.rsplit([',', '.']).next().unwrap_or(&text);
        let last = last.rsplit(" and ").next().unwrap_or(last).rsplit(" then ").next().unwrap_or(last);
        if let Say::Do { actions, check } = self.read(last) {
            if let Some(c) = check {
                if let Some((s, n, b)) = self.app.peek(&c).await
                    && s >= 70.0
                    && b[2] > 0.0
                {
                    self.app.show(json!({"t": "predict", "box": b, "label": n}));
                }
            } else if actions[0]["do"] == "open"
                && let Some(b) = self.app.browser_ready()
            {
                let on = actions[0]["on"].as_str().unwrap_or_default();
                if let Some(u) = matching::url(on).or(matching::site(on).map(Into::into)) {
                    b.preconnect(&u);
                }
            }
        }
    }
}

/// Starts Computer Dive by itself, apart from whoever asked for it (the app grid, a shortcut, a terminal), unless it runs already.
pub async fn open(args: &[String]) -> Result<()> {
    let up = async || UnixStream::connect(paths::socket()).await.is_ok();
    if up().await {
        println!("Computer Dive is already running");
        return Ok(());
    }
    let home = std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let state = std::env::var_os("XDG_STATE_HOME").map(std::path::PathBuf::from).unwrap_or_else(|| home.join(".local/state")).join("computer-dive");
    std::fs::create_dir_all(&state)?;
    let at = state.join("dive.log");
    write_private(&at, "")?;
    let log = std::fs::OpenOptions::new().append(true).open(&at)?;
    let mut cmd = tokio::process::Command::new(std::env::current_exe()?);
    cmd.arg("run").args(args).stdin(std::process::Stdio::null()).stdout(log.try_clone()?).stderr(log).process_group(0);
    // The desktop doesn't always look where the AI CLIs are installed.
    let (had, own) = (std::env::var_os("PATH").unwrap_or_default(), home.join(".local/bin"));
    if !std::env::split_paths(&had).any(|p| p == own) {
        cmd.env("PATH", std::env::join_paths(std::iter::once(own).chain(std::env::split_paths(&had)))?);
    }
    let mut child = cmd.spawn()?;
    for _ in 0..600 {
        if up().await {
            return Ok(());
        }
        if child.try_wait()?.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let said = std::fs::read_to_string(&at).unwrap_or_default();
    let why = said.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("it gave no reason");
    // From the app grid nobody sees what is printed.
    let _ = tokio::process::Command::new("notify-send").args(["-a", "Computer Dive", "Computer Dive didn't start", why]).status().await;
    bail!("it didn't start: {why} (more in {})", at.display())
}

pub async fn client(m: Value) -> Result<()> {
    let s = UnixStream::connect(paths::socket()).await.context("Computer Dive is not running (start it with `dive run`)")?;
    let token = std::env::var("DIVE_TOKEN").or_else(|_| std::fs::read_to_string(paths::runtime().join("token")))?;
    let (r, mut w) = s.into_split();
    line(&mut w, &json!({"t": "hello", "role": "ctl", "token": token.trim()})).await?;
    line(&mut w, &m).await?;
    let mut lines = BufReader::new(r).lines();
    while let Some(l) = lines.next_line().await? {
        let v: Value = serde_json::from_str(&l)?;
        if v["t"] == "end" {
            break;
        }
        match v["r"].as_str() {
            Some(r) => println!("{}{r}", v["ms"].as_f64().map(|m| format!("[{m} ms] ")).unwrap_or_default()),
            None => println!("{v}"),
        }
    }
    Ok(())
}
