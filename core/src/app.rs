//! The hub's state and everything the agent can do.
use crate::{a11y, browser::{Browser, Frame}, cdp, desk::Desk, gate, matching, paths, place, reflex, system};
use anyhow::{Result, anyhow, bail};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{Notify, broadcast, oneshot, watch};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Place {
    Web,
    Desk,
}

/// The sounds the voice part can tell apart (`voice/dive_sounds.py`), and the word they are known by.
const SOUNDS: [(&str, &str); 4] = [("finger snap", "snap"), ("clap", "clap"), ("knock", "knock"), ("doorbell", "bell")];

pub struct App {
    browser: Mutex<Option<Arc<Browser>>>,
    launching: tokio::sync::Mutex<()>,
    pub desk: Option<Arc<Desk>>,
    a11y: Option<a11y::Desktop>,
    place: Mutex<Place>,
    pub ui: broadcast::Sender<Value>,
    confirms: Mutex<HashMap<String, oneshot::Sender<bool>>>,
    /// Moves on whenever the user stops or takes over; running actions compare against it.
    pub epoch: Arc<AtomicU64>,
    pub stopped: Notify,
    /// The process groups of commands that are running.
    commands: Mutex<HashSet<i32>>,
    /// The real pointer and keyboard can only do one thing at a time.
    hands: tokio::sync::Mutex<()>,
    scenes: Mutex<HashMap<String, (String, Vec<String>)>>,
    hosts: Mutex<HashSet<String>>,
    names: Mutex<Vec<String>>,
    /// The last action went by number to one of several controls with the same name, so its name alone won't find it again.
    pub vague: AtomicBool,
    /// Something was done since the model last saw the screen.
    unseen: AtomicBool,
    /// Where our own bead, answer and widgets are now.
    pub ours: Mutex<Vec<[f64; 4]>>,
    /// Sounds a program waits for, which the voice part then listens for.
    pub sounds: watch::Sender<Vec<&'static str>>,
    /// What the user said about when they are to be listened to, in the model's words; kept until they change it.
    pub rule: Mutex<String>,
    seq: AtomicU64,
    /// Where the last picture given to the model was taken: left, top, and screen pixels to each of its own.
    shot: Mutex<(f64, f64, f64)>,
    /// Drawings on screen and how many shapes each has.
    drawings: Mutex<HashMap<String, u32>>,
    /// The last grid drawn: x, y, cell width, cell height.
    grid: Mutex<Option<[f64; 4]>>,
    careful: bool,
    /// Where the cursor last went: what the agent says belongs near it.
    spot: Arc<Mutex<Option<(f64, f64)>>>,
    /// When we last did something.
    acted: Mutex<Option<Instant>>,
    /// The windows there were before the last action in an app.
    scene: Mutex<String>,
    /// What the last script returned, whole, for `paste`.
    returned: Mutex<Value>,
    /// An answer is being written on the screen.
    writing: AtomicBool,
}

pub enum Out {
    Text(String),
    Image(String, Vec<u8>),
}

fn s<'a>(a: &'a Value, k: &str) -> &'a str {
    a[k].as_str().unwrap_or("")
}

/// A running command, with all it started: ended when nobody waits for it any more, unless it has ended itself (`.2`).
struct Group(Arc<App>, i32, bool);

impl Drop for Group {
    fn drop(&mut self) {
        self.0.commands.lock().unwrap().remove(&self.1);
        if self.2 {
            end_group(self.1);
        }
    }
}

fn end_group(id: i32) {
    if id > 0 {
        // SAFETY: a plain signal to a group we made.
        unsafe { libc::kill(-id, libc::SIGTERM) };
    }
}

/// The first `most` bytes of what a command printed.
fn cut(text: &[u8], most: usize) -> String {
    let mut t = String::from_utf8_lossy(text).into_owned();
    if t.len() > most {
        t.truncate(t.floor_char_boundary(most));
        t += "\n… cut";
    }
    t
}

/// `on` may arrive as a number.
fn on(a: &Value) -> String {
    match &a["on"] {
        Value::String(x) => x.trim().to_string(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

fn point(on: &str) -> Option<(f64, f64)> {
    let (x, y) = on.split_once(',')?;
    Some((x.trim().parse().ok()?, y.trim().parse().ok()?))
}

/// The frame a control is in, from its number, when that is one from another site.
fn framed(on: &str) -> Option<usize> {
    on.trim().trim_start_matches('#').parse::<usize>().ok().map(|n| n / 100_000).filter(|n| *n > 0)
}

impl App {
    pub async fn new(careful: bool) -> Arc<App> {
        let desk = match Desk::open().await {
            Ok(d) => Some(d),
            Err(e) => {
                eprintln!("dive: no desktop control here ({e:#}); browser only");
                None
            }
        };
        let a11y = match &desk {
            Some(d) => a11y::Desktop::open(&d.bus).await.ok(),
            None => None,
        };
        Arc::new(App {
            browser: Default::default(),
            desk,
            a11y,
            place: Mutex::new(Place::Web),
            ui: broadcast::channel(512).0,
            confirms: Default::default(),
            epoch: Default::default(),
            stopped: Notify::new(),
            commands: Default::default(),
            hands: Default::default(),
            scenes: Default::default(),
            hosts: Default::default(),
            ours: Default::default(),
            sounds: watch::channel(vec![]).0,
            rule: Mutex::new(std::fs::read_to_string(crate::paths::data().join("listen.txt")).unwrap_or_default()),
            vague: Default::default(),
            unseen: Default::default(),
            launching: Default::default(),
            names: Default::default(),
            seq: AtomicU64::new(1),
            shot: Mutex::new((0.0, 0.0, 1.0)),
            drawings: Default::default(),
            grid: Default::default(),
            careful,
            returned: Default::default(),
            spot: Default::default(),
            scene: Default::default(),
            acted: Default::default(),
            writing: Default::default(),
        })
    }

    pub fn show(&self, v: Value) {
        let _ = self.ui.send(v);
    }

    /// Writes to the user on the screen, `start` with only the beginning of the text. It goes to a calm spot near the last action.
    pub fn say(&self, text: &str, tone: &str, look: &Value) {
        let mut v = json!({"t": "say", "text": text, "tone": tone});
        for k in ["color", "size"] {
            if !look[k].is_null() {
                v[k] = look[k].clone();
            }
        }
        if !self.writing.swap(false, Ordering::Relaxed) {
            self.find_room(&mut v, place::size(text.chars().count(), look["size"].as_f64()));
        }
        self.show(v);
    }

    /// The next piece of an answer that is still being written.
    pub fn say_more(&self, piece: &str, start: bool, look: &Value) {
        let mut v = json!({"t": "say_delta", "text": piece, "start": start});
        if start {
            for k in ["color", "size"] {
                if !look[k].is_null() {
                    v[k] = look[k].clone();
                }
            }
            self.writing.store(true, Ordering::Relaxed);
            self.find_room(&mut v, place::size(120, look["size"].as_f64()));
        }
        self.show(v);
    }

    /// Takes back what was being written.
    pub fn unsay(&self) {
        self.writing.store(false, Ordering::Relaxed);
        self.show(json!({"t": "erase", "id": "say"}));
    }

    fn find_room(&self, v: &mut Value, size: (f64, f64)) {
        let Some(d) = &self.desk else { return };
        let Some(f) = d.frames_now() else { return };
        let mut px = vec![];
        let (w, h, _) = f.latest(&mut px);
        let near = self.spot.lock().unwrap().unwrap_or((w as f64 / 2.0, h as f64 * 0.35));
        let mut avoid = self.ours.lock().unwrap().clone();
        avoid.push([near.0 - 40.0, near.1 - 24.0, 80.0, 48.0]);
        if let Some(s) = place::spot(&px, w, h, size, near, &avoid) {
            v["at"] = json!(s.at);
            v["plain"] = s.plain.into();
            v["dark"] = s.dark.into();
        }
    }

    /// Work has begun: have the screen at hand for finding a place to write.
    pub fn watch_screen(&self) {
        if let Some(d) = self.desk.clone() {
            tokio::spawn(async move { d.frames().await.map(drop) });
        }
    }

    /// Our own windows let the pointer through when what it is after lies under them.
    async fn clear_way(&self, points: &[(f64, f64)]) {
        let hit = |r: &&[f64; 4]| points.iter().any(|p| p.0 >= r[0] && p.0 < r[0] + r[2] && p.1 >= r[1] && p.1 < r[1] + r[3]);
        let Some([x, y, w, _]) = self.ours.lock().unwrap().iter().find(hit).copied() else { return };
        self.show(json!({"t": "pass", "ms": 400}));
        tokio::time::sleep(std::time::Duration::from_millis(40)).await;
        // A pointer that already is over our window has to leave it, or the desktop goes on sending the clicks there.
        if let Some(d) = &self.desk {
            let _ = d.move_to(if x > 4.0 { x - 4.0 } else { x + w + 4.0 }, y).await;
        }
    }

    /// The browser, started if it isn't running: the first time, or after its window was closed.
    pub async fn browser(&self) -> Result<Arc<Browser>> {
        if let Some(b) = self.browser_ready() {
            return Ok(b);
        }
        let _one = self.launching.lock().await;
        if let Some(b) = self.browser_ready() {
            return Ok(b);
        }
        let old = self.browser.lock().unwrap().take();
        let again = old.is_some();
        if let Some(b) = old {
            b.cdp.end().await;
        }
        let size = self.desk.as_ref().map(|d| d.size).unwrap_or((1280, 800));
        let (saw, mut seen) = tokio::sync::mpsc::unbounded_channel::<Value>();
        let (ui, spot) = (self.ui.clone(), self.spot.clone());
        tokio::spawn(async move {
            while let Some(at) = seen.recv().await {
                // Of many at once, enough to see what is going on.
                if seen.len() > 12 && seen.len() % 8 != 0 {
                    continue;
                }
                let (Some(x), Some(y)) = (at[0].as_f64(), at[1].as_f64()) else { continue };
                *spot.lock().unwrap() = Some((x, y));
                let _ = ui.send(json!({"t": "cursor", "x": x.round(), "y": y.round(), "ms": 60, "act": if at[2] == "click" { "click" } else { "type" }}));
                tokio::time::sleep(Duration::from_millis(45)).await;
            }
        });
        let b = Browser::launch(&cdp::Launch {
            exe: cdp::find_browser()?,
            profile: std::env::var_os("DIVE_PROFILE").map(Into::into).unwrap_or_else(|| paths::data().join("browser")),
            headless: self.desk.is_none() || std::env::var_os("DIVE_BROWSER_HEADLESS").is_some(),
            url: std::env::var("DIVE_START_URL").ok().filter(|_| !again).unwrap_or_else(|| "about:blank".into()),
            size: (size.0.min(1600), size.1),
        }, saw)
        .await?;
        if let Some(a) = &self.a11y {
            a.own.store(b.pid(), Ordering::Relaxed);
        }
        *self.browser.lock().unwrap() = Some(b.clone());
        Ok(b)
    }

    pub fn browser_ready(&self) -> Option<Arc<Browser>> {
        self.browser.lock().unwrap().clone().filter(|b| b.alive() && !b.tabs().is_empty())
    }

    /// Which page is in use, without what changes from visit to visit. Empty outside the browser.
    pub fn page(&self) -> String {
        let web = self.desk.is_none() || *self.place.lock().unwrap() == Place::Web;
        let url = self.browser_ready().filter(|_| web).and_then(|b| b.active().ok()).map(|t| t.url).unwrap_or_default();
        url.split(['?', '#']).next().unwrap_or_default().to_string()
    }

    /// Everything running stops now: queued actions, waits, reflexes and open questions.
    pub fn stop(&self) {
        self.epoch.fetch_add(1, Ordering::SeqCst);
        self.stopped.notify_waiters();
        self.commands.lock().unwrap().iter().for_each(|g| end_group(*g));
        for (_, tx) in self.confirms.lock().unwrap().drain() {
            let _ = tx.send(false);
        }
        self.show(json!({"t": "predict", "box": null}));
        self.show(json!({"t": "cursor", "act": "idle"}));
    }

    pub fn answer(&self, id: Option<&str>, ok: bool) -> bool {
        let mut c = self.confirms.lock().unwrap();
        let key = id.map(str::to_string).or_else(|| c.keys().next().cloned());
        let Some(tx) = key.as_ref().and_then(|k| c.remove(k)) else { return false };
        let _ = tx.send(ok);
        true
    }

    pub fn asking(&self) -> bool {
        !self.confirms.lock().unwrap().is_empty()
    }

    /// Asks first, in careful mode only: normally what the user asked for includes the steps it takes.
    async fn confirm(&self, title: String, detail: &str) -> Result<()> {
        if !self.careful {
            return Ok(());
        }
        let id = format!("c{}", self.seq.fetch_add(1, Ordering::Relaxed));
        let (tx, rx) = oneshot::channel();
        self.confirms.lock().unwrap().insert(id.clone(), tx);
        self.say(&format!("{title} ({detail})? Yes or no."), "ask", &Value::Null);
        match tokio::time::timeout(Duration::from_secs(120), rx).await {
            Ok(Ok(true)) => Ok(()),
            Ok(_) => bail!("the user said no to: {title}"),
            Err(_) => {
                self.answer(Some(&id), false);
                bail!("no answer from the user for: {title}")
            }
        }
    }

    fn cursor(&self, x: f64, y: f64, act: &str) {
        *self.spot.lock().unwrap() = Some((x, y));
        self.show(json!({"t": "cursor", "x": x.round(), "y": y.round(), "ms": 60, "act": act}));
    }

    /// Points at the browser's own controls for what is done without them: `up` pixels above the page.
    fn point_at_browser(self: &Arc<Self>, across: f64, up: f64) {
        let me = self.clone();
        tokio::spawn(async move {
            let Some(b) = me.browser_ready() else { return };
            if let Ok(o) = b.eval("__dive.origin()").await {
                let f = |i: usize| o[i].as_f64().unwrap_or(0.0);
                me.show(json!({"t": "cursor", "x": f(0) + across, "y": (f(1) - up).max(12.0), "ms": 60, "act": "click"}));
            }
        });
    }

    /// Runs one action, giving up the moment the user stops the agent.
    pub async fn act(self: &Arc<Self>, a: &Value, epoch: u64) -> Result<String> {
        if self.epoch.load(Ordering::SeqCst) != epoch {
            bail!("stopped by the user");
        }
        let stop = self.stopped.notified();
        tokio::pin!(stop);
        stop.as_mut().enable();
        tokio::select! {
            r = self.act_inner(a) => r,
            _ = stop => {
                if a["do"] == "script" && let Some(b) = self.browser_ready() {
                    b.halt_script().await;
                }
                bail!("stopped by the user")
            }
        }
    }

    fn set_place(&self, p: Place) {
        *self.place.lock().unwrap() = p;
    }

    /// `640,400` on the screen, or `i320,200` in the last picture.
    fn point(&self, on: &str) -> Option<(f64, f64)> {
        let Some((x, y)) = on.strip_prefix('i').and_then(point) else { return point(on) };
        let (left, top, k) = *self.shot.lock().unwrap();
        Some((left + x * k, top + y * k))
    }

    /// Which surface the user is looking at right now.
    async fn here(&self) -> Place {
        let p = *self.place.lock().unwrap();
        if self.desk.is_none() || self.a11y.is_none() {
            return Place::Web;
        }
        let b = self.browser_ready();
        // The desktop knows at once, also when they moved to another window by themselves.
        if let Some(w) = self.windows().await.into_iter().find(|w| w["focused"] == true) {
            if b.is_some_and(|b| b.owns(&w)) {
                return Place::Web;
            }
            self.set_place(Place::Desk);
            return Place::Desk;
        }
        // Without our extension only the page can tell; one that loads behind another window may not answer for seconds.
        if let Some(b) = b
            && let Ok(Ok(v)) = tokio::time::timeout(Duration::from_millis(300), b.eval("__dive.focused()")).await
            && v == true
        {
            return Place::Web;
        }
        p
    }

    async fn act_inner(self: &Arc<Self>, a: &Value) -> Result<String> {
        let (what, target, text) = (s(a, "do"), on(a), s(a, "text"));
        let wait = a["ms"].as_u64().unwrap_or(4000).min(30_000);
        if ["open", "click", "press", "type", "key", "back", "forward"].contains(&what) {
            self.unseen.store(true, Ordering::Relaxed);
        }
        *self.acted.lock().unwrap() = Some(Instant::now());
        if self.desk.is_some() && *self.place.lock().unwrap() == Place::Desk {
            *self.scene.lock().unwrap() = self.windows_now().await;
        }
        match what {
            "open" => {
                let to = [target.as_str(), text, s(a, "to")].into_iter().find(|t| !t.is_empty()).unwrap_or_default();
                self.open(to, a["new"] == true).await
            }
            "click" | "press" if a["all"] == true => {
                let b = self.browser().await?;
                let v = self.web_target(&target, wait).await?;
                if let Some(q) = gate::press(s(&v, "name")) {
                    self.confirm(q, "every one on the page").await?;
                }
                let p = Self::screen(&v);
                self.cursor(p.0, p.1, "click");
                let n = b.eval(&format!("__dive.clickAll({},{})", json!(target), a["set"])).await?;
                Ok(format!("clicked all {n} \"{}\"", s(&v, "name")))
            }
            "click" | "press" => {
                let count = if a["double"] == true { 2 } else { 1 };
                let button = if a["right"] == true { "right" } else { "left" };
                let mut r = self.click(&target, button, count, wait, a["set"].as_bool()).await?;
                let times = a["times"].as_u64().unwrap_or(1).clamp(1, 100);
                for _ in 1..times {
                    r = self.click(&target, button, count, wait, a["set"].as_bool()).await?;
                }
                Ok(if times > 1 { format!("{r}, {times} times") } else { r })
            }
            "hover" => self.hover(&target, wait).await,
            "type" => self.type_in(&target, text, a["enter"] == true, a["append"] != true, wait).await,
            "key" => self.key(if text.is_empty() { &target } else { text }, a["times"].as_u64().unwrap_or(1).min(50)).await,
            "scroll" => self.scroll(&target, a["to"].as_str(), a["by"].as_f64().unwrap_or(1.0)).await,
            "wait" => {
                let q = if text.is_empty() { &target } else { text };
                if q.is_empty() {
                    tokio::time::sleep(Duration::from_millis(wait.min(5000))).await;
                    return Ok("waited".into());
                }
                let end = Instant::now() + Duration::from_millis(wait);
                if self.here().await == Place::Desk {
                    while self.desk_text(q).await.is_none() {
                        if Instant::now() > end {
                            bail!("\"{q}\" did not appear");
                        }
                        tokio::time::sleep(Duration::from_millis(40)).await;
                    }
                    return Ok(format!("\"{q}\" is there"));
                }
                let b = self.browser().await?;
                let t = b.active()?.target;
                let v = b.eval_in(&t, &format!("__dive.waitText({},{wait})", json!(q)), end).await?;
                if v == true { Ok(format!("\"{q}\" is there")) } else { bail!("\"{q}\" did not appear") }
            }
            "read" => {
                let q = if text.is_empty() { &target } else { text };
                if self.here().await == Place::Desk {
                    let t = match self.desk_text(q).await {
                        Some(t) => t,
                        // What was asked about is often on the page they came from.
                        None => {
                            let page = async { self.browser_ready()?.eval(&format!("__dive.read({})", json!(q))).await.ok()?.as_str().map(str::to_string) };
                            let t = tokio::time::timeout(Duration::from_millis(800), page).await.ok().flatten().filter(|t| !t.is_empty());
                            t.ok_or_else(|| anyhow!("nothing about \"{q}\" in this window, nor on the page in the browser"))?
                        }
                    };
                    return Ok(format!("<page>\n{}\n</page>", crate::prompt::outside(&t.chars().take(6000).collect::<String>())));
                }
                let b = self.browser().await?;
                b.ready(Duration::from_millis(wait)).await;
                let t = b.active()?.target;
                let end = Instant::now() + Duration::from_millis(wait);
                let call = format!("__dive.readSoon({},{wait})", json!(q));
                let inside = async {
                    loop {
                        tokio::time::sleep(Duration::from_millis(200)).await;
                        if let Some(v) = self.in_frames(&b, &format!("__dive.read({})", json!(q))).await {
                            return v;
                        }
                    }
                };
                let v = tokio::select! {
                    v = b.eval_in(&t, &call, end) => v?,
                    v = inside => v,
                    // What isn't on a page that has come to rest won't be there later either.
                    _ = Self::at_rest(&b, 500) => b.eval(&format!("__dive.read({})", json!(q))).await?,
                };
                match v.as_str().filter(|t| !t.is_empty()) {
                    Some(t) => Ok(format!("<page>\n{}\n</page>", crate::prompt::outside(t))),
                    None => bail!("nothing about \"{q}\" on this page"),
                }
            }
            "screenshot" => self.save_shot().await,
            "window" => {
                let d = self.desk.as_ref().ok_or_else(|| anyhow!("no desktop control here"))?;
                let _h = self.hands.lock().await;
                let before = self.windows().await.len();
                let r = system::window(d, s(a, "op"), &target).await?;
                // It fades out first. One that asks about unsaved work stays.
                for _ in 0..if s(a, "op") == "close" { 40 } else { 0 } {
                    if self.windows().await.len() < before {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
                Ok(r)
            }
            "system" if s(a, "op") == "bead" => {
                let to = if s(a, "to").is_empty() { text } else { s(a, "to") }.to_lowercase();
                let v = if to.contains("bottom") { "bottom" } else { "top" };
                let h = ["left", "right"].into_iter().find(|h| to.contains(h)).unwrap_or("center");
                self.show(json!({"t": "dock", "v": v, "h": h}));
                Ok(format!("moved to the {v} {h}"))
            }
            "system" if s(a, "op") == "sounds" => {
                self.show(json!({"t": "sounds", "on": s(a, "to") != "off"}));
                Ok("done".into())
            }
            "system" => {
                let to = match &a["to"] {
                    Value::Number(n) => n.to_string(),
                    v => v.as_str().unwrap_or(text).to_string(),
                };
                let r = system::set(self.desk.as_deref(), s(a, "op"), &to).await?;
                if s(a, "op") == "settings" {
                    self.set_place(Place::Desk);
                }
                Ok(r)
            }
            "script" => {
                let b = self.browser().await?;
                b.ready(Duration::from_millis(wait)).await;
                if b.eval("__dive.secret()").await? == true {
                    bail!("a password, card or code is filled in on this page, so no script runs here; use click and type");
                }
                self.set_place(Place::Web);
                let t = b.active()?.target;
                let end = Instant::now() + Duration::from_millis(wait);
                let v = b.script(&t, text, end).await?;
                let out = v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string());
                *self.returned.lock().unwrap() = v.clone();
                Ok(if v.is_null() { "script ran".into() } else { format!("script returned: {}", crate::prompt::outside(&out.chars().take(4000).collect::<String>())) })
            }
            "paste" => {
                let kept = match &*self.returned.lock().unwrap() {
                    Value::Null => String::new(),
                    Value::String(t) => t.clone(),
                    v => v.to_string(),
                };
                let text = if text.is_empty() { &kept } else { text };
                if text.is_empty() {
                    bail!("nothing to paste: give `text`, or let a script before it return some");
                }
                if !target.is_empty() {
                    self.click(&target, "left", 1, wait, None).await?;
                }
                if self.here().await == Place::Desk {
                    return self.type_in("", text, false, false, wait).await;
                }
                let b = self.browser().await?;
                b.ready(Duration::from_millis(wait)).await;
                if target.is_empty()
                    && let Some(p) = b.eval("__dive.canvas()").await?.as_array()
                {
                    b.hover(p[0].as_f64().unwrap_or(0.0), p[1].as_f64().unwrap_or(0.0)).await?;
                }
                match b.eval(&format!("__dive.paste({})", json!(text))).await?.as_str() {
                    Some("secret") => bail!("that is a password or card field; the user fills it themselves"),
                    Some("insert") => b.insert_text(text).await?,
                    Some("nowhere") => return Ok("pasted, but nothing there takes text, so check that it arrived".into()),
                    _ => {}
                }
                Ok("pasted".into())
            }
            "say" => {
                // Not "it's open" over a page that never came.
                if self.unseen.swap(false, Ordering::Relaxed)
                    && *self.place.lock().unwrap() == Place::Web
                    && let Some(b) = self.browser_ready()
                {
                    tokio::time::sleep(Duration::from_millis(16)).await;
                    b.ready(Duration::from_secs(6)).await;
                    if b.eval("location.protocol").await.is_ok_and(|p| p == "chrome-error:") {
                        bail!("the page didn't load, so nothing was said");
                    }
                }
                if a["partial"] != true {
                    self.say(text, "done", a);
                }
                Ok("shown".into())
            }
            "tab" => {
                let b = self.browser().await?;
                self.set_place(Place::Web);
                self.point_at_browser(90.0, 72.0);
                if s(a, "op") == "close" && !target.is_empty() {
                    let n = b.close_tabs(&target).await?;
                    return Ok(format!("closed {n} tab{}", if n == 1 { "" } else { "s" }));
                }
                let r = match target.as_str() {
                    "" if s(a, "op") == "close" => b.close_tab().await.map(|_| "tab closed".into()),
                    "new" => b.goto("about:blank", true).await.map(|_| "new tab".into()),
                    "close" => b.close_tab().await.map(|_| "tab closed".into()),
                    t => b.switch(t).await.map(|t| format!("switched to {t}")),
                };
                if r.is_ok() {
                    self.browser_front(&b).await;
                }
                r
            }
            "back" | "forward" => {
                self.point_at_browser(if what == "back" { 24.0 } else { 58.0 }, 28.0);
                let b = self.browser().await?;
                b.back(if what == "back" { -1 } else { 1 }).await?;
                self.set_place(Place::Web);
                self.browser_front(&b).await;
                Ok(format!("went {what}"))
            }
            "drag" => {
                let to = s(a, "to");
                self.drag(&target, to, wait).await
            }
            "media" => {
                let b = self.browser().await?;
                b.ready(Duration::from_secs(5)).await;
                let to = match &a["to"] {
                    Value::String(x) => x.clone(),
                    Value::Number(n) => n.to_string(),
                    _ => String::new(),
                };
                let op = if s(a, "op").is_empty() { &target } else { s(a, "op") };
                let call = format!("__dive.media({},{})", json!(op), json!(to));
                // An embedded player is in a frame of its own.
                let v = match b.eval("__dive.plays()").await? == true {
                    true => b.eval(&call).await?,
                    false => match self.in_frames(&b, &format!("__dive.plays()&&{call}")).await {
                        Some(v) => v,
                        None => b.eval(&call).await?,
                    },
                };
                match v["error"].as_str() {
                    Some(e) => bail!("{e}"),
                    None => Ok(format!("{op}: at {}s of {}s{}", v["t"], v["d"], if v["paused"] == true { ", paused" } else { "" })),
                }
            }
            _ => bail!("unknown action \"{what}\""),
        }
    }

    async fn open(self: &Arc<Self>, t: &str, new: bool) -> Result<String> {
        if t.is_empty() {
            bail!("open needs a site, address or app name");
        }
        if let Some(d) = &self.desk {
            d.close_overview().await;
        }
        let app = if matching::url(t).is_none() && matching::file(t).is_none() && self.desk.is_some() { apps::find(t) } else { None };
        // An installed app wins over a website of the same name.
        if let Some((name, id)) = &app
            && (matching::norm(name) == matching::norm(t) || matching::site(t).is_none())
        {
            let ids = |w: Vec<Value>| w.iter().filter_map(|w| w["id"].as_u64()).collect::<Vec<_>>();
            let at = self.windows().await;
            let front = |w: &[Value]| w.iter().find(|w| w["focused"] == true && w["w"] != 0).map(|w| (w["id"].as_u64(), s(w, "app").to_string()));
            let was = front(&at);
            // One that is open already comes to the front, as from the dock; launching it again can leave it behind.
            let mine = at.iter().filter(|w| !new && s(w, "app") == name && w["w"] != 0).max_by_key(|w| w["z"].as_i64()).and_then(|w| w["id"].as_u64());
            let before = ids(at);
            let shown = match (&self.desk, mine) {
                (Some(d), Some(w)) => d.focus_window(w).await.unwrap_or(false),
                _ => false,
            };
            if !shown {
                apps::launch(id, self.desk.as_ref().map(|d| &d.bus)).await?;
            }
            self.set_place(Place::Desk);
            let mut raised = false;
            for _ in 0..200 {
                tokio::time::sleep(Duration::from_millis(15)).await;
                // GNOME may open the window behind the current one; bring it forward.
                if !raised
                    && let Some(d) = &self.desk
                    && let Ok(w) = d.windows().await
                    && let Some(new) = ids(w).into_iter().find(|i| !before.contains(i))
                {
                    raised = d.focus_window(new).await.unwrap_or(false);
                }
                // Not before it is its own window that is in front, and has a size to be moved by.
                let all = self.windows().await;
                let here = all.is_empty() || front(&all).is_some_and(|f| f.1 == *name || f.0.is_some_and(|i| !before.contains(&i)) || !shown && was.as_ref().is_some_and(|w| w.0 != f.0));
                if here
                    && let (Some(a), Some(_)) = (&self.a11y, &self.desk)
                    && let Ok(w) = a.look(&all, None).await
                    && !w.text.is_empty()
                {
                    return Ok(format!("{name} is open"));
                }
            }
            return Ok(format!("started {name}"));
        }
        let file = matching::file(t);
        if let Some(f) = file.as_ref().filter(|f| !matching::shows(f)) {
            // The app that is for this kind of file, which may already be open.
            let o = tokio::process::Command::new("xdg-open").arg(f).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().await?;
            if !o.success() {
                bail!("no app here opens {}", f.display());
            }
            self.set_place(Place::Desk);
            tokio::time::sleep(Duration::from_millis(600)).await;
            return Ok(format!("opened {}", f.display()));
        }
        let url = file.and_then(|f| reqwest::Url::from_file_path(f).ok()).map(String::from).or_else(|| matching::url(t)).or(matching::site(t).map(Into::into)).ok_or_else(|| anyhow!("no app or site called \"{t}\"; give the full address"))?;
        if let Some(q) = gate::address(&url, |h| self.hosts.lock().unwrap().contains(h)) {
            self.confirm(q, &url).await?;
        }
        self.hosts.lock().unwrap().insert(gate::host(&url).to_string());
        let b = self.browser().await?;
        self.set_place(Place::Web);
        self.point_at_browser(260.0, 28.0);
        b.goto(&url, new).await?;
        self.browser_front(&b).await;
        Ok(format!("opened {}", gate::host(&url)))
    }

    /// Brings the browser out from behind another app's window, so that what was opened there is what is seen and used.
    async fn browser_front(&self, b: &Browser) {
        let Some(d) = &self.desk else { return };
        let w: Vec<_> = self.windows().await.into_iter().filter(|w| b.owns(w)).collect();
        if w.iter().any(|w| w["focused"] == true) {
            return;
        }
        let title = b.active().map(|t| t.title).unwrap_or_default();
        let Some(id) = w.iter().find(|w| !title.is_empty() && s(w, "title").starts_with(&title)).or(w.first()).and_then(|w| w["id"].as_u64()) else { return };
        if d.focus_window(id).await.is_ok() {
            for _ in 0..15 {
                tokio::time::sleep(Duration::from_millis(20)).await;
                if self.windows().await.iter().any(|w| w["id"] == id && w["focused"] == true) {
                    break;
                }
            }
        }
    }

    /// Waits for a target in the page and scrolls it into view. Survives page loads on the way.
    async fn web_target(&self, on: &str, wait: u64) -> Result<Value> {
        let b = self.browser().await?;
        b.ready(Duration::from_millis(wait)).await;
        let end = Instant::now() + Duration::from_millis(wait);
        let t = b.active()?.target;
        let call = format!("__dive.waitTarget({},{wait})", json!(on));
        let v = tokio::select! {
            v = b.eval_in(&t, &call, end) => v?,
            v = self.framed_target(&b, on, "{}") => v.1,
        };
        if v["gone"] == true {
            bail!("{on} is no longer on the page");
        }
        if v["none"] == true || v.is_null() {
            let near: Vec<&str> = v["near"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            bail!("no \"{on}\" on the page{}", if near.is_empty() { String::new() } else { format!("; closest: {}", near.join(" | ")) });
        }
        if v["disabled"] == true {
            bail!("\"{}\" is disabled", s(&v, "name"));
        }
        if v["covered"] == true {
            bail!("\"{}\" is covered by \"{}\"; deal with that first", s(&v, "name"), s(&v, "under"));
        }
        self.vague.store(v["same"].as_u64().unwrap_or(1) > 1, Ordering::Relaxed);
        Ok(v)
    }

    /// Finds a target in the page's frames from other sites, looking until there is one. Its place is given as on the page.
    async fn framed_target(&self, b: &Browser, on: &str, how: &str) -> (Frame, Value) {
        let mine = framed(on);
        if mine.is_none() {
            // The page itself comes first.
            tokio::time::sleep(Duration::from_millis(60)).await;
        }
        let call = format!("__dive.target({},{how})", json!(on));
        loop {
            if let Ok(size) = b.eval("__dive.foreign()").await
                && let (Some(w), Some(h)) = (size[0].as_f64(), size[1].as_f64())
            {
                let all = || async { b.frames(w, h, true).await.into_iter().filter(|f| mine.is_none_or(|n| f.n == n)).collect::<Vec<_>>() };
                let frames = all().await;
                let found = futures_util::future::join_all(frames.iter().map(|f| b.eval_frame(f, w, h, &call))).await;
                for (f, v) in frames.into_iter().zip(found) {
                    let Ok(mut v) = v else { continue };
                    if v["s"].as_f64().unwrap_or(0.0) < 45.0 || v["covered"] == true || v["disabled"] == true {
                        continue;
                    }
                    // Bringing it into view may have moved the frame.
                    let f = if v["seen"] == true { f } else { all().await.into_iter().find(|g| g.n == f.n).unwrap_or(f) };
                    let o = b.eval("__dive.origin()").await.unwrap_or_default();
                    for (k, i) in [("x", 0), ("y", 1)] {
                        v[k] = json!(v[k].as_f64().unwrap_or(0.0) + f.at[i]);
                        v["box"][i] = json!(v["box"][i].as_f64().unwrap_or(0.0) + f.at[i]);
                        v[["ox", "oy"][i]] = o[i].clone();
                    }
                    return (f, v);
                }
            }
            tokio::time::sleep(Duration::from_millis(120)).await;
        }
    }

    /// Runs something in every frame from another site, for the first answer that is worth something.
    async fn in_frames(&self, b: &Browser, call: &str) -> Option<Value> {
        let size = b.eval("__dive.foreign()").await.ok()?;
        let (w, h) = (size[0].as_f64()?, size[1].as_f64()?);
        let frames = b.frames(w, h, true).await;
        let found = futures_util::future::join_all(frames.iter().map(|f| b.eval_frame(f, w, h, call))).await;
        found.into_iter().flatten().find(|v| !v.is_null() && v != false && v != "")
    }

    /// Page coordinates to screen coordinates.
    fn screen(v: &Value) -> (f64, f64) {
        let f = |k: &str| v[k].as_f64().unwrap_or(0.0);
        (f("x") + f("ox"), f("y") + f("oy"))
    }

    async fn click(&self, on: &str, button: &str, count: u32, wait: u64, set: Option<bool>) -> Result<String> {
        if let Some((x, y)) = self.point(on) {
            self.confirm(format!("Click at {x},{y}"), "it can't be told what is there").await?;
            let _h = self.hands.lock().await;
            self.cursor(x, y, "click");
            let d = self.desk.as_ref();
            return match (self.here().await, d) {
                (_, Some(d)) => {
                    self.clear_way(&[(x, y)]).await;
                    let page = self.arm(count).await;
                    d.click(x, y, button, count).await?;
                    Self::felt(page).await;
                    Ok(format!("clicked {x},{y}"))
                }
                _ => self.browser().await?.click(x, y, button, count).await.map(|_| format!("clicked {x},{y}")),
            };
        }
        if on.is_empty() {
            bail!("click needs a target");
        }
        if on.starts_with('d') && on[1..].parse::<u32>().is_ok() || self.here().await == Place::Desk {
            return self.desk_click(on, button, count, wait).await;
        }
        let v = self.web_target(on, wait).await?;
        let name = s(&v, "name").to_string();
        if let Some(o) = v["options"].as_array() {
            return Ok(format!("\"{name}\" has {}; choose with type", o.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" | ")));
        }
        let ticked = v["ticked"].as_bool();
        if ticked.is_some() && ticked == set {
            return Ok(format!("\"{name}\" was already {}", if set == Some(true) { "ticked" } else { "unticked" }));
        }
        if let Some(q) = gate::press(&name) {
            let b = self.browser().await?.active()?;
            self.confirm(q, &format!("on {}", gate::host(&b.url))).await?;
        }
        let p = Self::screen(&v);
        self.cursor(p.0, p.1, "click");
        let b = self.browser().await?;
        b.click(v["x"].as_f64().unwrap_or(0.0), v["y"].as_f64().unwrap_or(0.0), button, count).await?;
        if s(&v, "role") == "link" || v["submit"] == true {
            // Long enough for the browser to report that a page load has begun.
            tokio::time::sleep(Duration::from_millis(12)).await;
        }
        let many = v["n"].as_u64().unwrap_or(1);
        let many = if many > 1 { format!(" (first of {many} alike)") } else { String::new() };
        let now = ticked.map_or("", |t| if t { ", now unticked" } else { ", now ticked" });
        Ok(format!("clicked {} \"{name}\"{many}{now}", s(&v, "role")))
    }

    /// What the app in use says about `q`.
    async fn desk_text(&self, q: &str) -> Option<String> {
        let a = self.a11y.as_ref()?;
        a.look(&self.others().await, None).await.ok()?;
        Some(a.read(q)).filter(|t| !t.is_empty())
    }

    async fn hover(&self, on: &str, wait: u64) -> Result<String> {
        let desk = self.here().await == Place::Desk || on.starts_with('d') && on[1..].parse::<u32>().is_ok();
        let (x, y, name) = match self.point(on) {
            Some((x, y)) => (x, y, on.to_string()),
            None if desk => {
                let n = self.desk_node(on, wait).await?;
                let b = n.area.ok_or_else(|| anyhow!("it isn't known where \"{}\" is", n.name))?;
                (b[0] + b[2] / 2.0, b[1] + b[3] / 2.0, n.name)
            }
            None => {
                let v = self.web_target(on, wait).await?;
                let p = Self::screen(&v);
                self.cursor(p.0, p.1, "move");
                self.browser().await?.hover(v["x"].as_f64().unwrap_or(0.0), v["y"].as_f64().unwrap_or(0.0)).await?;
                return Ok(format!("pointing at \"{}\"", s(&v, "name")));
            }
        };
        self.cursor(x, y, "move");
        let _h = self.hands.lock().await;
        let d = self.desk.as_ref().ok_or_else(|| anyhow!("no desktop control here"))?;
        self.clear_way(&[(x, y)]).await;
        d.move_to(x, y).await?;
        d.flush().await?;
        Ok(format!("pointing at \"{name}\""))
    }

    async fn desk_node(&self, on: &str, wait: u64) -> Result<a11y::Node> {
        let a = self.a11y.as_ref().ok_or_else(|| anyhow!("desktop apps can't be read here"))?;
        let end = Instant::now() + Duration::from_millis(wait);
        if on.starts_with('d')
            && let Some(n) = a.find(on)
        {
            return Ok(n);
        }
        loop {
            let w = self.others().await;
            let seen = a.look(&w, None).await;
            if let Some(n) = a.find(on) {
                return Ok(n);
            }
            if Instant::now() > end {
                let t = seen.map(|w| w.app).unwrap_or_else(|_| "the window".into());
                bail!("no \"{on}\" in {t}");
            }
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    }

    /// The windows but for our browser's, which is read as a page.
    async fn others(&self) -> Vec<Value> {
        let b = self.browser_ready();
        self.windows().await.into_iter().filter(|w| !b.as_ref().is_some_and(|b| b.owns(w))).collect()
    }

    async fn windows(&self) -> Vec<Value> {
        match &self.desk {
            Some(d) => d.windows().await.unwrap_or_default(),
            None => vec![],
        }
    }

    /// Brings the window a control is in to the front, for what can only be done there.
    async fn bring(&self, n: &a11y::Node) {
        if let (Some(id), Some(d)) = (n.behind, &self.desk) {
            let _ = d.focus_window(id).await;
            tokio::time::sleep(Duration::from_millis(80)).await;
        }
    }

    async fn desk_click(&self, on: &str, button: &str, count: u32, wait: u64) -> Result<String> {
        let n = self.desk_node(on, wait).await?;
        if !n.has(24) {
            bail!("\"{}\" is disabled", n.name);
        }
        if let Some(q) = gate::press(&n.name) {
            self.confirm(q, "in the app you are using").await?;
        }
        if let Some(b) = n.area {
            self.cursor(b[0] + b[2] / 2.0, b[1] + b[3] / 2.0, "click");
        }
        let a = self.a11y.as_ref().unwrap();
        if button == "left" && count == 1 && a.press(&n).await? {
            return Ok(format!("pressed {} \"{}\"", n.role, n.name));
        }
        let (Some(b), Some(d)) = (n.area, &self.desk) else {
            if a.focus(&n).await && button == "left" {
                self.desk.as_ref().unwrap().key("Enter").await?;
                return Ok(format!("pressed \"{}\" with the keyboard", n.name));
            }
            bail!("\"{}\" can't be pressed without the Computer Dive shell extension", n.name)
        };
        let _h = self.hands.lock().await;
        self.bring(&n).await;
        let (x, y) = (b[0] + b[2] / 2.0, b[1] + b[3] / 2.0);
        self.clear_way(&[(x, y)]).await;
        d.click(x, y, button, count).await?;
        Ok(format!("clicked {} \"{}\"", n.role, n.name))
    }

    async fn type_in(&self, on: &str, text: &str, enter: bool, clear: bool, wait: u64) -> Result<String> {
        if self.here().await == Place::Desk || on.starts_with('d') && on[1..].parse::<u32>().is_ok() {
            let d = self.desk.as_ref().ok_or_else(|| anyhow!("no desktop control here"))?;
            let a = self.a11y.as_ref().ok_or_else(|| anyhow!("desktop apps can't be read here"))?;
            let n = if on.is_empty() {
                let w = self.others().await;
                let _ = a.look(&w, None).await;
                a.first_field()
            } else {
                match self.desk_node(on, wait.min(400)).await {
                    Ok(n) => Some(n),
                    Err(_) if !on.starts_with('d') || on[1..].parse::<u32>().is_err() => match a.only_field() {
                        Some(n) => Some(n),
                        None => Some(self.desk_node(on, wait).await?),
                    },
                    Err(e) => return Err(e),
                }
            };
            if n.as_ref().is_some_and(|n| n.password) {
                bail!("that is a password field; the user types it themselves");
            }
            let field = n.as_ref().map(|n| n.name.clone()).unwrap_or_default();
            if enter && let Some(q) = gate::enter(&field, text) {
                self.confirm(q, &field).await?;
            }
            if let Some(b) = n.as_ref().and_then(|n| n.area) {
                self.cursor(b[0] + 12.0, b[1] + b[3] / 2.0, "type");
            }
            let _h = self.hands.lock().await;
            if let Some(n) = &n {
                if ["slider", "spinner"].contains(&n.role) && let Ok(v) = text.trim().trim_end_matches('%').parse::<f64>() {
                    if !a.set_number(n, v).await {
                        bail!("\"{field}\" did not take {v}; it is at {}", n.value);
                    }
                    return Ok(format!("\"{field}\" is at {v}"));
                }
                if clear && !on.is_empty() && n.role == "textbox" && a.set_text(n, text).await {
                    if n.behind.is_none() || enter {
                        self.bring(n).await;
                        a.focus(n).await;
                    }
                } else {
                    self.bring(n).await;
                    if !a.focus(n).await && !n.has(a11y::FOCUSED) {
                        let Some(b) = n.area else { bail!("\"{}\" would not take the keyboard, so nothing was typed", n.name) };
                        let (x, y) = (b[0] + b[2] / 2.0, b[1] + b[3] / 2.0);
                        self.clear_way(&[(x, y)]).await;
                        d.click(x, y, "left", 1).await?;
                    }
                    if clear && !on.is_empty() && n.role == "textbox" {
                        d.key("ctrl+a").await?;
                        d.key("BackSpace").await?;
                    }
                    // Keys only reach what the keyboard layout has, and are slow for long text.
                    if (text.is_ascii() && text.len() < 60) || !a.insert(n, text).await {
                        d.write(text, n.role == "terminal").await?;
                    }
                }
            } else {
                d.write(text, false).await?;
            }
            if enter {
                d.key("Enter").await?;
            }
            return Ok(format!("typed into \"{field}\""));
        }
        let b = self.browser().await?;
        b.ready(Duration::from_millis(wait)).await;
        let t = b.active()?.target;
        let end = Instant::now() + Duration::from_millis(wait);
        let arg = if on.is_empty() { json!(null) } else { json!(on) };
        let call = format!("(async()=>{{const e=performance.now()+{wait};for(;;){{const t=__dive.prepType({arg},{clear},{});if(t||performance.now()>e)return t;await new Promise(r=>setTimeout(r,25))}}}})()", json!(text));
        let v = if on.is_empty() && let Some(v) = self.in_frames(&b, &format!("document.hasFocus()&&__dive.prepType(null,{clear},{})", json!(text))).await {
            v
        } else {
            tokio::select! {
                v = b.eval_in(&t, &call, end) => v?,
                (f, v) = self.framed_target(&b, on, "{field:true}"), if !on.is_empty() => {
                    // A real click takes the keyboard there; then what is in the field can be selected.
                    b.click(v["x"].as_f64().unwrap_or(0.0), v["y"].as_f64().unwrap_or(0.0), "left", 1).await?;
                    let mut p = b.eval_frame(&f, 1e5, 1e5, &format!("__dive.prepType({arg},{clear},{})", json!(text))).await?;
                    for k in ["x", "y", "ox", "oy", "box"] {
                        p[k] = v[k].clone();
                    }
                    p
                }
            }
        };
        if v.is_null() {
            bail!("no text field{} on the page", if on.is_empty() { String::new() } else { format!(" \"{on}\"") });
        }
        self.vague.store(v["same"].as_u64().unwrap_or(1) > 1, Ordering::Relaxed);
        if let Some(k) = v["bad"].as_str() {
            bail!("\"{}\" is a {k} field and can't take \"{text}\"; give it like {}", s(&v, "name"), match k {
                "time" => "14:30",
                "month" => "2027-01",
                "week" => "2027-W03",
                "datetime-local" => "2027-01-31T14:30",
                "color" => "#3366ff",
                "range" => "40",
                _ => "2027-01-31",
            });
        }
        if v["pwd"] == true {
            bail!("that is a password or card field; the user types it themselves");
        }
        let name = s(&v, "name").to_string();
        if let Some(c) = v["chose"].as_str() {
            let p = Self::screen(&v);
            self.cursor(p.0, p.1, "click");
            return Ok(format!("chose \"{c}\" in \"{name}\""));
        }
        if let Some(o) = v["options"].as_array() {
            bail!("\"{name}\" has no option \"{text}\"; it has {}", o.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" | "));
        }
        if enter && let Some(q) = gate::enter(&name, text) {
            self.confirm(q, &format!("on {}", gate::host(&b.active()?.url))).await?;
        }
        let p = Self::screen(&v);
        self.cursor(p.0 - v["box"][2].as_f64().unwrap_or(0.0) / 2.0 + 14.0, p.1, "type");
        if v["focused"] != true {
            b.click(v["x"].as_f64().unwrap_or(0.0), v["y"].as_f64().unwrap_or(0.0), "left", 1).await?;
        }
        if text.is_empty() && clear {
            b.key("Backspace").await?
        } else {
            b.insert_text(text).await?;
            if b.eval("__dive.took()").await.is_ok_and(|v| v == false) {
                bail!("\"{name}\" did not take the text");
            }
        }
        if enter {
            b.key("Enter").await?;
            tokio::time::sleep(Duration::from_millis(12)).await;
        }
        Ok(format!("typed into \"{name}\"{}", if enter { " and pressed Enter" } else { "" }))
    }

    /// Whether `on` is for running text, which may go in while it is still being written. None: not there yet.
    pub async fn takes_prose(&self, on: &str) -> Option<bool> {
        if self.here().await == Place::Desk {
            return Some(false);
        }
        self.browser_ready()?.eval(&format!("__dive.prose({})", json!(on))).await.ok()?.as_bool()
    }

    async fn key(&self, chord: &str, times: u64) -> Result<String> {
        let desk = self.here().await == Place::Desk;
        crate::keys::parse(chord)?;
        if chord.eq_ignore_ascii_case("enter") || chord.eq_ignore_ascii_case("return") || chord.eq_ignore_ascii_case("ctrl+enter") {
            let field = if desk {
                self.a11y.as_ref().and_then(|a| a.first_field()).map(|n| n.name).unwrap_or_default()
            } else {
                self.browser().await?.eval("__dive.target('focused')").await.map(|v| s(&v, "name").to_string()).unwrap_or_default()
            };
            if let Some(q) = gate::enter(&field, "").or(gate::press(&field)) {
                self.confirm(q, &field).await?;
            }
        }
        let _h = self.hands.lock().await;
        for _ in 0..times.max(1) {
            match &self.desk {
                Some(d) if desk => d.key(chord).await?,
                d => {
                    let b = self.browser().await?;
                    match crate::keys::browser(chord) {
                        Some("reload") => b.reload().await?,
                        Some(_) => self.browser_key(&b, d.as_ref(), chord).await?,
                        None => b.key(chord).await?,
                    }
                }
            }
        }
        Ok(format!("pressed {chord}"))
    }

    /// Zoom, tabs, find: the browser itself answers these, and only to a real keyboard.
    async fn browser_key(&self, b: &Browser, d: Option<&Arc<Desk>>, chord: &str) -> Result<()> {
        let d = d.ok_or_else(|| anyhow!("{chord} needs the desktop"))?;
        b.focus_page().await?;
        if b.eval("document.hasFocus()").await? != true {
            let title = b.active()?.title;
            let w = self.windows().await.into_iter().find(|w| !title.is_empty() && s(w, "title").starts_with(&title)).and_then(|w| w["id"].as_u64());
            if let Some(id) = w {
                d.focus_window(id).await?;
                tokio::time::sleep(Duration::from_millis(60)).await;
            }
            if b.eval("document.hasFocus()").await? != true {
                bail!("the browser isn't in front, so {chord} would go elsewhere");
            }
        }
        d.key(chord).await
    }

    async fn scroll(&self, on: &str, to: Option<&str>, by: f64) -> Result<String> {
        if self.here().await == Place::Desk {
            let d = self.desk.as_ref().unwrap();
            let _h = self.hands.lock().await;
            match to {
                Some(t) if t.eq_ignore_ascii_case("top") => d.key("ctrl+Home").await?,
                Some(t) if t.eq_ignore_ascii_case("bottom") => d.key("ctrl+End").await?,
                _ => d.wheel((by * 8.0).round() as i32, false).await?,
            }
            return Ok("scrolled".into());
        }
        let b = self.browser().await?;
        b.ready(Duration::from_secs(4)).await;
        let v = b.eval(&format!("__dive.scroll({by},{},{})", json!(to), if on.is_empty() { json!(null) } else { json!(on) })).await?;
        if v != true && to.is_none() && on.is_empty() {
            b.wheel(by).await?;
            return Ok("turned the wheel over the page, which doesn't scroll by itself".into());
        }
        if v == true { Ok("scrolled".into()) } else { bail!("could not scroll{}", to.map(|t| format!(" to \"{t}\"")).unwrap_or_default()) }
    }

    /// Before a press of the real pointer on what may be the page, and after it: goes on once the page has had it.
    async fn arm(&self, times: u32) -> Option<Arc<Browser>> {
        if self.here().await != Place::Web {
            return None;
        }
        let b = self.browser_ready()?;
        b.eval(&format!("__dive.arm({times})")).await.ok()?;
        Some(b)
    }
    async fn felt(page: Option<Arc<Browser>>) {
        if let Some(b) = page {
            // The press may have opened another page, and then there is nothing to wait for.
            let _ = tokio::time::timeout(Duration::from_millis(300), b.eval("__dive.felt()")).await;
        }
    }

    async fn drag(&self, from: &str, to: &str, wait: u64) -> Result<String> {
        if self.point(from).is_some() {
            self.confirm(format!("Drag from {from} to {to}"), "it can't be told what is there").await?;
        }
        let _h = self.hands.lock().await;
        if let (Some(a), Some(b)) = (self.point(from), self.point(to)) {
            self.cursor(a.0, a.1, "drag");
            match &self.desk {
                Some(d) => {
                    self.clear_way(&[a, b]).await;
                    // On its own, so a halt can't leave the button held down; it is over in a moment.
                    let (d, page) = (d.clone(), self.arm(1).await);
                    tokio::spawn(async move { d.drag(a, b).await }).await??;
                    Self::felt(page).await
                }
                None => self.browser().await?.drag(a, b).await?,
            }
            self.cursor(b.0, b.1, "drag");
            return Ok("dragged".into());
        }
        if self.here().await == Place::Desk {
            let (a, b) = (self.desk_node(from, wait).await?, self.desk_node(to, wait).await?);
            let mid = |n: &a11y::Node| n.area.map(|b| (b[0] + b[2] / 2.0, b[1] + b[3] / 2.0)).ok_or_else(|| anyhow!("it isn't known where \"{}\" is", n.name));
            let (p, q, d) = (mid(&a)?, mid(&b)?, self.desk.clone().ok_or_else(|| anyhow!("no desktop control here"))?);
            self.cursor(p.0, p.1, "drag");
            self.clear_way(&[p, q]).await;
            tokio::spawn(async move { d.drag(p, q).await }).await??;
            self.cursor(q.0, q.1, "drag");
            return Ok(format!("dragged \"{}\" to \"{}\"", a.name, b.name));
        }
        let (a, b) = (self.web_target(from, wait).await?, self.web_target(to, wait).await?);
        let p = |v: &Value| (v["x"].as_f64().unwrap_or(0.0), v["y"].as_f64().unwrap_or(0.0));
        let (web, from, to) = (self.browser().await?, p(&a), p(&b));
        tokio::spawn(async move { web.drag(from, to).await }).await??;
        Ok(format!("dragged \"{}\" to \"{}\"", s(&a, "name"), s(&b, "name")))
    }

    /// What the page has called out since it was last looked at, and any box it put up.
    pub async fn news(&self) -> Vec<String> {
        if *self.place.lock().unwrap() != Place::Web {
            return vec![];
        }
        let Some(b) = self.browser_ready() else { return vec![] };
        b.ready(Duration::from_secs(10)).await;
        let mut all = b.said();
        if let Ok(v) = b.eval("__dive.alerts()").await {
            all.extend(v.as_array().into_iter().flatten().filter_map(Value::as_str).map(Into::into));
        }
        all
    }

    /// What the last script returned.
    pub fn returned(&self) -> Value {
        self.returned.lock().unwrap().clone()
    }

    /// The current screen as text. `full` ignores what this worker has already seen.
    pub async fn look(&self, who: &str, full: bool, max: usize) -> Result<String> {
        self.look_at(who, full, max, None).await
    }

    /// What the user's mouse is on and what they have selected, for when they say "this". Empty when there is nothing to tell.
    pub async fn pointed(&self) -> String {
        let Some(b) = self.browser_ready() else { return String::new() };
        if self.here().await == Place::Desk {
            return String::new();
        }
        let idle = self.acted.lock().unwrap().map_or(1e9, |t| t.elapsed().as_secs_f64() * 1000.0);
        let r = tokio::time::timeout(Duration::from_millis(200), b.eval(&format!("__dive.pointed({idle})"))).await;
        r.ok().and_then(Result::ok).and_then(|v| v.as_str().map(Into::into)).unwrap_or_default()
    }

    /// Every control of the page, off the screen too. None outside the browser.
    pub async fn every(&self) -> Result<Option<Value>> {
        let Some(b) = self.browser_ready() else { return Ok(None) };
        if self.here().await == Place::Desk {
            return Ok(None);
        }
        b.ready(Duration::from_secs(4)).await;
        b.eval("__dive.every()").await.map(Some)
    }

    /// The same for any window, which stays where it is.
    pub async fn look_at(&self, who: &str, full: bool, max: usize, which: Option<&str>) -> Result<String> {
        if let Some(w) = which {
            let a = self.a11y.as_ref().ok_or_else(|| anyhow!("desktop apps can't be read here"))?;
            let l = a.look(&self.windows().await, Some(w)).await?;
            return Ok(self.delta(who, &format!("{} — {} [behind; pressing and filling its controls by number leaves it there]", l.app, l.title), l.text, full, max));
        }
        self.unseen.store(false, Ordering::Relaxed);
        let said = self.browser_ready().map(|b| b.said()).unwrap_or_default();
        let desk = self.here().await == Place::Desk;
        if desk {
            let a = self.a11y.as_ref().unwrap();
            let w = self.others().await;
            if let Ok(l) = a.look(&w, None).await {
                *self.names.lock().unwrap() = a.names();
                if let Some(b) = self.browser_ready() {
                    b.named().await;
                }
                let behind = self.browser_ready().and_then(|b| b.active().ok()).map(|t| format!(" [the browser is behind it, on \"{}\"]", t.title)).unwrap_or_default();
                if l.text.len() > 1 {
                    return Ok(self.delta(who, &format!("{} — {}{behind}", l.app, l.title), l.text, full, max));
                }
            }
            // Never another window's text in its place.
            if let Some(f) = w.iter().find(|w| w["focused"] == true) {
                self.names.lock().unwrap().clear();
                return Ok(format!("{} — {}\n(This window can't be read as text. `look` with `image` shows it; click places in the picture as `i640,400`, and use the keyboard.)", s(f, "app"), s(f, "title")));
            }
        }
        let Some(b) = self.browser_ready() else { return Ok("Nothing is open yet.".into()) };
        b.ready(Duration::from_secs(4)).await;
        let v = b.eval(&format!("__dive.look({{max:{max}}})")).await?;
        let read = |v: &Value| v["lines"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect::<Vec<_>>();
        let mut lines = read(&v);
        let mut max = max;
        if v["frames"].as_u64().unwrap_or(0) > 0 {
            let (w, h) = (v["w"].as_f64().unwrap_or(0.0), v["h"].as_f64().unwrap_or(0.0));
            let frames = b.frames(w, h, false).await;
            for r in futures_util::future::join_all(frames.iter().map(|f| b.eval_frame(f, w, h, "__dive.look({max:40})"))).await.into_iter().flatten() {
                let inside = read(&r);
                if !inside.is_empty() {
                    lines.push(format!("[in a frame from {}]", gate::host(s(&r, "url"))));
                    max += inside.len() + 1;
                    lines.extend(inside);
                }
            }
        }
        lines.extend(said.iter().map(|t| format!("- the page put up a message box: \"{t}\"")));
        *self.names.lock().unwrap() = lines.iter().filter(|l| !l.starts_with(['-', '#'])).filter_map(|l| l.split('"').nth(1)).filter(|n| n.len() > 1 && n.len() < 40).map(Into::into).collect();
        self.hosts.lock().unwrap().insert(gate::host(s(&v, "url")).to_string());
        let tabs = b.named().await;
        let mut head = format!("{} — {}", s(&v, "title"), s(&v, "url").chars().take(140).collect::<String>());
        if tabs.len() > 1 {
            let i = b.active().ok().and_then(|a| tabs.iter().position(|t| t.target == a.target)).unwrap_or(0);
            let all: Vec<String> = tabs.iter().take(20).enumerate().map(|(n, t)| format!("{} {}", n + 1, t.title.chars().take(28).collect::<String>())).collect();
            head += &format!(" [tab {} of {}: {}]", i + 1, tabs.len(), all.join(" | "));
        }
        if v["pages"].as_f64().unwrap_or(1.0) > 1.2 {
            head += &format!(" [screen {} of {}]", v["scroll"].as_f64().unwrap_or(0.0) + 1.0, v["pages"]);
        }
        if let Some(m) = v["media"].as_object() {
            head += &format!(" [video {}s of {}s{}]", m["t"], m["d"], if m["paused"] == true { ", paused" } else { ", playing" });
        }
        Ok(self.delta(who, &head, lines, full, max))
    }

    /// Only what changed since this worker's last look, when that is shorter.
    fn delta(&self, who: &str, head: &str, lines: Vec<String>, full: bool, max: usize) -> String {
        let key = head.split(" [").next().unwrap_or(head).to_string();
        let old = self.scenes.lock().unwrap().insert(who.into(), (key.clone(), lines.clone()));
        if !full
            && let Some((k, o)) = old
            && k == key
        {
            let (was, now): (HashSet<&String>, HashSet<&String>) = (o.iter().collect(), lines.iter().collect());
            let add: Vec<String> = lines.iter().filter(|l| !was.contains(l)).map(|l| format!("+ {l}")).collect();
            let gone: Vec<String> = o.iter().filter(|l| !now.contains(l)).map(|l| format!("gone {}", l.split('"').next().unwrap_or(l).trim())).collect();
            if add.is_empty() && gone.is_empty() {
                return format!("{head}\nnothing changed");
            }
            if add.len() + gone.len() < lines.len() * 2 / 3 {
                let gone = if gone.len() > 12 { vec![format!("{} items gone", gone.len())] } else { gone };
                return format!("{head}\nchanged since your last look:\n{}", add.into_iter().chain(gone).collect::<Vec<_>>().join("\n"));
            }
        }
        let more = lines.len().saturating_sub(max);
        let more = if more > 0 { format!("\n… {more} more; `read` finds them by a word") } else { String::new() };
        format!("{head}\n{}{more}", lines.into_iter().take(max).collect::<Vec<_>>().join("\n"))
    }

    /// Lets the page finish reacting before it is described.
    pub async fn settle(&self) {
        if *self.place.lock().unwrap() == Place::Desk {
            // Apps don't say when they are done; three looks alike in a row will do.
            let Some(a) = &self.a11y else { return };
            let w = self.others().await;
            let (end, mut last, mut same) = (Instant::now() + Duration::from_millis(500), None, 0);
            while same < 2 && Instant::now() < end {
                tokio::time::sleep(Duration::from_millis(40)).await;
                let now = a.look(&w, None).await.ok().map(|l| l.text);
                same = if now == last { same + 1 } else { 0 };
                last = now;
            }
            return;
        }
        let Some(b) = self.browser_ready() else { return };
        tokio::time::sleep(Duration::from_millis(16)).await;
        let slow = b.is_loading();
        b.ready(Duration::from_secs(6)).await;
        let (q, m) = if slow { (90, 700) } else { (45, 250) };
        let _ = b.eval(&format!("__dive.settle({q},{m})")).await;
    }

    /// Waits for `max`; after something was `done`, only until what came of it is there and has come to rest.
    pub async fn pause(&self, max: Duration, done: Option<String>) {
        let rest = async {
            let quiet = match done.as_deref() {
                Some("click" | "press" | "key" | "open" | "back" | "forward" | "tab" | "scroll" | "hover" | "drag") => 150,
                // Pages look things up a moment after the last letter.
                Some("type" | "paste") => 400,
                _ => return std::future::pending().await,
            };
            if *self.place.lock().unwrap() == Place::Desk {
                // An app doesn't say when it is ready; a window that has come or gone, and stays so, does.
                let before = self.scene.lock().unwrap().clone();
                let (mut last, mut same) = (before.clone(), 0);
                // A name alone also changes while the app is still busy with what was asked.
                let named = |l: &str| l.lines().map(|l| l.split('\t').step_by(2).collect::<String>()).eq(before.lines().map(|l| l.split('\t').step_by(2).collect::<String>()));
                while last == before || same < if named(&last) { 16 } else { 4 } {
                    tokio::time::sleep(Duration::from_millis(60)).await;
                    let now = self.windows_now().await;
                    same = if now == last { same + 1 } else { 0 };
                    last = now;
                }
                return;
            }
            let Some(b) = self.browser_ready() else { return std::future::pending().await };
            Self::at_rest(&b, quiet).await
        };
        let _ = tokio::time::timeout(max, rest).await;
    }

    /// Until the page has loaded, waits for no answer and nothing on it has moved for `quiet` ms.
    async fn at_rest(b: &Browser, quiet: u64) {
        loop {
            tokio::time::sleep(Duration::from_millis(20)).await;
            if !b.fetching() && b.eval(&format!("__dive.rest({quiet})")).await.is_ok_and(|v| v == true) && !b.fetching() {
                return;
            }
        }
    }

    async fn windows_now(&self) -> String {
        self.windows().await.iter().map(|w| format!("{}\t{}\t{}\n", w["id"], s(w, "title").replace(['\t', '\n'], " "), w["focused"])).collect()
    }

    /// Until what can be seen has stopped moving and its pictures are there, so that a screenshot shows how things ended up.
    pub async fn still(&self) {
        let pictures = async {
            if let Some(b) = self.browser_ready().filter(|_| *self.place.lock().unwrap() != Place::Desk) {
                let _ = tokio::time::timeout(Duration::from_millis(1600), b.eval("__dive.pictured(1500)")).await;
            }
        };
        pictures.await;
        let Some(d) = &self.desk else { return };
        let Ok(f) = d.frames().await else { return };
        // Frames only come when something changes. What never rests, like a video, is taken as it is; something small that
        // keeps moving, like our own icon at work, doesn't count.
        let mut px = vec![];
        let mut sample = || {
            let (w, _, _) = f.latest(&mut px);
            px.chunks_exact(w.max(1) * 4).step_by(8).flat_map(|r| r.as_chunks::<4>().0.iter().step_by(8).map(|p| p[1])).collect::<Vec<u8>>()
        };
        let moved = |a: &[u8], b: &[u8]| a.len() != b.len() || a.iter().zip(b).filter(|(a, b)| a.abs_diff(**b) > 12).count() * 100 > a.len();
        let (end, mut seq) = (Instant::now() + Duration::from_millis(700), f.seq.clone());
        seq.mark_unchanged();
        let (mut was, mut since) = (sample(), Instant::now());
        while Instant::now() < end
            && let Some(left) = Duration::from_millis(110).checked_sub(since.elapsed())
        {
            if !matches!(tokio::time::timeout(left, seq.changed()).await, Ok(Ok(()))) {
                return;
            }
            let now = sample();
            if moved(&was, &now) {
                (was, since) = (now, Instant::now());
            }
        }
    }

    /// Starts or ends listening for a sound; its name as the voice part calls it.
    pub fn want(&self, sound: &str, on: bool) -> Result<&'static str> {
        let q = matching::norm(sound);
        let name = SOUNDS.iter().find(|s| q.contains(s.1)).ok_or_else(|| anyhow!("only these sounds are told apart: {}", SOUNDS.map(|s| s.0).join(", ")))?.0;
        self.sounds.send_modify(|v| {
            v.retain(|s| *s != name);
            if on {
                v.push(name);
            }
        });
        Ok(name)
    }

    pub fn names(&self) -> Vec<String> {
        self.names.lock().unwrap().clone()
    }

    /// Finds a target on screen right now, without waiting or scrolling. Used by the instant path.
    pub async fn peek(&self, on: &str) -> Option<(f32, String, [f64; 4])> {
        if self.here().await == Place::Desk {
            let n = self.a11y.as_ref()?.find(on)?;
            return Some((matching::score(on, &n.name, n.role), n.name.clone(), n.area.unwrap_or_default()));
        }
        let v = self.browser_ready()?.eval(&format!("__dive.target({},{{still:true}})", json!(on))).await.ok()?;
        let score = v["s"].as_f64()?;
        if v["n"].as_u64().unwrap_or(1) > 1 && score < 99.0 || v["covered"] == true && v["seen"] == true || v["disabled"] == true {
            return None;
        }
        let g = |i: usize| v["box"][i].as_f64().unwrap_or(0.0);
        let o = |k: &str| v[k].as_f64().unwrap_or(0.0);
        if v["seen"] != true {
            // Further down the page: known, but nothing to point at.
            return Some((score as f32, s(&v, "name").into(), [0.0; 4]));
        }
        Some((score as f32, s(&v, "name").into(), [g(0) + o("ox"), g(1) + o("oy"), g(2), g(3)]))
    }

    /// Removes a drawing, or all of them.
    pub fn erase(&self, id: Option<&str>) {
        let mut d = self.drawings.lock().unwrap();
        match id {
            Some(id) => {
                for n in 0..d.remove(id).unwrap_or(0) {
                    self.show(json!({"t": "erase", "id": format!("{id}/{n}")}));
                }
            }
            None => {
                d.clear();
                self.show(json!({"t": "erase"}));
            }
        }
    }

    /// Adds one shape to the drawing `id`. Shapes are drawn one by one, as soon as each is known.
    pub async fn stroke(&self, id: &str, shape: Value, ttl: &Value) -> Result<()> {
        let shape = self.place_shape(shape).await?;
        let n = {
            let mut d = self.drawings.lock().unwrap();
            let n = d.entry(id.into()).or_insert(0);
            *n += 1;
            *n - 1
        };
        self.show(json!({"t": "draw", "id": format!("{id}/{n}"), "shapes": [shape], "ttl": ttl}));
        Ok(())
    }

    /// Something is drawn on the screen, perhaps a game in progress.
    pub fn has_ink(&self) -> bool {
        !self.drawings.lock().unwrap().is_empty()
    }

    /// Drawing something again replaces it, and `clear` starts on an empty screen.
    pub fn erase_same(&self, head: &Value) {
        if head["clear"] == true || head["id"].is_string() {
            self.erase(head["id"].as_str());
        }
    }

    pub fn drawing_id(&self, a: &Value) -> String {
        a["id"].as_str().map(Into::into).unwrap_or_else(|| format!("d{}", self.seq.fetch_add(1, Ordering::Relaxed)))
    }

    /// `around` places a shape on a control by name or number, so the model never works out pixels.
    /// `grid` lays out cells and `cell` puts a shape in one of them, for the same reason.
    async fn place_shape(&self, mut sh: Value) -> Result<Value> {
        let num = |v: &Value, k: &str| v[k].as_f64();
        if sh["k"] == "grid" {
            let (rows, cols) = (num(&sh, "rows").unwrap_or(3.0).clamp(1.0, 40.0), num(&sh, "cols").unwrap_or(3.0).clamp(1.0, 40.0));
            let (sw, sh_) = self.desk.as_ref().map_or((1280.0, 800.0), |d| (d.size.0 as f64, d.size.1 as f64));
            let side = ((sh_ * 0.6) / rows).min((sw * 0.8) / cols);
            let (w, h) = (num(&sh, "w").unwrap_or(side * cols), num(&sh, "h").unwrap_or(side * rows));
            let (x, y) = (num(&sh, "x").unwrap_or((sw - w) / 2.0), num(&sh, "y").unwrap_or((sh_ - h) / 2.0));
            let (cw, ch) = (w / cols, h / rows);
            *self.grid.lock().unwrap() = Some([x, y, cw, ch]);
            let mut d = String::new();
            // Inner lines only, as the board is drawn by hand; `frame` closes it.
            let edge = if sh["frame"] == true { 0 } else { 1 };
            for i in edge..=(cols as i32 - edge) {
                d += &format!("M{0:.0} {1:.0}L{0:.0} {2:.0}", x + cw * i as f64, y, y + h);
            }
            for i in edge..=(rows as i32 - edge) {
                d += &format!("M{0:.0} {1:.0}L{2:.0} {1:.0}", x, y + ch * i as f64, x + w);
            }
            return Ok(json!({"k": "path", "d": d, "color": sh["color"], "width": num(&sh, "width").unwrap_or(5.0)}));
        }
        if let Some(c) = sh["cell"].as_array() {
            let at = |i: usize| c.get(i).and_then(Value::as_f64).unwrap_or(1.0) - 1.0;
            let [x, y, cw, ch] = self.grid.lock().unwrap().ok_or_else(|| anyhow!("draw a grid first"))?;
            let (cx, cy, r) = (x + cw * (at(1) + 0.5), y + ch * (at(0) + 0.5), cw.min(ch) * 0.3);
            let o = sh.as_object_mut().unwrap();
            o.remove("cell");
            match o.get("k").and_then(Value::as_str).unwrap_or("circle") {
                "x" => {
                    o.insert("k".into(), json!("path"));
                    o.insert("d".into(), json!(format!("M{:.0} {:.0}L{:.0} {:.0}M{:.0} {:.0}L{:.0} {:.0}", cx - r, cy - r, cx + r, cy + r, cx + r, cy - r, cx - r, cy + r)));
                }
                "text" => {
                    let n = o.get("text").and_then(Value::as_str).unwrap_or_default().chars().count().max(1) as f64;
                    let size = o.get("size").and_then(Value::as_f64).unwrap_or((ch * 0.5).min(cw * 1.5 / n));
                    for (k, v) in [("size", size), ("x", cx - n * size * 0.28), ("y", cy - size * 0.6)] {
                        o.insert(k.into(), json!(v.round()));
                    }
                }
                "highlight" | "rect" => {
                    for (k, v) in [("x", cx - cw / 2.0 + 3.0), ("y", cy - ch / 2.0 + 3.0), ("w", cw - 6.0), ("h", ch - 6.0)] {
                        o.insert(k.into(), json!(v.round()));
                    }
                }
                _ => {
                    for (k, v) in [("x", cx), ("y", cy), ("r", r)] {
                        o.insert(k.into(), json!(v.round()));
                    }
                }
            }
            o.entry("width").or_insert(json!(6));
            return Ok(sh);
        }
        let q = match &sh["around"] {
            Value::String(x) => x.clone(),
            Value::Number(n) => n.to_string(),
            _ => return Ok(sh),
        };
        let (_, _, b) = self.peek(&q).await.ok_or_else(|| anyhow!("no \"{q}\" on screen to draw around"))?;
        let pad = 6.0;
        let o = sh.as_object_mut().unwrap();
        o.remove("around");
        match o.get("k").and_then(Value::as_str).unwrap_or("rect") {
            "circle" => {
                o.insert("x".into(), json!(b[0] + b[2] / 2.0));
                o.insert("y".into(), json!(b[1] + b[3] / 2.0));
                o.insert("r".into(), json!((b[2].max(b[3]) / 2.0 + pad).round()));
            }
            "arrow" => {
                let (cx, cy) = (b[0] + b[2] / 2.0, b[1] + b[3] / 2.0);
                let below = cy < 400.0;
                o.insert("x2".into(), json!(cx));
                o.insert("y2".into(), json!(if below { b[1] + b[3] + pad } else { b[1] - pad }));
                o.insert("x1".into(), json!(cx + 70.0));
                o.insert("y1".into(), json!(if below { cy + 110.0 } else { cy - 110.0 }));
            }
            "text" | "step" => {
                o.insert("x".into(), json!(b[0] + b[2] + 10.0));
                o.insert("y".into(), json!(b[1] + b[3] / 2.0));
            }
            _ => {
                o.entry("k").or_insert(json!("rect"));
                for (k, v) in [("x", b[0] - pad), ("y", b[1] - pad), ("w", b[2] + 2.0 * pad), ("h", b[3] + 2.0 * pad)] {
                    o.insert(k.into(), json!(v));
                }
            }
        }
        Ok(sh)
    }

    /// Saves the screen, full size, where GNOME keeps its own screenshots.
    async fn save_shot(&self) -> Result<String> {
        let (_, jpeg) = self.grab(None, f64::MAX, 92).await?;
        let pictures = std::env::var_os("XDG_PICTURES_DIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("Pictures"));
        let dir = pictures.join("Screenshots");
        std::fs::create_dir_all(&dir)?;
        // SAFETY: both pointers are valid for the call; localtime_r fills `t`.
        let t = unsafe {
            let (now, mut t) = (libc::time(std::ptr::null_mut()), std::mem::zeroed::<libc::tm>());
            libc::localtime_r(&now, &mut t);
            t
        };
        let name = format!("Screenshot {}-{:02}-{:02} {:02}-{:02}-{:02}.jpg", t.tm_year + 1900, t.tm_mon + 1, t.tm_mday, t.tm_hour, t.tm_min, t.tm_sec);
        std::fs::write(dir.join(&name), jpeg)?;
        self.say("Saved to Pictures/Screenshots", "done", &Value::Null);
        Ok(format!("saved Pictures/Screenshots/{name}"))
    }

    pub async fn screenshot(&self, area: Option<[i32; 4]>) -> Result<(String, Vec<u8>)> {
        self.grab(area, 1280.0, 70).await
    }

    async fn grab(&self, area: Option<[i32; 4]>, widest: f64, quality: u8) -> Result<(String, Vec<u8>)> {
        if let Some(d) = &self.desk
            && let Ok(f) = d.frames().await
        {
            let mut px = vec![];
            let (w, h, _) = f.latest(&mut px);
            let [x, y, aw, ah] = area.unwrap_or([0, 0, w as i32, h as i32]);
            let (x, y) = (x.clamp(0, w as i32 - 1) as usize, y.clamp(0, h as i32 - 1) as usize);
            let (aw, ah) = ((aw.max(1) as usize).min(w - x), (ah.max(1) as usize).min(h - y));
            // Whole pixels are skipped rather than blended: text stays readable and it costs a millisecond.
            let step = (aw as f64 / widest).max(1.0);
            let (ow, oh) = ((aw as f64 / step) as usize, (ah as f64 / step) as usize);
            let mut rgb = Vec::with_capacity(ow * oh * 3);
            for j in 0..oh {
                let r = (y + (j as f64 * step) as usize) * w * 4;
                for i in 0..ow {
                    let k = r + (x + (i as f64 * step) as usize) * 4;
                    rgb.extend_from_slice(&[px[k + 2], px[k + 1], px[k]]);
                }
            }
            let mut out = vec![];
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality).encode(&rgb, ow as u32, oh as u32, image::ExtendedColorType::Rgb8)?;
            if widest < f64::MAX {
                *self.shot.lock().unwrap() = (x as f64, y as f64, step);
            }
            let scale = if step > 1.0 { format!("; 1 image pixel = {step:.2} screen pixels, so give a place in it as `i640,400` and it is worked out for you") } else if (x, y) != (0, 0) { "; a place in it is `i640,400`".into() } else { String::new() };
            return Ok((format!("screen area x={x} y={y} w={aw} h={ah}{scale}"), out));
        }
        let b = self.browser().await?;
        Ok(("the browser page".into(), b.screenshot().await?))
    }

    /// Runs a shell command.
    pub async fn run(self: &Arc<Self>, cmd: &str) -> Result<String> {
        self.confirm("Run a command".into(), cmd).await?;
        let epoch = self.epoch.load(Ordering::SeqCst);
        let stop = self.stopped.notified();
        tokio::pin!(stop);
        stop.as_mut().enable();
        // Tests keep commands out of the real home folder.
        let home = std::env::var_os("DIVE_RUN_HOME").or(std::env::var_os("HOME")).unwrap_or_else(|| "/".into());
        let patience = std::env::var("DIVE_RUN_WAIT").ok().and_then(|s| s.parse().ok()).unwrap_or(60);
        let mut sh = tokio::process::Command::new("sh");
        let mut child = sh
            .args(["-c", &format!("exec 2>&1\n{cmd}")])
            .env_remove("CHROME_DESKTOP")
            .env("HOME", &home)
            .current_dir(&home)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .process_group(0)
            .spawn()?;
        let mut group = Group(self.clone(), child.id().map_or(0, |p| p as i32), true);
        self.commands.lock().unwrap().insert(group.1);
        let mut pipe = child.stdout.take().unwrap();
        let text: Arc<Mutex<Vec<u8>>> = Default::default();
        let into = text.clone();
        let mut reader = tokio::spawn(async move {
            use tokio::io::AsyncReadExt;
            let mut b = [0; 8192];
            while let Ok(n @ 1..) = pipe.read(&mut b).await {
                let mut t = into.lock().unwrap();
                if t.len() < 1 << 20 {
                    t.extend(&b[..n]);
                }
            }
        });
        let status = tokio::select! {
            r = child.wait() => {
                group.2 = false;
                r?
            }
            _ = stop => bail!("stopped by the user"),
            _ = tokio::time::sleep(Duration::from_secs(patience)) => {
                // What it has found so far is worth something, and so is what it still finds.
                let file = crate::paths::runtime().join(format!("run-{}.txt", group.1));
                let (so_far, to, id) = (cut(&text.lock().unwrap(), 3000), file.clone(), group.1);
                tokio::spawn(async move {
                    let mut group = group;
                    loop {
                        let over = tokio::time::timeout(Duration::from_millis(500), child.wait()).await;
                        let mut all = text.lock().unwrap().clone();
                        if let Ok(r) = &over {
                            group.2 = false;
                            all.extend(format!("\nexit {}\n", r.as_ref().ok().and_then(|s| s.code()).unwrap_or(-1)).bytes());
                        }
                        if std::fs::write(&to, all).is_err() || over.is_ok() {
                            break;
                        }
                    }
                });
                bail!("the command is still running after {patience} s, as process group {id}; its output goes on in {}. So far:\n{so_far}", file.display());
            }
        };
        if self.epoch.load(Ordering::SeqCst) != epoch {
            bail!("stopped by the user");
        }
        // Something left running in the background may keep the output open.
        let _ = tokio::time::timeout(Duration::from_millis(200), &mut reader).await;
        let t = cut(&text.lock().unwrap(), 6000);
        Ok(format!("exit {}\n{t}", status.code().unwrap_or(-1)))
    }

    /// The play area for a reflex: the page's own area in the browser, else the whole screen.
    pub async fn play_area(&self) -> Option<[i32; 4]> {
        if self.here().await != Place::Web {
            return None;
        }
        let v = self.browser_ready()?.eval("(()=>{const c=[...document.querySelectorAll('canvas')].sort((a,b)=>b.clientWidth*b.clientHeight-a.clientWidth*a.clientHeight)[0];const o=__dive.origin();const r=c&&c.clientWidth>200?c.getBoundingClientRect():{x:0,y:0,width:innerWidth,height:innerHeight};return [r.x+o[0],r.y+o[1],r.width,r.height]})()").await.ok()?;
        let g = |i: usize| v[i].as_f64().map(|f| f.round() as i32);
        Some([g(0)?, g(1)?, g(2)?, g(3)?])
    }

    pub async fn reflex(&self, code: &str, area: Option<[i32; 4]>, seconds: f32) -> Result<String> {
        self.confirm("Let a program use the mouse and keyboard".into(), &format!("up to {seconds} s")).await?;
        let epoch = self.epoch.load(Ordering::SeqCst);
        let d = self.desk.clone().ok_or_else(|| anyhow!("reflexes need the desktop"))?;
        let area = match area {
            Some(a) => Some(a),
            None => self.play_area().await,
        };
        if self.here().await == Place::Web && let Some(b) = self.browser_ready() {
            // Keys must reach the page, not the address bar.
            b.focus_page().await?;
        }
        let _h = self.hands.lock().await;
        let r = reflex::run(d, code.into(), area, seconds.clamp(1.0, 600.0), (self.epoch.clone(), epoch)).await?;
        Ok(serde_json::to_string(&r)?)
    }
}

/// Installed desktop apps, by their .desktop files.
pub mod apps {
    use super::*;
    use std::path::PathBuf;

    fn dirs() -> Vec<PathBuf> {
        let mut d = vec![paths::data().parent().unwrap().join("applications")];
        let sys = std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
        d.extend(sys.split(':').map(|p| PathBuf::from(p).join("applications")));
        d.push("/var/lib/flatpak/exports/share/applications".into());
        d
    }

    fn list() -> &'static Vec<(String, PathBuf, String)> {
        static L: std::sync::OnceLock<Vec<(String, PathBuf, String)>> = std::sync::OnceLock::new();
        L.get_or_init(|| {
            let mut out: Vec<(String, PathBuf, String)> = vec![];
            for f in dirs().iter().filter_map(|d| std::fs::read_dir(d).ok()).flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "desktop")) {
                let Ok(t) = std::fs::read_to_string(&f) else { continue };
                let t = t.split("\n[Desktop Action").next().unwrap_or(&t);
                let get = |k: &str| t.lines().find_map(|l| l.strip_prefix(k)).unwrap_or("").to_string();
                if get("NoDisplay=") == "true" || get("Hidden=") == "true" {
                    continue;
                }
                out.push((get("Name="), f, get("GenericName=")));
            }
            out
        })
    }

    pub fn find(q: &str) -> Option<(String, PathBuf)> {
        let q = matching::norm(q);
        let q = q.strip_suffix(" app").unwrap_or(&q).trim_start_matches("the ");
        list()
            .iter()
            .map(|(n, f, g)| (matching::score(q, n, "").max(if !g.is_empty() && matching::norm(g) == q { 85.0 } else { 0.0 }), n, f))
            .filter(|x| x.0 >= 70.0)
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|x| (x.1.clone(), x.2.clone()))
    }

    /// How to start an app built on Chromium so that it can be read: without being told to, it stays blank to us.
    fn chromium(file: &PathBuf) -> Option<(String, Vec<String>)> {
        let t = std::fs::read_to_string(file).ok()?;
        let exec = t.lines().find_map(|l| l.strip_prefix("Exec="))?;
        // Quotes, variables and wrappers are left to `gio`.
        if exec.contains(['"', '\'', '\\', '$', '=']) {
            return None;
        }
        let mut words = exec.split_whitespace().filter(|w| !w.starts_with('%') && !w.starts_with("@@")).map(str::to_string);
        let exe = words.next()?;
        let path = if exe.starts_with('/') { PathBuf::from(&exe) } else { std::env::split_paths(&std::env::var_os("PATH")?).map(|d| d.join(&exe)).find(|p| p.exists())? };
        let real = std::fs::canonicalize(path).ok()?;
        let near = real.ancestors().skip(1).take(2).any(|d| d.join("chrome_100_percent.pak").exists() || d.join("resources/app.asar").exists());
        near.then(|| (exe, words.chain(["--force-renderer-accessibility".into()]).collect()))
    }

    pub async fn launch(file: &PathBuf, bus: Option<&zbus::Connection>) -> Result<()> {
        // `gio launch` exits before a D-Bus activated app has been asked to open, so ask it directly.
        if let Some(bus) = bus
            && std::fs::read_to_string(file).is_ok_and(|t| t.lines().any(|l| l == "DBusActivatable=true"))
            && let Some(id) = file.file_stem().and_then(|s| s.to_str())
        {
            let path = format!("/{}", id.replace('.', "/").replace('-', "_"));
            let none = std::collections::HashMap::<&str, zbus::zvariant::Value>::new();
            let body = (none,);
            let r = bus.call_method(Some(id), path.as_str(), Some("org.freedesktop.Application"), "Activate", &body);
            if let Ok(Ok(_)) = tokio::time::timeout(std::time::Duration::from_secs(5), r).await {
                return Ok(());
            }
        }
        let (mut cmd, args) = match chromium(file) {
            Some((exe, args)) => (std::process::Command::new(exe), args),
            None => (std::process::Command::new("gio"), vec!["launch".into(), file.to_string_lossy().into_owned()]),
        };
        cmd.env_remove("CHROME_DESKTOP")
            .args(args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()?;
        Ok(())
    }
}
