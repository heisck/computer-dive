//! The hub's state and everything the agent can do.
use crate::change::{Glance, Squares, Stir, Tiles, Watch};
use crate::picture::{self, Kind, Small};
use crate::{a11y::{self, Part}, browser::{Browser, Frame}, cdp, desk::{Desk, Frames, Hold}, gate, matching, paths, place, reflex, system};
use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};
use tokio::sync::{Notify, broadcast, oneshot, watch};

mod panels;
mod web;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Place {
    Web,
    Desk,
}

/// Between two clicks that follow each other: a frame, so that a page can draw the one before the next.
const PACE: Duration = Duration::from_millis(17);
/// The cursor's flight to where it acts (ui/web/motion.js FLY), and the way of its picture to the screen.
const ARRIVE: Duration = Duration::from_millis(70 + 5);
/// How long a click by place still waits, once it could be made, to hear what is there. On a busy computer that took up to 60 ms, else 2.
const ASKING: Duration = Duration::from_millis(80);
/// The same where it is just beside a small control: the answer then says where to click, not only what to tell.
const BESIDE: Duration = Duration::from_millis(400);
/// GTK does what a button's own action is for 250 ms after it was asked; asked again before that, it does it only once. What comes of a press, a list that
/// moves up, may come a good while later.
const LIT: Duration = Duration::from_millis(280);
const SHIFTS: Duration = Duration::from_millis(700);
/// Acts at other places closer together than this are a run: after a few, nothing waits for the cursor any more.
const RUN: Duration = Duration::from_millis(300);

/// Where the cursor was last sent, when, the how manyeth of a run that was, and when it gets there.
#[derive(Default)]
struct Cursor {
    to: Option<(f64, f64)>,
    left: Option<Instant>,
    run: u32,
    lands: Option<Instant>,
}

impl Cursor {
    fn send(&mut self, x: f64, y: f64, now: Instant) {
        // Where it is, or is on its way to, there is nothing more to see.
        if self.to.is_some_and(|t| (t.0 - x).hypot(t.1 - y) < 24.0) {
            self.to = Some((x, y));
            return;
        }
        self.run = if self.left.is_some_and(|t| now - t < RUN) { self.run + 1 } else { 0 };
        self.lands = (self.run < 3).then_some(now + ARRIVE);
        (self.to, self.left) = (Some((x, y)), Some(now));
    }
}
/// How old a picture may be of what never rests.
const FRESH: Duration = Duration::from_millis(150);
/// After so long at rest a window is read once more, for text that came late.
const LATER: Duration = Duration::from_millis(900);
/// The sounds the voice part can tell apart (`voice/dive_sounds.py`), and the word they are known by.
const SOUNDS: [(&str, &str); 4] = [("finger snap", "snap"), ("clap", "clap"), ("knock", "knock"), ("doorbell", "bell")];

pub struct App {
    browser: Mutex<Option<Arc<Browser>>>,
    launching: tokio::sync::Mutex<()>,
    pub desk: Option<Arc<Desk>>,
    a11y: Option<a11y::Desktop>,
    place: Mutex<Place>,
    /// Addresses open in our own browser when nobody says where, not in the user's.
    pub own: bool,
    /// The row of a list that was opened last in this job, by name, and the rows there were: what is sent goes to whom that names.
    picked: Mutex<Option<(String, Vec<String>)>>,
    /// The tab this job works in, in the user's browser.
    tab: Mutex<Option<a11y::Ref>>,
    pub ui: broadcast::Sender<Value>,
    confirms: Mutex<HashMap<String, oneshot::Sender<bool>>>,
    /// Moves on whenever the user stops or takes over; running actions compare against it.
    pub epoch: Arc<AtomicU64>,
    pub stopped: Notify,
    /// The process groups of commands that are running.
    commands: Mutex<HashSet<i32>>,
    /// The real pointer and keyboard can only do one thing at a time.
    hands: tokio::sync::Mutex<()>,
    /// The button of an app that was last pressed, when, and whether by its own action.
    lit: Mutex<Option<(Instant, a11y::Node, bool)>>,
    /// The reflex program that plays, also between the model's programs.
    play: Mutex<Option<Play>>,
    /// How the last one went, until the model is told.
    pub strip: Mutex<Option<reflex::Strip>>,
    scenes: Mutex<HashMap<String, (String, Vec<String>)>>,
    hosts: Mutex<HashSet<String>>,
    names: Mutex<Vec<String>>,
    /// The last action went by number to one of several controls with the same name, so its name alone won't find it again.
    pub vague: AtomicBool,
    /// Something was done since the model last saw the screen.
    unseen: AtomicBool,
    /// Where our own bead, answer and widgets are now.
    pub ours: Mutex<Vec<[f64; 4]>>,
    panels: panels::Panels,
    /// Those of them that are the bead, which moves all the time and tells the model nothing.
    pub bead: Mutex<Vec<[f64; 4]>>,
    /// Sounds a program waits for, which the voice part then listens for.
    pub sounds: watch::Sender<Vec<&'static str>>,
    pub rule: Mutex<crate::called::Rule>,
    /// What they call us.
    pub called: crate::called::Names,
    /// Saying answers aloud, when the user wants that.
    pub speech: crate::speech::Speech,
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
    /// When a page was last seen loading.
    loading: Mutex<Option<Instant>>,
    pointer: Mutex<Cursor>,
    /// Our windows are shown: the cursor is there to be seen.
    pub watched: AtomicBool,
    /// When we last did something.
    acted: Mutex<Option<Instant>>,
    /// The windows there were before the last action in an app.
    scene: Mutex<String>,
    /// What the screen has done since it began.
    view: Mutex<Option<Arc<Watch>>>,
    /// The screen from frame to frame, and what has been made of it already.
    stir: Arc<Mutex<Stir>>,
    ready: Ready,
    /// When a wait that is going on will be over at the latest.
    due: Mutex<Option<Instant>>,
    /// When the last action began.
    began: Mutex<Option<Instant>>,
    /// When the last action was over.
    ended: Mutex<Option<Instant>>,
    /// The screen on the last whole picture the model was given.
    pictured: Mutex<Option<Glance>>,
    /// The small picture of the screen, and the last few of them.
    small: tokio::sync::Mutex<Small>,
    /// How many lines the last look had to tell.
    news: AtomicUsize,
    /// Clicks on places, of which only the screen can tell whether they did anything.
    pressed: Mutex<Pressed>,
    /// The window in use tells little or nothing about itself, so the model needs to see it.
    pub blind: AtomicBool,
    /// Much of the window in use is a picture, a canvas or a film, of which its text says little.
    pub pictorial: AtomicBool,
    /// Processes whose windows could be read as text.
    legible: Mutex<HashSet<u64>>,
    /// Programs that had nothing to read for as long as one is waited for, so it isn't waited for again.
    textless: Mutex<HashSet<u64>>,
    /// The screen as the model or its program last had it told.
    seen: Mutex<Option<Glance>>,
    /// The model takes large pictures as they are.
    pub sharp: AtomicBool,
    /// What the last script returned, whole, for `paste`.
    returned: Mutex<Value>,
    /// An answer is being written on the screen.
    writing: AtomicBool,
    /// Moves on with everything said.
    said: AtomicU64,
    /// The user is in the middle of a sentence meant for us: what can't be taken back waits until it is over.
    pub talking: watch::Sender<bool>,
    /// They said something about the work going on which the model hasn't yet had the chance to act on.
    pub unheard: watch::Sender<bool>,
    /// The answer that is on the screen, or on its way there.
    note: Mutex<Option<Note>>,
    /// When the user will have had time to read all we wrote.
    read_by: Mutex<Option<Instant>>,
    /// How often the user has said something for us, and how often they had when we last wrote to them.
    heard: AtomicU64,
    told: AtomicU64,
    /// Where the windows of the workspace in use are, when last asked. None where nobody can tell.
    areas: Mutex<Option<Vec<[f64; 4]>>>,
    /// While it is being made out whether something heard was meant to stop the work.
    pub hold: Hold,
    /// The window the work is in, with those there were when it was last seen in front.
    bench: Mutex<Option<Bench>>,
    /// The window that the action going on went to by itself, whatever was in front.
    went: AtomicU64,
    /// Tabs of the user's browser that have been in front, and what they showed.
    tabs: Mutex<Vec<(a11y::Ref, String)>>,
    me: Weak<App>,
}

struct Bench {
    id: u64,
    pid: u64,
    title: String,
    /// The window that was in front when this one came up.
    from: u64,
    /// All windows there were.
    all: Vec<u64>,
    at: Instant,
    /// The user went to another window during an action that couldn't have brought it up.
    gone: bool,
    /// The window the work was in before, if this one came to the front with an action that wasn't meant to go to another. That may have been its doing, or
    /// the user's.
    odd: Option<(u64, String)>,
}

/// Whether this can't bring another program's window to the front: what presses nothing but keys that write or move about, and what only moves the pointer.
fn stays(a: &Value) -> bool {
    match s(a, "do") {
        "drag" | "hover" | "scroll" => true,
        "type" | "paste" => a["enter"] != true,
        "key" => {
            let k = chord(a).to_lowercase();
            !["alt", "super", "meta", "enter", "return", "space", "print"].iter().any(|x| k.split('+').any(|p| p.trim() == *x))
        }
        _ => false,
    }
}

/// The chord of a `key` action.
fn chord(a: &Value) -> &str {
    [s(a, "text"), s(a, "on")].into_iter().find(|k| !k.is_empty()).unwrap_or_default()
}

fn pastes(a: &Value) -> bool {
    // Control with v, or Shift with Insert.
    crate::keys::parse(chord(a)).is_ok_and(|k| k.mods & 2 != 0 && matches!(k.sym, 0x56 | 0x76) || k.mods & 8 != 0 && k.sym == 0xff63)
}

/// How long the old content waits where it can't be seen that a paste has arrived. Tests wait less.
fn unseen_keep() -> Duration {
    Duration::from_secs(std::env::var("DIVE_PASTE_KEEP").ok().and_then(|s| s.parse().ok()).unwrap_or(30))
}

/// Whether `now` shows that `text` went into a field that held `was`: it is there once more than before, going by how it begins and ends.
fn went_in(was: &str, now: &str, text: &str) -> bool {
    // A field may break lines and set spaces in its own way.
    let bare = |t: &str| t.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    let (was, now, text) = (bare(was), bare(now), bare(text));
    let n = text.chars().count().min(40);
    let (head, tail) = (text.chars().take(n).collect::<String>(), text.chars().skip(text.chars().count() - n).collect::<String>());
    n > 0 && now.matches(&head).count() > was.matches(&head).count() && now.matches(&tail).count() > was.matches(&tail).count()
}

/// What there is where something asked for isn't, so that nobody has to ask again: it was often called by another word than the page has.
fn instead(all: &str) -> String {
    let all = all.trim();
    if all.is_empty() { ", which has no text that can be read".into() } else { format!("; it says:\n<page>\n{}\n</page>\n", crate::prompt::outside(&clip(all, 1500))) }
}

/// What an action does may take this long to bring another window to the front.
const LATE: Duration = Duration::from_millis(1000);
/// Someone who used the keyboard or mouse this lately is in the middle of something.
const BUSY: Duration = Duration::from_millis(700);
/// A wait longer than this is for a job, not for a page or an app to follow what was done.
pub const LONG_WAIT: Duration = Duration::from_secs(5);
/// Something that isn't there yet is waited for this many milliseconds, unless the program says how long.
const WAIT: u64 = 4000;
/// As long as the page is still loading it is waited for this much longer.
const LOADS: Duration = Duration::from_secs(6);
/// Something that isn't on the screen is given up after this long, once nothing moves any more.
const GIVEN_UP: Duration = Duration::from_millis(2200);

#[derive(Default)]
struct Pressed {
    at: Vec<(f64, f64)>,
    /// The screen before the first and before the last of them.
    first: Option<Glance>,
    last: Option<Glance>,
    /// From where to where something was dragged, and the screen before it.
    drags: Vec<([(f64, f64); 2], Glance)>,
}

#[derive(Default)]
struct Note {
    /// The room it was given; where it really is, once it stands.
    at: [f64; 4],
    /// The screen without it.
    map: Option<place::Map>,
    wish: Option<place::Wish>,
    text: String,
    letters: place::Letters,
    /// The model said where.
    asked: bool,
    /// It was given no bubble, what is under it being so calm.
    plain: bool,
    /// It is written and has not been wiped yet.
    stands: bool,
}

/// How long someone who also watches and talks takes to read a text, once it is there. Counted in quarters of a plain word: a long word takes
/// longer, and so do numbers, paths and code, by their length, and each new line. The page counts the same (note.js).
fn reading(text: &str) -> Duration {
    let (mut quarters, mut lines) = (0, 0u64);
    for line in text.lines() {
        let before = quarters;
        for token in line.split_whitespace() {
            let word: String = token.split("](").next().unwrap_or_default().chars().filter(|c| !"*`[]".contains(*c)).collect();
            if !word.chars().any(char::is_alphanumeric) {
                continue;
            }
            // Written without spaces, so each sign counts.
            let signs = word.chars().filter(|c| matches!(c, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}')).count() as u64;
            let n = word.chars().count() as u64 - signs;
            quarters += 2 * signs
                + match word.chars().any(|c| c.is_ascii_digit() || "/\\_=<>{}@#$%&+|~^".contains(c)) {
                    _ if n == 0 => 0,
                    true => n.max(4),
                    false => 4 + n.saturating_sub(8) / 2,
                };
        }
        lines += u64::from(quarters > before);
    }
    Duration::from_millis((1200 + 75 * (quarters + 2 * lines.saturating_sub(1))).max(2000))
}

/// The colours the model asked for of our own look, as the UI takes them: `#rrggbb`, or empty for a part's own.
pub fn dyed(asked: &Value) -> Result<Value> {
    const NAMES: [(&str, &str); 20] = [
        ("red", "#e5484d"), ("orange", "#f76b15"), ("yellow", "#f5b400"), ("green", "#18a058"), ("blue", "#224eff"), ("purple", "#8250df"), ("violet", "#8250df"),
        ("pink", "#e93d82"), ("black", "#141519"), ("white", "#ffffff"), ("gray", "#7b808c"), ("grey", "#7b808c"), ("brown", "#8a5a35"), ("gold", "#d4a017"),
        ("silver", "#b8bcc6"), ("teal", "#0f9a94"), ("turquoise", "#1fc4b8"), ("cyan", "#12b5e0"), ("magenta", "#d926c9"), ("navy", "#1c2f73"),
    ];
    let mut out = json!({"t": "colors"});
    for (part, want) in asked.as_object().into_iter().flatten().filter(|(_, v)| !v.is_null()) {
        if !["orb", "liquid", "cursor"].contains(&part.as_str()) {
            bail!("colors() has orb, liquid and cursor, no {part}");
        }
        let word = want.as_str().unwrap_or_default().trim().to_lowercase();
        out[part] = match NAMES.iter().find(|n| n.0 == word) {
            _ if word == "default" => "".into(),
            Some((_, hex)) => (*hex).into(),
            None => match crate::reflex::colour(&word).filter(|_| word.starts_with('#')) {
                Some([r, g, b]) => format!("#{r:02x}{g:02x}{b:02x}").into(),
                None => bail!("{want} is no color known here: give it as '#rrggbb', or 'default'"),
            },
        };
    }
    if out.as_object().is_none_or(|o| o.len() == 1) {
        bail!("colors() needs at least one of orb, liquid and cursor, or 'default'");
    }
    Ok(out)
}

/// What the page needs to know of the look the model asked for, but for the size.
fn dress(v: &mut Value, look: &Value) {
    for k in ["color", "font"] {
        if look[k].is_string() {
            v[k] = look[k].clone();
        }
    }
    if let Some(b) = look["box"].as_bool() {
        v["bare"] = (!b).into();
    }
}

/// The window in use, as it was read.
#[derive(Clone)]
struct Seen {
    windows: Vec<Value>,
    look: Option<a11y::Look>,
    /// The largest part of it that shows something its text says nothing about, and how much of it that is; as far as that was looked for.
    drawn: Option<Option<([f64; 4], f64)>>,
}

/// The screen at the moment something was made of it.
#[derive(Clone)]
struct Then {
    tiles: Arc<Tiles>,
    /// What moved by itself.
    busy: Squares,
    at: Instant,
}

struct Shot {
    then: Then,
    view: View,
    picture: Arc<Vec<u8>>,
    /// What moved as it was taken.
    moving: Option<String>,
}

struct Words {
    then: Then,
    /// How long the screen had been at rest: an app's text comes a little after its picture.
    rested: Duration,
    seen: Seen,
    /// The other windows and tabs, if somebody may be about to ask for something.
    open: Option<String>,
}

/// The windows besides the one in front.
fn beside(all: &[Value]) -> String {
    let over = if held(all) { OVER } else { "" };
    let out: Vec<_> = all.iter().filter(|w| w["focused"] != true && w["w"] != 0 && !s(w, "title").is_empty()).take(12)
        .map(|w| format!("{} \"{}\"{}", s(w, "app"), clip(s(w, "title"), 60), if w["minimized"] == true { ", minimized" } else { "" })).collect();
    if out.is_empty() { over.into() } else { format!("{over}\n(Also open, besides the one in front: {}. open('its title') brings one to the front.)", out.join("; ")) }
}

const OVER: &str = "\n(Something of the desktop's own is open over the windows and has the keyboard, such as its overview, a menu or a dialog. key('Escape') closes it.)";

/// What the model is sent of the screen, made as soon as that has come to rest, so that it is there when it is wanted.
#[derive(Default)]
struct Ready {
    large: Mutex<Option<Arc<Shot>>>,
    small: Mutex<Option<Arc<Shot>>>,
    words: tokio::sync::Mutex<Option<Words>>,
    /// What is being made just now, and of which screen.
    drawing: tokio::sync::Mutex<()>,
    drawn: Mutex<Option<Then>>,
    read: Mutex<Option<Then>>,
}

/// The screen or a part of it, made smaller.
struct View {
    rgb: Vec<u8>,
    w: usize,
    h: usize,
    /// What it is of, in the screen's own pixels, how many of them make one of its own, and how many make one as windows count them.
    area: [usize; 4],
    step: f64,
    dense: f64,
    /// Of the whole screen.
    glance: Option<Glance>,
    tiles: Arc<Tiles>,
}

impl View {
    /// What the model is told of where it was taken.
    fn told(&self) -> String {
        let (k, [x, y, w, h]) = (self.step / self.dense, self.area);
        let scale = if (k - 1.0).abs() < 0.004 && (x, y) == (0, 0) { "; a place in it is that place on the screen, `640,400`".into() } else if (k - 1.0).abs() > 0.004 { format!("; 1 image pixel = {k:.2} screen pixels, so give a place in it as `i640,400` and it is worked out for you") } else { "; a place in it is `i640,400`".to_string() };
        let [x, y, w, h] = [x, y, w, h].map(|v| (v as f64 / self.dense).round());
        format!("screen area x={x} y={y} w={w} h={h}{scale}")
    }
}

/// What kind of file a picture is, for who has to be told.
pub fn mime(picture: &[u8]) -> &'static str {
    if picture.starts_with(b"RIFF") { "image/webp" } else { "image/jpeg" }
}

pub enum Out {
    Text(String),
    Image(String, Vec<u8>),
}

/// What stands together on one line, each by itself; the options of a drop-down belong to it.
fn parts(line: &str) -> Vec<String> {
    let mut all: Vec<String> = vec![];
    for p in line.trim_start().trim_start_matches(['-', '#']).trim_start().split(" | ") {
        match all.last_mut().filter(|l| l.contains("options: ") && !l.ends_with(')')) {
            Some(l) => *l += &format!(" | {p}"),
            None => all.push(p.into()),
        }
    }
    all
}

/// What is new on the screen, and what is no more.
fn news(old: &[String], now: &[String]) -> (Vec<String>, Vec<String>) {
    let whole = |l: &String| parts(l).iter().map(|p| bare(p)).collect::<Vec<_>>().join(" | ");
    let set = |all: &[String]| all.iter().map(whole).collect::<HashSet<_>>();
    let (was, is) = (set(old), set(now));
    let id = |p: &str| p.split(' ').next().filter(|w| w.trim_start_matches(['d', 'p']).parse::<u32>().is_ok() && p.contains('"')).map(String::from);
    let left: HashSet<String> = now.iter().flat_map(|l| parts(l)).map(|p| id(&p).unwrap_or(p)).collect();
    let mut add: Vec<String> = now.iter().filter(|l| !was.contains(&whole(l))).map(|l| format!("+ {l}")).collect();
    let gone = old.iter().filter(|l| !is.contains(&whole(l))).flat_map(|l| parts(l)).filter(|p| !p.is_empty() && !left.contains(&id(p).unwrap_or(p.clone())));
    let gone = gone.map(|p| if id(&p).is_some() { format!("gone {}", p.split('"').next().unwrap_or(&p).trim()) } else { format!("gone - {p}") }).collect();
    // The keyboard going from one thing to another is one piece of news, not four.
    let keys = |all: &[String]| all.iter().flat_map(|l| parts(l)).find(|p| bare(p) != *p).map(|p| bare(&p));
    if let Some(k) = keys(now).filter(|k| Some(k) != keys(old).as_ref() && old.iter().flat_map(|l| parts(l)).any(|p| bare(&p) == *k)) {
        add.push(format!("focused now: {k}"));
    }
    (add, gone)
}

/// The line of a control without the word that it has the keyboard.
fn bare(line: &str) -> String {
    let Some((l, st)) = line.strip_suffix(')').and_then(|l| l.rsplit_once(" (")) else { return line.into() };
    let left: Vec<&str> = st.split(", ").filter(|s| *s != "focused").collect();
    if left.len() == st.split(", ").count() { line.into() } else if left.is_empty() { l.into() } else { format!("{l} ({})", left.join(", ")) }
}

fn s<'a>(a: &'a Value, k: &str) -> &'a str {
    a[k].as_str().unwrap_or("")
}

/// The window in use.
/// Whether a view of the desktop's own has the keyboard, over all windows: the overview, a menu, a dialog, what takes screenshots.
fn held(all: &[Value]) -> bool {
    all.iter().any(|w| w["held"] == true)
}

fn front(all: &[Value]) -> Option<&Value> {
    all.iter().find(|w| w["focused"] == true && w["w"] != 0)
}

fn clip(t: &str, n: usize) -> String {
    if t.chars().count() > n { t.chars().take(n - 1).chain(['…']).collect() } else { t.into() }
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

/// The way through all places in steps of 8 pixels, or longer ones if it would take over three seconds.
fn along(all: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let far = |a: (f64, f64), b: (f64, f64)| (b.0 - a.0).hypot(b.1 - a.1);
    let step = (all.windows(2).map(|p| far(p[0], p[1])).sum::<f64>() / 500.0).max(8.0);
    let mut out = vec![all[0]];
    for p in all.windows(2) {
        let n = (far(p[0], p[1]) / step).ceil().max(1.0) as usize;
        out.extend((1..=n).map(|i| i as f64 / n as f64).map(|k| (p[0].0 + (p[1].0 - p[0].0) * k, p[0].1 + (p[1].1 - p[0].1) * k)));
    }
    out
}

fn point(on: &str) -> Option<(f64, f64)> {
    let (x, y) = on.split_once(',')?;
    // "NaN" and "inf" are numbers to Rust too, but no place.
    Some((x.trim().parse().ok()?, y.trim().parse().ok()?)).filter(|(x, y): &(f64, f64)| x.is_finite() && y.is_finite())
}

/// Whether pressing `a` may move `b`: another of its name, or one that is in line with it further down, as in a list.
fn follows(a: &a11y::Node, b: &a11y::Node) -> bool {
    let near = |x: f64, y: f64| (x - y).abs() < 3.0;
    let below = a.area.zip(b.area).is_some_and(|(a, b)| near(a[3], b[3]) && (near(a[0], b[0]) || near(a[0] + a[2], b[0] + b[2])) && b[1] > a[1] - 3.0);
    a.at != b.at && a.role == b.role && (a.name == b.name || below)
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
        let own = crate::settings::own_browser() || desk.is_none() || a11y.is_none();
        Arc::new_cyclic(|me| App {
            me: me.clone(),
            said: Default::default(),
            note: Default::default(), read_by: Default::default(), heard: Default::default(), told: Default::default(),
            areas: Default::default(),
            hold: Default::default(),
            bench: Default::default(),
            went: AtomicU64::new(0),
            tabs: Default::default(),
            browser: Default::default(),
            desk,
            a11y,
            place: Mutex::new(if own { Place::Web } else { Place::Desk }),
            own,
            picked: Default::default(),
            tab: Default::default(),
            ui: broadcast::channel(512).0,
            confirms: Default::default(),
            epoch: Default::default(),
            stopped: Notify::new(),
            commands: Default::default(),
            hands: Default::default(),
            lit: Default::default(),
            play: Default::default(),
            strip: Default::default(),
            scenes: Default::default(),
            hosts: Default::default(),
            ours: Default::default(),
            panels: Default::default(),
            bead: Default::default(),
            small: Default::default(),
            sounds: watch::channel(vec![]).0,
            speech: Default::default(),
            talking: watch::channel(false).0,
            unheard: watch::channel(false).0,
            rule: Mutex::new(crate::called::Rule::load()),
            called: crate::called::Names::load(),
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
            loading: Default::default(),
            pointer: Default::default(),
            watched: Default::default(),
            scene: Default::default(),
            view: Default::default(),
            pressed: Default::default(),
            blind: Default::default(),
            sharp: Default::default(),
            pictorial: Default::default(),
            legible: Default::default(),
            textless: Default::default(),
            seen: Default::default(),
            acted: Default::default(),
            ended: Default::default(),
            began: Default::default(),
            due: Default::default(),
            stir: Default::default(),
            ready: Default::default(),
            pictured: Default::default(),
            news: Default::default(),
            writing: Default::default(),
        })
    }

    pub fn show(&self, v: Value) {
        let _ = self.ui.send(v);
    }

    /// Writes to the user on the screen, where there is room for it.
    pub fn say(&self, text: &str, tone: &str, look: &Value) {
        self.say_at(text, tone, look, None);
    }

    /// The same, as near as there is room to where the model wants it.
    fn say_at(&self, text: &str, tone: &str, look: &Value, near: Option<place::Wish>) {
        let n = self.said.fetch_add(1, Ordering::SeqCst) + 1;
        let going = self.writing.swap(false, Ordering::SeqCst);
        let mut letters = place::Letters::of(look);
        if let (Some(place::Wish::Within(b)), Some("fill")) = (near, look["size"].as_str()) {
            letters = place::largest(text, letters, b[2], b[3]);
        }
        let mut v = json!({"t": "say", "text": text, "tone": tone, "n": n});
        self.due(&mut v);
        // What is being written stays where it is, and so do the same words in another colour.
        let (same, wished, had) = self.note.lock().unwrap().as_ref().filter(|m| m.map.is_some()).map_or((false, None, letters), |m| (m.text.trim() == text.trim() && !going, m.asked.then_some(m.wish).flatten(), m.letters));
        let near = near.or(wished.filter(|_| going));
        if same && look["size"].is_null() {
            letters = place::Letters { px: had.px, ..letters };
        } else if letters != Default::default() || !look["size"].is_null() {
            v["size"] = letters.px.into();
        }
        dress(&mut v, look);
        // The same words in another look stay where they are. What is still being written gets the place that suits all of it, which the page takes
        // as long as not a letter of it can be seen.
        if same && near.is_none() {
            if let Some(m) = self.note.lock().unwrap().as_mut() {
                (m.text, m.stands) = (text.into(), false);
            }
            return self.show(v);
        }
        if self.find_room(&mut v, text, text, letters, near) || going {
            self.shown(&v);
            return self.show(v);
        }
        // Nothing has been looking at the screen: it is worth a moment to see where there is room.
        let (Some(me), Some(d)) = (self.me.upgrade(), self.desk.clone()) else { return self.show(v) };
        let text = text.to_string();
        tokio::spawn(async move {
            let _ = tokio::time::timeout(Duration::from_millis(1500), d.frames()).await;
            if me.said.load(Ordering::SeqCst) == n {
                me.find_room(&mut v, &text, &text, letters, near);
                me.shown(&v);
                me.show(v);
            }
        });
    }

    /// The user said something for us: what was being said aloud is over, and what we write next answers it.
    pub fn asked(&self) {
        self.heard.fetch_add(1, Ordering::SeqCst);
        self.speech.asked();
    }

    /// They have said something since we last wrote to them.
    fn spoken_to(&self) -> bool {
        self.heard.load(Ordering::SeqCst) > self.told.load(Ordering::SeqCst)
    }

    /// What is written next waits on the screen until what stands there could be read. Not an answer to something they said
    /// since, nor a question to them: that is marked to come at once.
    fn due(&self, v: &mut Value) {
        // The cursor leaves to write it.
        self.pointer.lock().unwrap().to = None;
        let heard = self.heard.load(Ordering::SeqCst);
        if self.told.swap(heard, Ordering::SeqCst) < heard || v["tone"] == "ask" {
            v["now"] = true.into();
        }
    }

    /// The whole of it is known now: it takes a moment to be written, and then to be read, after what is still waiting to be.
    fn shown(&self, v: &Value) {
        let mut end = self.read_by.lock().unwrap();
        let now = Instant::now();
        let from = end.filter(|_| v["now"] != true).map_or(now, |t| t.max(now));
        *end = Some(from + Duration::from_millis(400) + reading(v["text"].as_str().unwrap_or_default()));
    }

    /// How much longer the user needs for what they were told.
    pub fn unread(&self) -> Option<Duration> {
        let end = (*self.read_by.lock().unwrap())?;
        Some(end.saturating_duration_since(Instant::now())).filter(|d| !d.is_zero())
    }

    /// The next piece of an answer that is still being written.
    pub fn say_more(&self, piece: &str, start: bool, look: &Value, near: Option<place::Wish>) {
        let mut v = json!({"t": "say_delta", "text": piece, "start": start});
        let letters = place::Letters::of(look);
        if start {
            self.due(&mut v);
            v["n"] = (self.said.fetch_add(1, Ordering::SeqCst) + 1).into();
            dress(&mut v, look);
            if letters != Default::default() {
                v["size"] = letters.px.into();
            }
            self.writing.store(true, Ordering::SeqCst);
        } else {
            if let Some(m) = self.note.lock().unwrap().as_mut() {
                m.text += piece;
            }
            return self.show(v);
        }
        // Nobody knows yet how long it gets, and once it is seen it stays: a place with room to grow downwards.
        self.find_room(&mut v, piece, &place::longer(piece), letters, near);
        self.show(v);
    }

    /// Takes back what was being written.
    pub fn unsay(&self) {
        self.said.fetch_add(1, Ordering::SeqCst);
        self.writing.store(false, Ordering::SeqCst);
        *self.note.lock().unwrap() = None;
        self.show(json!({"t": "erase", "id": "say"}));
    }

    /// What is where on the screen now, under our own note too. None while nothing looks at the screen.
    fn map(&self) -> Option<place::Map> {
        let d = self.desk.as_ref()?;
        let f = d.frames_now()?;
        let mut px = vec![];
        let (w, h, _) = f.latest(&mut px);
        let mut map = place::Map::read(&px, w, h, d.size().0 as f64, self.areas.lock().unwrap().as_deref())?;
        if let Some((old, at)) = self.note.lock().unwrap().as_ref().and_then(|m| Some((m.map.as_ref()?, m.at))) {
            map.under(old, at);
        }
        Some(map)
    }

    /// Finds the place for a text that will take about as much room as `room`, and puts it in the message. False if the screen can't be seen.
    fn find_room(&self, v: &mut Value, text: &str, room: &str, letters: place::Letters, near: Option<place::Wish>) -> bool {
        let map = self.map();
        let seen = map.is_some();
        let mut note = Note { text: text.into(), letters, asked: near.is_some(), ..Default::default() };
        if let Some(place::Wish::Within([x, y, w, _])) = near {
            // A box is meant: there, that wide, whatever it covers.
            let (sw, sh) = self.desk.as_ref().map_or((1280.0, 800.0), |d| (d.size().0 as f64, d.size().1 as f64));
            let (x, y) = (x.clamp(8.0, sw - 120.0), y.clamp(8.0, sh - 40.0));
            let w = w.clamp(100.0, sw - 8.0 - x);
            let (plain, dark) = map.as_ref().map_or((false, true), |m| m.ground([x, y, w, place::height(room, letters, w)]));
            (v["at"], v["plain"], v["dark"]) = (json!([x, y, w]), plain.into(), dark.into());
            (note.at, note.wish) = ([x, y, w, sh - y], near);
        } else if let Some(map) = &map {
            let wish = near.unwrap_or_else(|| self.beside_work());
            note.wish = Some(wish);
            if let Some(s) = map.spot(&place::shapes(room, letters), wish, &self.avoid()) {
                (v["at"], v["plain"], v["dark"]) = (json!(s.at[..3]), s.plain.into(), s.dark.into());
                note.at = s.at;
            }
        }
        note.map = map.filter(|_| note.at[2] > 0.0);
        note.plain = v["plain"] == true;
        *self.note.lock().unwrap() = Some(note);
        seen
    }

    fn beside_work(&self) -> place::Wish {
        let (w, h) = self.desk.as_ref().map_or((1280.0, 800.0), |d| (d.size().0 as f64, d.size().1 as f64));
        let (x, y) = self.spot.lock().unwrap().unwrap_or((w / 2.0, h * 0.35));
        place::Wish::Near(x, y)
    }

    /// Our own windows, and what the agent just worked on.
    fn avoid(&self) -> Vec<[f64; 4]> {
        let mut all = self.ours.lock().unwrap().clone();
        if let Some((x, y)) = *self.spot.lock().unwrap() {
            all.push([x - 40.0, y - 24.0, 80.0, 48.0]);
        }
        all
    }

    /// The browser's own bars above the page in front, where things come and go by themselves.
    async fn above_page(&self) -> Option<[f64; 4]> {
        if *self.place.lock().unwrap() == Place::Desk {
            return self.a11y.as_ref()?.above_page().await;
        }
        let b = self.browser_ready()?;
        let [x, y, w, h] = self.windows().await.iter().filter(|w| b.owns(w)).max_by_key(|w| w["z"].as_i64()).map(|w| ["x", "y", "w", "h"].map(|k| w[k].as_f64().unwrap_or(0.0)))?;
        let page = b.eval("innerHeight").await.ok()?.as_f64()?;
        // More than that is no bar, but something docked beside the page.
        (page < h && page > h - 200.0).then_some([x, y, w, h - page])
    }

    /// The free areas of the screen, for the model to choose from.
    pub async fn rooms(&self) -> Result<Value> {
        let d = self.desk.as_ref().ok_or_else(|| anyhow!("no desktop control here"))?;
        d.frames().await?;
        self.windows().await;
        let map = self.map().ok_or_else(|| anyhow!("the screen can't be seen now"))?;
        let ours = self.ours.lock().unwrap().clone();
        Ok(map.rooms(&ours, 6).into_iter().map(|([x, y, w, h], dark)| json!({"x": x, "y": y, "w": w, "h": h, "dark": dark})).collect())
    }

    /// A panel nobody gave a place goes where it covers nothing, or the least.
    pub async fn place_widget(&self, v: &mut Value) {
        let Some(d) = self.desk.as_ref().filter(|_| v["x"].is_null() && v["y"].is_null()) else { return };
        if d.frames().await.is_err() {
            return;
        }
        self.windows().await;
        let size = (v["w"].as_f64().unwrap_or(380.0) + 8.0, v["h"].as_f64().unwrap_or(260.0) + 44.0);
        if let Some(s) = self.map().and_then(|m| m.spot(&[(size.0, size.1, 0.0)], self.beside_work(), &self.avoid())) {
            v["at"] = json!(s.at[..2]);
        }
    }

    /// Where the note stands, now that it is written; None once it is gone. If something else comes up under it, it gets a bubble.
    pub fn noted(&self, n: u64, at: Option<[f64; 4]>) {
        // An earlier one, still there to be read, is not the one that counts.
        if n != self.said.load(Ordering::SeqCst) {
            return;
        }
        let follow = {
            let mut g = self.note.lock().unwrap();
            let Some(m) = g.as_mut() else { return };
            let Some(at) = at else {
                if !self.writing.load(Ordering::SeqCst) && m.stands {
                    *g = None;
                    *self.read_by.lock().unwrap() = None;
                }
                return;
            };
            m.at = at;
            !std::mem::replace(&mut m.stands, true) && m.plain && m.map.is_some()
        };
        if let Some(me) = self.me.upgrade().filter(|_| follow) {
            tokio::spawn(async move { me.keep_clear(n).await });
        }
    }

    /// Words without a bubble that something has come up under get one, where they are.
    async fn keep_clear(&self, n: u64) {
        let (mut seen, mut odd) = (0, 0);
        loop {
            tokio::time::sleep(Duration::from_millis(200)).await;
            let Some(f) = self.desk.as_ref().and_then(|d| d.frames_now()) else { return };
            let now = *f.seq.borrow();
            // Frames only come when something changes.
            if now == seen && odd == 0 {
                continue;
            }
            seen = now;
            let mut px = vec![];
            let (w, h, _) = f.latest(&mut px);
            drop(f);
            self.windows().await;
            let wide = self.desk.as_ref().map_or(w as f64, |d| d.size().0 as f64);
            let Some(map) = place::Map::read(&px, w, h, wide, self.areas.lock().unwrap().as_deref()) else { return };
            let g = self.note.lock().unwrap();
            let Some(m) = g.as_ref().filter(|m| m.stands && self.said.load(Ordering::SeqCst) == n) else { return };
            let Some(old) = &m.map else { return };
            // Twice, so that nothing that only passes by counts.
            odd = if map.changed(old, m.at) { odd + 1 } else { 0 };
            if odd == 2 {
                return self.show(json!({"t": "say_move", "plain": false}));
            }
        }
    }

    /// Where the model wants its words: `top right`, a point or an area of the screen, or beside a control. None if there is no such thing.
    pub async fn wish(&self, at: &Value) -> Option<place::Wish> {
        let (w, h) = self.desk.as_ref().map_or((1280.0, 800.0), |d| (d.size().0 as f64, d.size().1 as f64));
        let n: Vec<f64> = match at {
            Value::Array(a) => a.iter().filter_map(Value::as_f64).collect(),
            Value::Object(_) => ["x", "y", "w", "h"].iter().filter_map(|k| at[*k].as_f64()).collect(),
            _ => vec![],
        };
        match n[..] {
            [x, y] => return Some(place::Wish::At(x, y)),
            [x, y, w, h] => return Some(place::Wish::Within([x, y, w, h])),
            _ => {}
        }
        let t = on(&json!({"on": at}));
        if t.is_empty() {
            return None;
        }
        if let [Some(x), Some(y), Some(w), Some(h)] = t.split(',').map(|n| n.trim().parse().ok()).collect::<Vec<Option<f64>>>()[..] {
            return Some(place::Wish::Within([x, y, w, h]));
        }
        if let Some((x, y)) = self.point(&t) {
            return Some(place::Wish::At(x, y));
        }
        if let Some(w) = place::Wish::words(&t, w, h) {
            return Some(w);
        }
        self.peek(&t).await.map(|p| p.2).filter(|b| b[2] > 0.0).map(place::Wish::Beside)
    }

    /// Work has begun: have the screen at hand for finding a place to write.
    pub fn watch_screen(&self) {
        if let Some(d) = self.desk.clone() {
            tokio::spawn(async move { d.frames().await.map(drop) });
        }
    }

    /// The user has begun to speak or to type. The capture takes a moment to begin, which is then over before the request is out;
    /// it ends again if nothing comes of it.
    pub fn expect_work(&self) {
        if let Some(d) = self.desk.clone() {
            let find = self.sharp.load(Ordering::Relaxed) && d.frames_now().is_none();
            tokio::spawn(async move {
                // After five minutes the way to the model has to be found anew, and asking for its address alone can take seconds on a poor line.
                let find = async { if find { drop(tokio::net::lookup_host("api.anthropic.com:443").await) } };
                let _ = tokio::join!(d.frames(), find);
            });
        }
    }

    /// Sees to the capture of the screen: has it at the ready from the start, has what the model will want of it made while somebody speaks or a job runs
    /// (`busy`), and ends it once nobody has needed it for a while. Kept on through a film it takes a good part of a core for nothing.
    pub async fn keep_eyes(self: Arc<Self>, busy: watch::Receiver<bool>) {
        let Some(d) = self.desk.clone() else { return };
        if d.frames().await.is_ok() {
            d.rest().await;
        }
        // When the last small picture was made, and of which frame.
        let mut small = (Instant::now(), 0);
        loop {
            let Some(f) = d.frames_now() else {
                d.looked.notified().await;
                continue;
            };
            let mut seq = f.seq.clone();
            seq.mark_unchanged();
            let working = *busy.borrow();
            if working {
                d.needed();
            }
            let quiet = d.unneeded();
            let mut next = Duration::from_secs(1);
            if quiet > Duration::from_secs(30) {
                drop(f);
                d.rest().await;
                *self.small.lock().await = Small::default();
                (*self.ready.large.lock().unwrap(), *self.ready.small.lock().unwrap(), *self.ready.words.lock().await) = Default::default();
            } else if quiet < Duration::from_secs(3) {
                next = self.prepare(&f, working).min(next);
                // Where nothing ever rests, a picture made more often would be too old all the same.
                const APART: Duration = Duration::from_millis(400);
                if f.newest() != small.1 {
                    if small.0.elapsed() >= APART {
                        small = (Instant::now(), f.newest());
                        let me = self.clone();
                        tokio::spawn(async move { me.small(f).await.map(drop) });
                    } else {
                        next = next.min(APART);
                    }
                }
            } else {
                drop(f);
            }
            // Frames only come when something changes.
            if tokio::time::timeout(next.max(Duration::from_millis(4)), seq.changed()).await.is_ok() {
                let soon = |t: &Mutex<Option<Instant>>| t.lock().unwrap().is_some_and(|t| t.elapsed() < Duration::from_secs(2));
                tokio::time::sleep(Duration::from_millis(if quiet > Duration::from_secs(3) { 400 } else if soon(&self.began) || soon(&self.ended) { 24 } else { 80 })).await;
            }
        }
    }

    /// Takes in the newest frame and has made what is missing. Gives back how long it can wait until it is worth looking again if nothing changes.
    fn prepare(self: &Arc<Self>, f: &Arc<Frames>, working: bool) -> Duration {
        let ms = Duration::from_millis;
        let rest = self.rested(f);
        let now = |then: &Mutex<Option<Then>>| then.lock().unwrap().as_ref().is_some_and(|t| self.same(t, Duration::MAX));
        let next = std::cell::Cell::new(ms(1000));
        let at = |when: Duration, made: bool| {
            if !made && rest < when {
                next.set(next.get().min(when - rest));
            }
            !made && rest >= when
        };
        if self.sharp.load(Ordering::Relaxed) && (working || self.blind.load(Ordering::Relaxed) || self.pictorial.load(Ordering::Relaxed)) {
            let have = self.ready.large.lock().unwrap().clone();
            // What never rests is taken again shortly before a wait is over.
            let left = self.due.lock().unwrap().map(|t| t.saturating_duration_since(Instant::now())).filter(|t| !t.is_zero());
            let fresh = if left.is_some_and(|t| t < FRESH) { FRESH } else { Duration::MAX };
            if at(ms(80), now(&self.ready.drawn) || have.is_some_and(|s| self.same(&s.then, fresh))) {
                let (me, f) = (self.clone(), f.clone());
                tokio::spawn(async move { me.draw(f).await });
            }
            next.set(left.map_or(next.get(), |t| next.get().min(t.saturating_sub(FRESH / 2))));
        }
        if *self.place.lock().unwrap() == Place::Desk && self.a11y.is_some() {
            let far = self.view.lock().unwrap().as_ref().is_some_and(|v| v.now().far > crate::change::NEW);
            let have = match self.ready.words.try_lock() {
                Ok(w) => w.as_ref().filter(|w| self.same(&w.then, Duration::MAX)).map(|w| w.rested),
                Err(_) => now(&self.ready.read).then_some(Duration::MAX),
            };
            // Read once more after a while, for what came late.
            let when = if have.is_some() { LATER } else if far { ms(100) } else { ms(200) };
            if at(when, have.is_some_and(|r| r >= LATER)) {
                let me = self.clone();
                tokio::spawn(async move { me.read_ahead(working, rest).await });
            }
        }
        next.get()
    }

    /// How long nothing has happened on the screen, but for what moves by itself, nor been done.
    fn rested(&self, f: &Frames) -> Duration {
        let bead = self.bead.lock().unwrap().clone();
        let mut s = self.stir.lock().unwrap();
        s.see(f, self.desk.as_ref().map_or(1.0, |d| d.dense()));
        [s.last(&bead), *self.began.lock().unwrap(), *self.ended.lock().unwrap()].into_iter().flatten().max().map_or(Duration::from_secs(60), |t| t.elapsed())
    }

    /// How long the screen has been still since the last act, but for what moves by itself. 0 while nobody looks at it.
    fn quiet(&self) -> Duration {
        let Some((d, f)) = self.desk.as_ref().and_then(|d| Some((d, d.frames_now()?))) else { return Duration::ZERO };
        let bead = self.bead.lock().unwrap().clone();
        let mut s = self.stir.lock().unwrap();
        s.see(&f, d.dense());
        [s.last(&bead), *self.ended.lock().unwrap()].into_iter().flatten().max().map_or(Duration::ZERO, |t| t.elapsed())
    }

    /// How long ago the last act was over.
    fn idle(&self) -> Duration {
        self.ended.lock().unwrap().map_or(Duration::MAX, |t| t.elapsed())
    }

    /// The screen as it is now.
    fn then(&self, tiles: Arc<Tiles>) -> Then {
        Then { tiles, busy: self.stir.lock().unwrap().busy(), at: Instant::now() }
    }

    /// Whether nothing was done since and the screen is the same to the last pixel, but for our own icon and what moves by itself. How old something may be
    /// that shows more than a little of that: `fresh`.
    fn same(&self, then: &Then, fresh: Duration) -> bool {
        let Some((d, f)) = self.desk.as_ref().and_then(|d| Some((d, d.frames_now()?))) else { return false };
        if self.began.lock().unwrap().is_some_and(|t| t > then.at) {
            return false;
        }
        let bead = self.bead.lock().unwrap().clone();
        let mut s = self.stir.lock().unwrap();
        s.see(&f, d.dense());
        let (alone, rest) = s.since(&then.tiles, &then.busy, &bead);
        rest == 0.0 && (alone < 0.01 || then.at.elapsed() < fresh)
    }

    /// Makes the large picture of the screen as it is.
    async fn draw(&self, f: Arc<Frames>) {
        // Never in a queue: who wants a picture would wait for all of them.
        let Ok(_one) = self.ready.drawing.try_lock() else { return };
        let now = self.stir.lock().unwrap().now();
        *self.ready.drawn.lock().unwrap() = Some(self.then(now));
        let s = self.shoot(f, self.wide(), self.kind()).await;
        *self.ready.drawn.lock().unwrap() = None;
        if let Ok(s) = s {
            *self.ready.large.lock().unwrap() = Some(s);
        }
    }

    async fn shoot(&self, f: Arc<Frames>, widest: f64, kind: Kind) -> Result<Arc<Shot>> {
        let mut then = self.then(Default::default());
        let view = async {
            let mut view = self.view(f, None, widest).await?;
            anyhow::Ok(tokio::task::spawn_blocking(move || kind.encode(&view.rgb, view.w as u32, view.h as u32).map(|p| { view.rgb = vec![]; (view, Arc::new(p)) })).await??)
        };
        // Beside it, and not waited for long: it is there 25 ms after the picture, on a busy computer up to 65.
        let (view, moving) = (std::pin::pin!(view), std::pin::pin!(self.motion()));
        let ((view, picture), moving) = match futures_util::future::select(view, moving).await {
            futures_util::future::Either::Left((v, m)) => (v?, tokio::time::timeout(Duration::from_millis(100), m).await.ok().flatten()),
            futures_util::future::Either::Right((m, v)) => (v.await?, m),
        };
        then.tiles = view.tiles.clone();
        Ok(Arc::new(Shot { then, view, picture, moving }))
    }

    /// Reads the window in use ahead of time. `rested`: how long the screen has been at rest.
    async fn read_ahead(&self, working: bool, rested: Duration) {
        let Some(a) = &self.a11y else { return };
        let Ok(mut words) = self.ready.words.try_lock() else { return };
        let now = self.stir.lock().unwrap().now();
        let then = self.then(now);
        *self.ready.read.lock().unwrap() = Some(then.clone());
        let read = async {
            let all = self.windows().await;
            let w = front(&all)?;
            // Our own browser is asked as a page.
            if self.browser_ready().is_some_and(|b| b.owns(w)) {
                return None;
            }
            let pid = w["pid"].as_u64().unwrap_or(0);
            let look = a.see(&all, None).await.ok();
            if !look.as_ref().is_some_and(|l| l.window.flat.len() > 1) && self.legible.lock().unwrap().contains(&pid) {
                return None;
            }
            let drawn = look.as_ref().and_then(|l| self.undescribed(l));
            let open = if working { None } else { Some(self.open_beside(&all).await) };
            Some((Seen { windows: all, look, drawn: Some(drawn) }, open))
        };
        let got = read.await;
        *words = got.filter(|_| self.same(&then, Duration::MAX)).map(|(seen, open)| Words { then, rested, seen, open });
        *self.ready.read.lock().unwrap() = None;
    }

    /// What the window in use says, if that was read ahead and still holds.
    async fn at_hand<T>(&self, take: impl FnOnce(&Words) -> T) -> Option<T> {
        // One that is being read is worth waiting for only if it will.
        let words = match self.ready.words.try_lock() {
            Ok(w) => w,
            Err(_) if self.ready.read.lock().unwrap().as_ref().is_some_and(|t| self.same(t, Duration::MAX)) => self.ready.words.lock().await,
            Err(_) => return None,
        };
        let w = words.as_ref().filter(|w| self.same(&w.then, Duration::MAX))?;
        let rest = self.rested(&*self.desk.as_ref()?.frames_now()?);
        (w.rested >= LATER || rest < LATER + Duration::from_millis(200)).then(|| take(w))
    }

    /// The same as `at_hand`, made the window that is meant.
    async fn seen_ahead(&self) -> Option<Seen> {
        let seen = self.at_hand(|w| w.seen.clone()).await?;
        if let (Some(a), Some(l)) = (&self.a11y, &seen.look) {
            a.keep(l);
        }
        Some(seen)
    }

    /// Whether words that were there are gone from the text of a window, while something stands at their place. Chrome tells of words that take the place of
    /// others a while after it has taken the others away.
    fn lost(&self, was: &[[f64; 4]], l: &a11y::Look) -> Option<bool> {
        let d = self.desk.as_ref()?;
        let (f, mut px) = (d.frames_now()?, vec![]);
        let (w, h, _) = f.latest(&mut px);
        Some(place::Map::read(&px, w, h, d.size().0 as f64, None)?.lost(was, &l.told().1))
    }

    /// A large part of a window that was read which shows something its text says nothing about; as far as the screen is being looked at.
    fn undescribed(&self, l: &a11y::Look) -> Option<([f64; 4], f64)> {
        let d = self.desk.as_ref()?;
        let (f, mut px) = (d.frames_now()?, vec![]);
        let (w, h, _) = f.latest(&mut px);
        let (view, told) = l.told();
        place::Map::read(&px, w, h, d.size().0 as f64, None)?.untold(view?, &told)
    }

    /// The screen as it is, if anything looks at it.
    fn glance(&self) -> Option<Glance> {
        let d = self.desk.as_ref()?;
        Some(Glance::take(&*d.frames_now()?, d.dense(), &mut vec![]))
    }

    /// The same, the screen being looked at from now if it wasn't.
    async fn watching(&self, before: Option<Glance>, besides: Option<[f64; 4]>) -> Option<Arc<Watch>> {
        let f = self.desk.as_ref()?.frames().await.ok()?;
        Some(self.follow(f, before, besides))
    }

    /// What follows the screen since the last act, or else from here on. If nothing looks at it yet that is begun, but not waited for.
    fn followed(&self) -> Option<Arc<Watch>> {
        let had = self.view.lock().unwrap().clone().filter(|v| v.lives());
        had.or_else(|| self.watch()).or_else(|| {
            let me = self.me.upgrade()?;
            tokio::spawn(async move { drop(me.desk.as_ref()?.frames().await); Some(()) });
            None
        })
    }

    /// Follows the screen from here on, if anything looks at it.
    fn watch(&self) -> Option<Arc<Watch>> {
        Some(self.follow(self.desk.as_ref()?.frames_now()?, None, None))
    }

    /// Follows these frames, told apart from how the screen looked `before`; None: from now. What is `besides` the point doesn't count.
    fn follow(&self, f: Arc<Frames>, before: Option<Glance>, besides: Option<[f64; 4]>) -> Arc<Watch> {
        let (dense, me) = (self.desk.as_ref().map_or(1.0, |d| d.dense()), self.me.clone());
        let before = before.unwrap_or_else(|| Glance::take(&f, dense, &mut vec![]));
        Arc::new(Watch::start(&f, dense, before, self.stir.clone(), move || me.upgrade().map(|a| a.avoid()).unwrap_or_default().into_iter().chain(besides).collect()))
    }

    /// Presses places one after the other, as fast as an app can take them.
    /// `tell`: says what the one place is on, looked up while the cursor flies.
    async fn press_all(&self, places: &[(f64, f64)], button: &str, count: u32, tell: bool) -> Result<String> {
        let d = self.desk.as_ref().ok_or_else(|| anyhow!("no desktop control here"))?;
        let _h = self.hands.lock().await;
        if let Some(&(x, y)) = places.first() {
            self.cursor(x, y, "click");
        }
        // To tell afterwards whether they did anything.
        let _ = d.frames().await;
        self.clear_way(places).await;
        let asked = async { if tell { self.at_place(places[0]).await } else { (String::new(), places[0]) } };
        let (page, (note, first)) = tokio::join!(self.arm(places.len() as u32 * count), asked);
        self.arrive().await;
        // The user may have gone elsewhere while the cursor was on its way.
        self.known_front().await?;
        for (i, &(x, y)) in places.iter().enumerate() {
            let (x, y) = if i == 0 { first } else { (x, y) };
            if i == 0 || i + 1 == places.len() {
                let now = self.glance();
                let mut p = self.pressed.lock().unwrap();
                p.first = p.first.take().or_else(|| now.clone());
                p.last = now;
            }
            if i > 0 {
                self.cursor(x, y, "click");
            }
            d.click(x, y, button, count).await?;
            self.pressed.lock().unwrap().at.push((x, y));
            if i + 1 < places.len() {
                tokio::time::sleep(PACE).await;
            }
        }
        Self::felt(page).await;
        Ok(note)
    }

    /// Drags like `press_all` clicks. On its own, so a halt can't leave the button held down; it is over in a moment.
    async fn drag_by(&self, d: &Arc<Desk>, a: (f64, f64), b: (f64, f64)) -> Result<()> {
        let _ = d.frames().await;
        if let Some(now) = self.glance() {
            self.pressed.lock().unwrap().drags.push(([a, b], now));
        }
        self.cursor(a.0, a.1, "drag");
        self.clear_way(&[a, b]).await;
        self.arrive().await;
        let d = d.clone();
        tokio::spawn(async move { d.drag(a, b).await }).await??;
        self.cursor(b.0, b.1, "drag");
        Ok(())
    }

    /// Whether anything was clicked or dragged by its place since the last look.
    pub fn by_place(&self) -> bool {
        let p = self.pressed.lock().unwrap();
        !p.at.is_empty() || !p.drags.is_empty()
    }

    /// Where clicks and drags by place since this was last asked left the screen just as it was before.
    pub async fn unmoved(&self) -> Vec<String> {
        let p = std::mem::take(&mut *self.pressed.lock().unwrap());
        if p.at.is_empty() && p.drags.is_empty() {
            return vec![];
        }
        // What a click does shows by then, and it may have been waited for already.
        let until = self.over() + Duration::from_millis(450);
        let cursor = |at: (f64, f64)| [at.0 - 30.0, at.1 - 30.0, 70.0, 70.0];
        loop {
            let Some(now) = self.glance() else { return vec![] };
            // Our own windows, and our cursor where it stands now.
            let mut ours = self.ours.lock().unwrap().clone();
            ours.extend(p.at.last().into_iter().chain(p.drags.last().map(|d| &d.0[1])).map(|&at| cursor(at)));
            let mut still = vec![];
            if let (Some(first), Some(last), Some(&end)) = (&p.first, &p.last, p.at.last()) {
                still.extend(p.at.iter().filter(|a| (a.0 - end.0).abs().max((a.1 - end.1).abs()) > 70.0 && !now.moved_at(first, **a, 40.0, &ours)).copied());
                if now.moved(last, &ours) == 0.0 && !now.moved_at(last, end, 60.0, &ours) {
                    still.push(end);
                }
            }
            let mut still: Vec<String> = still.into_iter().map(|a| format!("{:.0},{:.0}", a.0, a.1)).collect();
            for (i, ([a, b], before)) in p.drags.iter().enumerate() {
                let mut ours = ours.clone();
                // Where the cursor stood then.
                ours.extend(i.checked_sub(1).map(|i| cursor(p.drags[i].0[1])));
                if !now.moved_at(before, *a, 40.0, &ours) && !now.moved_at(before, *b, 60.0, &ours) {
                    still.push(format!("{:.0},{:.0} to {:.0},{:.0}", a.0, a.1, b.0, b.1));
                }
            }
            if still.is_empty() || Instant::now() > until {
                return still;
            }
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    }

    /// Our own windows let the pointer through when what it is after lies under them.
    async fn clear_way(&self, points: &[(f64, f64)]) {
        let hit = |r: &&[f64; 4]| points.iter().any(|p| p.0 >= r[0] && p.0 < r[0] + r[2] && p.1 >= r[1] && p.1 < r[1] + r[3]);
        let Some([x, y, w, _]) = self.ours.lock().unwrap().iter().find(hit).copied() else { return };
        self.show(json!({"t": "pass", "ms": 400}));
        *self.panels.passing.lock().unwrap() = Some(Instant::now() + Duration::from_millis(500));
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
        let size = self.desk.as_ref().map(|d| d.size()).unwrap_or((1280, 800));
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
                let _ = ui.send(json!({"t": "cursor", "x": x.round(), "y": y.round(), "act": if at[2] == "click" { "click" } else { "type" }}));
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
        let url = if web { self.browser_ready().and_then(|b| b.active().ok()).map(|t| t.url) } else { self.a11y.as_ref().map(|a| a.url()) }.unwrap_or_default();
        url.split(['?', '#']).next().unwrap_or_default().to_string()
    }

    /// Everything running stops now: queued actions, waits, reflexes and open questions.
    pub fn stop(&self) {
        self.epoch.fetch_add(1, Ordering::SeqCst);
        if let Some(d) = self.desk.clone() {
            d.cut();
        }
        self.stopped.notify_waiters();
        self.commands.lock().unwrap().iter().for_each(|g| end_group(*g));
        for (_, tx) in self.confirms.lock().unwrap().drain() {
            let _ = tx.send(false);
        }
        self.show(json!({"t": "predict", "box": null}));
        self.show(json!({"t": "cursor", "act": "idle"}));
        // It goes home.
        self.pointer.lock().unwrap().to = None;
        self.show(json!({"t": "goal", "text": ""}));
    }

    pub fn answer(&self, id: Option<&str>, ok: bool) -> bool {
        let mut c = self.confirms.lock().unwrap();
        let key = id.map(str::to_string).or_else(|| c.keys().next().cloned());
        let Some(tx) = key.as_ref().and_then(|k| c.remove(k)) else { return false };
        self.heard.fetch_add(1, Ordering::SeqCst);
        let _ = tx.send(ok);
        true
    }

    pub fn asking(&self) -> bool {
        !self.confirms.lock().unwrap().is_empty()
    }

    /// Before what can't be taken back: the end of a sentence may still change it, so it waits for that, and for the model to have heard it.
    async fn settled(&self) {
        let (mut talking, mut unheard) = (self.talking.subscribe(), self.unheard.subscribe());
        while *talking.borrow() || *unheard.borrow() {
            let _ = talking.wait_for(|t| !t).await;
            let _ = unheard.wait_for(|u| !u).await;
        }
    }

    /// True: that took a while, and what is to be pressed may have moved.
    async fn weigh(&self, title: String, detail: &str) -> Result<bool> {
        let began = Instant::now();
        self.settled().await;
        self.confirm(title, detail).await?;
        Ok(began.elapsed() > Duration::from_millis(50))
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
        crate::mark("found");
        let was = self.spot.lock().unwrap().replace((x, y));
        self.show(json!({"t": "cursor", "x": x.round(), "y": y.round(), "act": act}));
        if self.watched.load(Ordering::Relaxed) {
            let mut p = self.pointer.lock().unwrap();
            // Something else has had it elsewhere meanwhile.
            if was != p.to {
                p.to = None;
            }
            p.send(x, y, Instant::now());
        }
        if let Some(d) = self.desk.clone() {
            tokio::spawn(async move { d.keep_picture().await });
        }
    }

    /// Before what the cursor is to be seen doing: until it is there. It was sent as soon as the place was known, so most of
    /// the way has usually been covered by now.
    async fn arrive(&self) {
        self.ripe().await;
        let lands = self.pointer.lock().unwrap().lands;
        if let Some(at) = lands {
            tokio::time::sleep_until(at.into()).await;
        }
        crate::mark("there");
    }

    async fn ripe(&self) {
        if let Some(a) = &self.a11y {
            tokio::time::sleep(a.unripe()).await;
        }
    }

    /// Points at the browser's own controls for what is done without them: `up` pixels above the page.
    fn point_at_browser(self: &Arc<Self>, across: f64, up: f64) {
        let me = self.clone();
        tokio::spawn(async move {
            let Some(b) = me.browser_ready() else { return };
            if let Ok(o) = b.eval("__dive.origin()").await {
                me.pointer.lock().unwrap().to = None;
                let f = |i: usize| o[i].as_f64().unwrap_or(0.0);
                me.show(json!({"t": "cursor", "x": f(0) + across, "y": (f(1) - up).max(12.0), "act": "click"}));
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
        let work = async {
            self.hold.free().await;
            // Two can't have the mouse and keyboard.
            if !matches!(s(a, "do"), "say" | "wait" | "read" | "screenshot") && let Some(p) = self.end_play() {
                p.end().await;
            }
            let unnamed = s(a, "do") == "window" && s(a, "on").is_empty();
            if unnamed || matches!(s(a, "do"), "click" | "press" | "type" | "paste" | "key" | "scroll" | "drag" | "hover" | "tab" | "back" | "forward" | "media" | "wait" | "read") {
                self.back_to_work().await;
            }
            self.went.store(0, Ordering::SeqCst);
            if unnamed || matches!(s(a, "do"), "click" | "press" | "type" | "paste" | "key" | "drag" | "back" | "forward") {
                self.known_front().await?;
            }
            // What is pressed may paste: that is to find what the user had copied, not the last text that went by the clipboard.
            if (matches!(s(a, "do"), "click" | "press") || s(a, "do") == "key" && pastes(a)) && let Some(d) = &self.desk {
                d.put_back(false).await;
            }
            if matches!(s(a, "do"), "key" | "paste") {
                self.ripe().await;
            }
            let at = if matches!(s(a, "do"), "click" | "press" | "type" | "paste") { self.point(s(a, "on")) } else { None };
            if let Some(p) = at {
                let there = self.window_at(p).await;
                // One that came up over that place just now is the user's, not where the click is meant to go.
                self.known_front().await?;
                self.went.store(there, Ordering::SeqCst);
            }
            let r = self.act_inner(a).await;
            if at.is_some() && r.is_ok() {
                self.arrived(at).await;
            }
            // What only waits or reads brings nothing to the front, so if another window is there now, that wasn't the work.
            if !matches!(s(a, "do"), "say" | "wait" | "read" | "screenshot") && !(stays(a) && self.gone_elsewhere().await) {
                self.works_in(matches!(s(a, "do"), "open" | "tab" | "window" | "script" | "system")).await;
            }
            r
        };
        tokio::select! {
            r = work => {
                if !["say", "wait", "read"].contains(&s(a, "do")) {
                    // GTK lights a button up first and does what it is for only a quarter of a second later.
                    let late = if matches!(s(a, "do"), "click" | "press") && r.as_ref().is_ok_and(|t| t.starts_with("pressed ")) { 260 } else { 0 };
                    *self.ended.lock().unwrap() = Some(Instant::now() + Duration::from_millis(late));
                }
                r
            }
            _ = stop => {
                if a["do"] == "script" && let Some(b) = self.browser_ready() {
                    b.halt_script().await;
                }
                bail!("stopped by the user")
            }
        }
    }

    /// Brings a window to the front, with the pointer on its title, so that it is seen who did it.
    async fn raise(&self, id: u64) -> Result<bool> {
        let d = self.desk.as_ref().ok_or_else(|| anyhow!("no desktop control here"))?;
        self.went.store(id, Ordering::SeqCst);
        if let Some(w) = self.windows().await.iter().find(|w| w["id"] == id) {
            let n = |k: &str| w[k].as_f64().unwrap_or(0.0);
            self.cursor(n("x") + n("w") / 2.0, n("y") + 18.0, "click");
            self.arrive().await;
        }
        let r = d.focus_window(id).await?;
        Ok(r)
    }

    /// The window in front is the one the work is in.
    pub async fn works_here(&self) {
        self.works_in(true).await;
    }

    async fn works_in(&self, meant: bool) {
        if self.desk.is_some() {
            self.works_among(&self.windows().await, meant);
        }
    }

    /// `meant`: a window that was there before is in front because the work went to it.
    fn works_among(&self, all: &[Value], meant: bool) {
        if let Some(w) = front(all) {
            let mut b = self.bench.lock().unwrap();
            let other = b.as_ref().is_some_and(|b| w["pid"].as_u64() != Some(b.pid) && w["id"].as_u64().is_some_and(|id| b.all.contains(&id)));
            let odd = match b.as_ref() {
                Some(b) if !meant && !self.went_to(w) && (other || w["id"].as_u64() == Some(b.id)) => b.odd.clone().or_else(|| other.then(|| (b.id, b.title.clone()))),
                _ => None,
            };
            let id = w["id"].as_u64().unwrap_or(0);
            let from = b.as_ref().map_or(0, |b| if b.id == id { b.from } else { b.id });
            *b = Some(Bench { from, id, pid: w["pid"].as_u64().unwrap_or(0), title: s(w, "title").into(), all: all.iter().filter(|w| w["coming"] != true).filter_map(|w| w["id"].as_u64()).collect(), at: Instant::now(), gone: false, odd });
        }
    }

    /// A window that was clicked on comes to the front a moment later on a busy desktop; until then it would seem that the user went there, or what is
    /// typed would go to the one before. False if it doesn't come.
    async fn arrived(&self, at: Option<(f64, f64)>) -> bool {
        let went = self.went.load(Ordering::SeqCst);
        if went == 0 || self.bench.lock().unwrap().as_ref().is_none_or(|b| b.id == went) {
            return true;
        }
        let end = Instant::now() + Duration::from_millis(400);
        while !front(&self.windows().await).is_some_and(|w| self.went_to(w)) {
            // Right after a window was brought up the one it covers may still have been told of as the upper one: then it was clicked, not that.
            // Only the one the work is in, or a new one: any other that lies there may be the user's, who has just gone to it.
            if let Some(at) = at
                && let Some(w) = front(&self.windows().await).and_then(|w| w["id"].as_u64())
                && w == self.window_at(at).await
                && self.bench.lock().unwrap().as_ref().is_some_and(|b| b.id == w || !b.all.contains(&w))
            {
                self.went.store(w, Ordering::SeqCst);
                return true;
            }
            if Instant::now() > end {
                return false;
            }
            self.windows_change(Duration::from_millis(15)).await;
        }
        true
    }

    fn went_to(&self, w: &Value) -> bool {
        w["id"].as_u64().is_some_and(|id| id != 0 && id == self.went.load(Ordering::SeqCst))
    }

    /// The uppermost window at a place on the screen, 0 if there is none.
    async fn window_at(&self, (x, y): (f64, f64)) -> u64 {
        let n = |w: &Value, k: &str| w[k].as_f64().unwrap_or(0.0);
        let all = self.windows().await;
        let here = front(&all).map(|w| &w["workspace"]);
        let shown = |w: &&Value| w["minimized"] != true && here.is_none_or(|h| w["workspace"] == *h || w["workspace"] == -1);
        let there = |w: &&Value| (0.0..n(w, "w")).contains(&(x - n(w, "x"))) && (0.0..n(w, "h")).contains(&(y - n(w, "y")));
        all.iter().filter(shown).filter(there).max_by_key(|w| w["z"].as_i64()).and_then(|w| w["id"].as_u64()).unwrap_or(0)
    }

    /// As `known_front`, for Enter: it would send off what may be half a text.
    async fn may_enter(&self) -> Result<()> {
        self.known_front().await?;
        if self.desk.as_ref().is_some_and(|d| d.lacking()) {
            bail!("the user went to another window while keys were on their way, so they may not all have arrived, and Enter was not pressed");
        }
        Ok(())
    }

    /// Whether keys of the program that just ended went nowhere.
    pub async fn keys_lost(&self) -> bool {
        match &self.desk { Some(d) => d.keys_lost().await, None => false }
    }

    /// Nothing is pressed or typed in a window that came to the front unasked: it may be the user's, who has just gone there. Said once; what is done there
    /// after that is meant for it. Gives the window in front.
    async fn known_front(&self) -> Result<u64> {
        let id = self.front_as_known().await?;
        if let Some(d) = &self.desk {
            d.check(id);
        }
        Ok(id)
    }

    async fn front_as_known(&self) -> Result<u64> {
        let mut all = vec![];
        if let Some(d) = &self.desk {
            d.keys_there().await;
            all = match d.windows_in(Duration::from_secs(3)).await {
                Err(e) if e.is::<tokio::time::error::Elapsed>() => bail!("the desktop is too busy to say which window is in front, so this was not done"),
                all => all.unwrap_or_default(),
            };
        }
        let mut b = self.bench.lock().unwrap();
        let Some(now) = front(&all) else { return Ok(0) };
        let (id, pid) = (now["id"].as_u64().unwrap_or(0), now["pid"].as_u64().unwrap_or(0));
        let Some(b) = b.as_mut() else { return Ok(id) };
        let was = if self.went_to(now) {
            None
        } else if id == b.id {
            b.odd.take().map(|o| o.1)
        } else if id == b.from && !all.iter().any(|w| w["id"] == b.id) {
            // A dialog or the like that has closed: there is nothing to go on in but what it came from.
            (b.id, b.pid, b.title) = (id, pid, s(now, "title").into());
            None
        } else if pid != b.pid && b.all.contains(&id) {
            (b.id, b.pid) = (id, pid);
            Some(std::mem::replace(&mut b.title, s(now, "title").into()))
        } else {
            None
        };
        let Some(was) = was else { return Ok(id) };
        let now = s(now, "title");
        bail!("\"{now}\" is in front now instead of \"{was}\", by the last step or by the user, so this was not done. To go on in \"{was}\": open('{}') first. If the last step was to lead to \"{now}\", do this again", was.replace('\'', "\\'"))
    }

    /// Whether another program's window that was there before is in front now. After an action that `stays`, that was the user.
    async fn gone_elsewhere(&self) -> bool {
        let all = self.windows().await;
        let mut b = self.bench.lock().unwrap();
        let (Some(b), Some(now)) = (b.as_mut(), front(&all)) else { return false };
        let gone = !self.went_to(now) && now["pid"].as_u64() != Some(b.pid) && now["id"].as_u64().is_some_and(|id| b.all.contains(&id));
        b.gone |= gone;
        gone
    }

    /// The window the work was in, if the user has gone to another since. One that is new, or of the same app, came from the work itself, and so may one that
    /// comes up right after an action, unless keyboard or mouse were used since: `idle` ago.
    fn left(&self, all: &[Value], idle: Option<Duration>) -> Option<(u64, String)> {
        let b = self.bench.lock().unwrap();
        let (b, now) = (b.as_ref()?, front(all)?);
        // A dialog it was in may be closed by now: then the window that it belonged to.
        let was = all.iter().find(|w| w["id"] == b.id).or_else(|| all.iter().filter(|w| w["pid"] == b.pid && w["w"] != 0).max_by_key(|w| w["z"].as_i64()))?;
        (now["pid"] != was["pid"] && now["id"].as_u64().is_some_and(|id| b.all.contains(&id)) && (b.gone || b.at.elapsed() > LATE || idle.is_some_and(|t| t + Duration::from_millis(40) < b.at.elapsed()))).then(|| (was["id"].as_u64().unwrap_or(b.id), if was["id"] == b.id { b.title.clone() } else { s(was, "title").into() }))
    }

    /// Whether the window in front is the one the work is in, with nothing to go back to.
    fn at_work(&self, all: &[Value]) -> bool {
        self.bench.lock().unwrap().as_ref().is_none_or(|b| b.odd.is_none() && front(all).is_some_and(|w| w["id"].as_u64() == Some(b.id)))
    }

    /// Brings the window the work is in to the front again, so that it goes on there and is seen. Not in the middle of a word the user is typing elsewhere.
    pub async fn back_to_work(&self) {
        let Some(d) = &self.desk else { return };
        let all = self.windows().await;
        let (work, before) = self.bench.lock().unwrap().as_ref().map(|b| (b.id, b.odd.as_ref().map(|o| o.0))).unzip();
        // The user is back where the work was before they went elsewhere.
        if let Some(before) = before.flatten() && front(&all).is_some_and(|w| w["id"].as_u64() == Some(before)) {
            // By what was just seen: asked anew, it could be the user's again.
            return self.works_among(&all, true);
        }
        if work.is_none() || front(&all).is_some_and(|w| w["id"].as_u64() == work) {
            return;
        }
        let Some((id, _)) = self.left(&all, d.idle().await) else { return };
        let end = Instant::now() + Duration::from_secs(4);
        while Instant::now() < end && d.idle().await.is_some_and(|t| t < BUSY) {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let _ = self.in_front(Some(id)).await;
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
        let mut all = self.windows().await;
        // A desktop too busy to say at once is asked again with more patience: going by what was last would act on the wrong window.
        if all.is_empty() && let Some(d) = &self.desk {
            all = d.windows_in(Duration::from_millis(1500)).await.unwrap_or_default();
        }
        if let Some(w) = all.into_iter().find(|w| w["focused"] == true) {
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

    /// A new job begins: which tab of the user's browser it works in is yet to be seen.
    pub fn begin(&self) {
        *self.picked.lock().unwrap() = None;
        *self.tab.lock().unwrap() = None;
    }

    /// Finds out which browser is the user's before the first address needs it.
    pub async fn find_browser(&self) {
        web::ready().await;
    }

    /// Whether tabs, pages and players are those of the user's browser.
    async fn theirs(&self) -> bool {
        !self.own && self.desk.is_some() && self.here().await == Place::Desk
    }

    /// Whether another window is in use while our own browser has no page open.
    pub async fn elsewhere(&self) -> bool {
        self.here().await == Place::Desk && self.browser_ready().and_then(|b| b.active().ok()).is_none_or(|t| t.url == "about:blank")
    }

    async fn act_inner(self: &Arc<Self>, a: &Value) -> Result<String> {
        let (what, target, text) = (s(a, "do"), on(a), s(a, "text"));
        let wait = a["ms"].as_u64().unwrap_or(WAIT).min(30_000);
        if ["open", "click", "press", "type", "key", "back", "forward"].contains(&what) {
            self.unseen.store(true, Ordering::Relaxed);
        }
        *self.acted.lock().unwrap() = Some(Instant::now());
        if self.desk.is_some() && *self.place.lock().unwrap() == Place::Desk && !matches!(what, "say" | "wait" | "read") {
            *self.scene.lock().unwrap() = self.windows_now().await;
            *self.view.lock().unwrap() = self.watch();
        }
        if !matches!(what, "say" | "wait" | "read" | "screenshot") {
            *self.began.lock().unwrap() = Some(Instant::now());
        }
        match what {
            "open" => {
                let to = [target.as_str(), text, s(a, "to")].into_iter().find(|t| !t.is_empty()).unwrap_or_default();
                self.open(to, a["new"] == true, a["own"] == true).await
            }
            "click" | "press" if a["all"] == true => {
                if self.here().await == Place::Desk {
                    return self.click_every(&target, a["set"].as_bool(), wait).await;
                }
                let b = self.browser().await?;
                let v = self.web_target(&target, wait).await?;
                if let Some(q) = gate::press(s(&v, "name")) {
                    self.weigh(q, "every one on the page").await?;
                }
                let p = Self::screen(&v);
                self.cursor(p.0, p.1, "click");
                self.arrive().await;
                let n = b.once(&format!("__dive.clickAll({},{})", json!(target), a["set"])).await?;
                Ok(format!("clicked all {n} \"{}\"", s(&v, "name")))
            }
            "click" | "press" if a["many"].is_array() => {
                let (count, button) = (if a["double"] == true { 2 } else { 1 }, if a["right"] == true { "right" } else { "left" });
                let all: Vec<String> = a["many"].as_array().into_iter().flatten().map(|t| on(&json!({"on": t}))).collect();
                let places: Vec<_> = all.iter().map_while(|t| self.point(t)).collect();
                if places.len() == all.len() && self.desk.is_some() && !self.careful {
                    self.press_all(&places, button, count, false).await?;
                    return Ok(format!("clicked {} places", all.len()));
                }
                let mut did = vec![];
                for (i, t) in all.iter().enumerate() {
                    did.push(self.click(t, button, count, wait, a["set"].as_bool()).await.with_context(|| format!("number {} of {}, after {}", i + 1, all.len(), if did.is_empty() { "none".into() } else { did.join(", ") }))?);
                }
                Ok(did.join("; "))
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
                    // The user may go elsewhere while it waits: it is still this window that it is to come up in.
                    let mine = front(&self.windows().await).cloned();
                    while !self.desk_has(q, mine.as_ref()).await {
                        if self.up(end, wait) {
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
                    // A page is read whole, whatever of it is in view.
                    let a = self.looked().await;
                    let seen = match &a {
                        Some(a) => Self::on_page(a, q).await.or_else(|| Some(a.read(q)).filter(|t| !t.is_empty())),
                        None => None,
                    };
                    let t = match seen {
                        Some(t) => t,
                        // What was asked about is often on the page they came from.
                        None => {
                            let page = async { self.browser_ready()?.eval(&format!("__dive.read({})", json!(q))).await.ok()?.as_str().map(str::to_string) };
                            let t = tokio::time::timeout(Duration::from_millis(800), page).await.ok().flatten().filter(|t| !t.is_empty());
                            match (t, a) {
                                (Some(t), _) => t,
                                (None, Some(a)) => bail!("nothing about \"{q}\" in this window, nor on the page in the browser{}", instead(&Self::on_page(a, "").await.unwrap_or_else(|| a.read("")))),
                                (None, None) => bail!("nothing about \"{q}\": this window can't be read"),
                            }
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
                    None => {
                        let all = b.eval("__dive.read('')").await.ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
                        bail!("nothing about \"{q}\" on this page{}", instead(&all))
                    }
                }
            }
            "screenshot" => self.save_shot().await,
            "window" => {
                if s(a, "op") == "close" {
                    self.settled().await;
                }
                let d = self.desk.as_ref().ok_or_else(|| anyhow!("no desktop control here"))?;
                let _h = self.hands.lock().await;
                let front = if target.is_empty() { self.known_front().await? } else { 0 };
                let also = match &self.a11y {
                    Some(a) if !target.is_empty() => a.app_names().await,
                    _ => vec![],
                };
                system::window(d, s(a, "op"), &target, front, &also).await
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
                self.browser_front(&b).await;
                b.ready(Duration::from_millis(wait)).await;
                if b.eval("__dive.secret()").await? == true {
                    bail!("a password, card or code is filled in on this page, so no script runs here; use click and type");
                }
                self.set_place(Place::Web);
                let t = b.active()?.target;
                let end = Instant::now() + Duration::from_millis(wait);
                let v = match b.script(&t, text, end).await {
                    // It closed before the script could begin.
                    Err(e) if e.to_string() == crate::cdp::GONE => b.script(&b.active()?.target, text, end).await?,
                    v => v?,
                };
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
                // A field that has the keyboard isn't clicked: that would move its caret, and twice in one place selects.
                if self.here().await == Place::Desk || target.starts_with('d') && target[1..].parse::<u32>().is_ok() {
                    return self.type_in(&target, text, false, false, wait).await.map(|r| r.replacen("typed", "pasted", 1));
                }
                let b = self.browser().await?;
                b.ready(Duration::from_millis(wait)).await;
                if let (Some((x, y)), Some(d)) = (self.point(&target), &self.desk) {
                    d.apart(x, y).await;
                }
                if !target.is_empty() && !(self.point(&target).is_none() && b.eval(&format!("__dive.holds({})", json!(target))).await.is_ok_and(|v| v == true)) {
                    self.click(&target, "left", 1, wait, None).await?;
                }
                if target.is_empty()
                    && let Some(p) = b.eval("__dive.canvas()").await?.as_array()
                {
                    b.hover(p[0].as_f64().unwrap_or(0.0), p[1].as_f64().unwrap_or(0.0)).await?;
                }
                match b.once(&format!("__dive.paste({})", json!(text))).await?.as_str() {
                    Some("secret") => bail!("that is a password or card field; the user fills it themselves"),
                    Some("insert") => b.insert_text(text).await?,
                    Some("nowhere") => return Ok("pasted, but nothing there takes text, so check that it arrived".into()),
                    _ => {}
                }
                Ok("pasted".into())
            }
            "say" => {
                // So that there is a picture to find room for the words by.
                if let Some(d) = &self.desk {
                    let _ = tokio::time::timeout(Duration::from_millis(1500), d.frames()).await;
                }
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
                // So that it is known what is a window and what only the desktop behind them.
                self.windows().await;
                if a["partial"] == true {
                    return Ok("shown".into());
                }
                let near = self.wish(&a["at"]).await;
                self.say_at(text, "done", a, near);
                if near.is_none() && !a["at"].is_null() {
                    return Ok(format!("shown, but there is no {} on the screen to place it by, so where there was room", a["at"]));
                }
                Ok("shown".into())
            }
            "tab" if self.theirs().await => {
                if s(a, "op") == "close" {
                    self.settled().await;
                }
                self.their_tab(s(a, "op"), &target).await
            }
            "back" | "forward" if self.theirs().await => self.their_step(what == "back").await,
            "media" if self.theirs().await => {
                let to = match &a["to"] {
                    Value::Number(n) => n.to_string(),
                    v => v.as_str().unwrap_or_default().to_string(),
                };
                self.their_media(if s(a, "op").is_empty() { &target } else { s(a, "op") }, &to).await
            }
            "tab" => {
                if s(a, "op") == "close" {
                    self.settled().await;
                }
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
                    t => match b.switch(t).await {
                        Ok(t) => Ok(format!("switched to {t}")),
                        // It may be a tab of the user's browser.
                        Err(e) if self.desk.is_some() => return self.their_tab("", t).await.map_err(|_| e),
                        Err(e) => Err(e),
                    },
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
                if let Some(all) = a["many"].as_array() {
                    return self.line(&all.iter().map(|t| on(&json!({"on": t}))).collect::<Vec<_>>()).await;
                }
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
                    true => b.once(&call).await?,
                    false => match self.in_frames(&b, &format!("__dive.plays()&&{call}")).await {
                        Some(v) => v,
                        None => b.once(&call).await?,
                    },
                };
                match v["error"].as_str() {
                    // It may play in the user's browser or another program.
                    Some(e) if e.starts_with("no video or audio") && self.desk.is_some() => self.their_media(op, &to).await.map_err(|_| anyhow!("{e}")),
                    Some(e) => bail!("{e}"),
                    None => Ok(format!("{op}: at {}s of {}s{}", v["t"], v["d"], if v["paused"] == true { ", paused" } else { "" })),
                }
            }
            _ => bail!("unknown action \"{what}\""),
        }
    }

    async fn open(self: &Arc<Self>, t: &str, new: bool, own: bool) -> Result<String> {
        if t.is_empty() {
            bail!("open needs a site, address or app name");
        }
        if let Some(d) = &self.desk {
            d.close_overview().await;
        }
        let app = if matching::url(t).is_none() && matching::file(t).is_none() && self.desk.is_some() { apps::find(t) } else { None };
        // An installed app wins over a website of the same name.
        if let Some((name, file)) = &app
            && (matching::norm(name) == matching::norm(t) || matching::site(t).is_none())
        {
            return self.open_app(name, file, new).await;
        }
        let file = matching::file(t);
        // A file that a window shows, though its name could be an address: "notes.md", "main.py".
        // Not a browser's window: a page of "booking.com" may be called so, and be another than its first.
        if !new && !own && file.is_none() && matching::url(t).is_some() && self.desk.is_some() && let Some(w) = self.windows().await.iter().find(|w| matching::holds_file(s(w, "title"), t) && !matching::browsed(s(w, "title"))) {
            self.in_front(w["id"].as_u64()).await?;
            return Ok(format!("\"{}\" is in front", s(w, "title")));
        }
        // Else what is open already may be called so: a window, or a tab of either browser.
        if !new && file.is_none() && matching::url(t).is_none() && matching::site(t).is_none() && app.is_none() && self.desk.is_some() {
            let all = self.windows().await;
            if let Some(w) = self.window_called(&all, t).await {
                self.in_front(w["id"].as_u64()).await?;
                return Ok(format!("\"{}\" is in front", s(w, "title")));
            }
            if self.their_tabs(&all).await.iter().any(|x| matching::about(x, t) || matching::title(t, x) >= 50.0) {
                return self.their_tab("", t).await;
            }
            if let Some(b) = self.browser_ready()
                && let Ok(title) = b.switch(t).await
            {
                self.set_place(Place::Web);
                self.browser_front(&b).await;
                return Ok(format!("switched to {title}"));
            }
        }
        if let Some(f) = file.as_ref().filter(|f| !matching::shows(f)) {
            // The app that is for this kind of file, which may already be open.
            let before = self.windows_before().await;
            let o = tokio::process::Command::new("xdg-open").arg(f).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().await?;
            if !o.success() {
                bail!("no app here opens {}", f.display());
            }
            self.set_place(Place::Desk);
            self.came_up(&before, f).await;
            return Ok(format!("opened {}", f.display()));
        }
        let url = file.and_then(|f| reqwest::Url::from_file_path(f).ok()).map(String::from).or_else(|| matching::url(t)).or(matching::site(t).map(Into::into)).ok_or_else(|| anyhow!("no app, site, open window or tab called \"{t}\"; give the full address, or a file's whole path"))?;
        if let Some(q) = gate::address(&url, |h| self.hosts.lock().unwrap().contains(h)) {
            self.confirm(q, &url).await?;
        }
        self.hosts.lock().unwrap().insert(gate::host(&url).to_string());
        if !own && !self.own && self.desk.is_some() {
            return self.visit(&url, new).await;
        }
        let b = self.browser().await?;
        self.set_place(Place::Web);
        self.point_at_browser(260.0, 28.0);
        b.goto(&url, new).await?;
        self.browser_front(&b).await;
        // Only here, and only told of here.
        let inside = if self.own { "" } else { ", in a separate browser of yours; page(fn, ...args) runs fn in its page" };
        Ok(format!("opened {}{inside}", gate::host(&url)))
    }

    /// The window that goes by `name`, the front one of several. A name that the desktop doesn't know it by may be what reads it does, which
    /// is what has been shown of it.
    async fn window_called<'a>(&self, all: &'a [Value], name: &str) -> Option<&'a Value> {
        let best = |also: &[(u32, String)]| {
            let fits = all.iter().map(|w| (matching::window(w, name, also), w)).filter(|x| x.0 >= 50.0);
            fits.max_by(|a, b| a.0.total_cmp(&b.0).then(a.1["z"].as_i64().cmp(&b.1["z"].as_i64()))).map(|x| x.1)
        };
        match best(&[]) {
            Some(w) => Some(w),
            None => best(&self.a11y.as_ref()?.app_names().await),
        }
    }

    /// Brings an installed app to the front, starting it if it isn't running. Only what really is in front counts as open:
    /// whatever is typed next goes there.
    async fn open_app(&self, name: &str, file: &PathBuf, new: bool) -> Result<String> {
        let id = |w: &Value| w["id"].as_u64().unwrap_or(0);
        let at = self.windows_before().await;
        let (was, before): (_, Vec<u64>) = (front(&at).map(id), at.iter().map(id).collect());
        // One that is open already comes to the front, as from the dock; launching it again can leave it behind.
        let mine = apps::windows(&at, name).into_iter().filter(|_| !new).max_by_key(|w| w["z"].as_i64()).map(id);
        let shown = match (&self.desk, mine) {
            (Some(_), Some(w)) => self.raise(w).await.unwrap_or(false),
            _ => false,
        };
        let by_shell = match (&self.desk, file.file_name().and_then(|n| n.to_str())) {
            (Some(d), Some(id)) if !shown => d.open_app(id, new).await,
            _ => false,
        };
        if !shown && !by_shell {
            apps::launch(file, self.desk.as_ref().map(|d| &d.bus)).await?;
        }
        self.set_place(Place::Desk);
        // Large programs take their time to start.
        let (began, patience) = (Instant::now(), Duration::from_secs(if shown { 3 } else { 20 }));
        let mut raised = 0;
        let its = loop {
            let all = self.windows().await;
            // Without our extension there is nothing to go by.
            if all.is_empty() && before.is_empty() && began.elapsed() > Duration::from_secs(3) {
                return Ok(format!("started {name}; which window is in front can't be told here"));
            }
            let own: Vec<u64> = apps::windows(&all, name).into_iter().map(id).collect();
            if let Some(f) = front(&all) {
                let fresh = !before.contains(&id(f));
                // Asked for one more window, some apps only show the one they have.
                let late = !new || began.elapsed() > Duration::from_secs(4);
                if fresh || late && (own.contains(&id(f)) || !shown && was != Some(id(f))) {
                    break s(f, "app").to_string();
                }
            }
            if began.elapsed() > patience {
                let now = front(&all).map_or("nothing".into(), |f| format!("\"{}\" ({})", clip(s(f, "title"), 60), s(f, "app")));
                bail!("{name} {} did not come to the front within {} s; in front is {now}", if shown { "is open but" } else { "was started but" }, patience.as_secs());
            }
            // GNOME may open the window behind the current one; bring it forward.
            if self.desk.is_some()
                && let Some(w) = all.iter().filter(|w| w["w"] != 0).map(id).find(|i| !before.contains(i)).or(own.first().copied().filter(|_| !new))
                && raised != w
            {
                raised = w;
                let _ = self.raise(w).await;
            } else {
                self.windows_change(Duration::from_millis(15)).await;
            }
        };
        self.readable(shown).await;
        let called = if its.is_empty() || its == name { String::new() } else { format!(", as \"{its}\"") };
        Ok(format!("{name} is in front{called}"))
    }

    /// Until the window in front has something to show, so that the next step doesn't come too early. `open`: it was there already.
    async fn readable(&self, open: bool) {
        let Some(a) = &self.a11y else { return };
        let pid = front(&self.windows().await).and_then(|w| w["pid"].as_u64()).unwrap_or(0);
        let never = self.textless.lock().unwrap().contains(&pid) && !self.legible.lock().unwrap().contains(&pid);
        let end = Instant::now() + Duration::from_millis(match open { false => 2500, true if never => 0, true => 400 });
        while Instant::now() < end {
            if a.look(&self.others().await, None).await.is_ok_and(|w| !w.text.is_empty()) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
        if pid != 0 {
            self.textless.lock().unwrap().insert(pid);
        }
    }

    /// After a file was handed to its app: until a window that shows it, or another one, is in front, and it can be used.
    async fn came_up(&self, before: &[Value], file: &std::path::Path) {
        let (whole, name) = (file.to_string_lossy(), file.file_name().unwrap_or_default().to_string_lossy());
        let id = |w: &Value| w["id"].as_u64().unwrap_or(0);
        let was = front(before).map(id);
        let holds = |w: &Value| matching::holds_file(s(w, "title"), &name) || matching::holds_file(s(w, "title"), &whole);
        // Where it goes into a window that stays in front without saying so, or nothing tells of windows, this is all there is to go by.
        // An app may take several seconds to start, longer on a busy computer.
        let (began, patience) = (Instant::now(), Duration::from_millis(if before.is_empty() { 600 } else { 8000 }));
        let mut raised = 0;
        while began.elapsed() < patience {
            tokio::time::sleep(Duration::from_millis(30)).await;
            let all = self.windows().await;
            if let Some(f) = front(&all)
                && (holds(f) || was != Some(id(f)))
            {
                return self.readable(before.iter().any(|w| id(w) == id(f))).await;
            }
            // GNOME may open the window behind the current one; bring it forward. So may one that had the file already, after a while without a new one.
            let new = all.iter().filter(|w| w["w"] != 0).find(|w| !before.iter().any(|b| id(b) == id(w)));
            if let Some(w) = new.or_else(|| all.iter().find(|w| holds(w) && began.elapsed() > Duration::from_secs(3))).map(id)
                && raised != w
            {
                raised = w;
                let _ = self.raise(w).await;
            }
        }
    }

    /// Brings the browser out from behind another app's window, so that what was opened there is what is seen and used.
    async fn browser_front(&self, b: &Browser) {
        if self.desk.is_none() {
            return;
        }
        let w: Vec<_> = self.windows().await.into_iter().filter(|w| b.owns(w)).collect();
        if w.iter().any(|w| w["focused"] == true) {
            return;
        }
        let title = b.active().map(|t| t.title).unwrap_or_default();
        let Some(id) = w.iter().find(|w| !title.is_empty() && s(w, "title").starts_with(&title)).or(w.first()).and_then(|w| w["id"].as_u64()) else { return };
        if self.raise(id).await.is_ok() {
            for _ in 0..15 {
                if self.windows().await.iter().any(|w| w["id"] == id && w["focused"] == true) {
                    break;
                }
                self.windows_change(Duration::from_millis(20)).await;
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
        if let Some(names) = v["ties"].as_array() {
            bail!("\"{on}\" could be any of: {}; say which", names.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" | "));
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

    /// What is at a place that is about to be clicked, to be told with the click, and where to click: a small control that the place only just
    /// misses is what was meant. The click isn't held up for it: nothing is said by an app that is slow to answer, nor where nothing is known, as of a canvas.
    async fn at_place(&self, at: (f64, f64)) -> (String, (f64, f64)) {
        let lands = self.pointer.lock().unwrap().lands;
        let until = lands.unwrap_or_else(Instant::now).max(Instant::now()) + if self.a11y.as_ref().is_some_and(|a| a.beside(at)) { BESIDE } else { ASKING };
        tokio::time::timeout_at(until.into(), self.on_what(at)).await.unwrap_or_else(|_| {
            crate::mark("untold");
            (String::new(), at)
        })
    }

    async fn on_what(&self, (x, y): (f64, f64)) -> (String, (f64, f64)) {
        let unknown = (String::new(), (x, y));
        let window = self.went.load(Ordering::SeqCst);
        let ours = match self.browser_ready() {
            Some(b) => match &self.desk {
                Some(_) => self.windows().await.into_iter().find(|w| w["id"] == window && b.owns(w)).map(|w| (b, Some(["x", "y", "w", "h"].map(|k| w[k].as_f64().unwrap_or(0.0))))),
                None => Some((b, None)),
            },
            None => None,
        };
        if let Some((b, frame)) = ours {
            let Ok(v) = b.eval(&format!("__dive.under({x},{y},{})", json!(frame))).await else { return unknown };
            let named = |k: &str| clip(s(&v, k), 60);
            let note = match s(&v, "is") {
                "control" => format!(", on {} \"{}\"{}", s(&v, "role"), named("name"), if v["disabled"] == true { ", which is disabled" } else { "" }),
                "covered" => format!(", on \"{}\", which lies over \"{}\"", named("by"), named("name")),
                "words" => format!(", on \"{}\", which is no control", named("name")),
                "nothing" => ", where no control was seen: look whether it did anything".into(),
                _ => return unknown,
            };
            return (note, (v["x"].as_f64().unwrap_or(x), v["y"].as_f64().unwrap_or(y)));
        }
        // A canvas or a picture has no controls to tell of.
        if self.desk.is_none() || *self.place.lock().unwrap() != Place::Desk || self.blind.load(Ordering::Relaxed) || self.pictorial.load(Ordering::Relaxed) {
            return unknown;
        }
        match &self.a11y {
            Some(a) => a.at_place((x, y), window, &self.others().await).await,
            None => unknown,
        }
    }

    async fn click(&self, on: &str, button: &str, count: u32, wait: u64, set: Option<bool>) -> Result<String> {
        if let Some((x, y)) = self.point(on) {
            self.confirm(format!("Click at {x},{y}"), "it can't be told what is there").await?;
            let note = if self.desk.is_some() {
                self.press_all(&[(x, y)], button, count, true).await?
            } else {
                self.cursor(x, y, "click");
                let (note, at) = self.at_place((x, y)).await;
                self.arrive().await;
                self.browser().await?.click(at.0, at.1, button, count).await?;
                note
            };
            return Ok(format!("clicked {x:.0},{y:.0}{note}"));
        }
        if on.is_empty() {
            bail!("click needs a target");
        }
        // Our own panel's, which a click by place would go through.
        if let Some(n) = self.own_control(on) {
            return self.press_own(n, button, count, set).await;
        }
        if on.starts_with('d') && on[1..].parse::<u32>().is_ok() || self.here().await == Place::Desk {
            return self.desk_click(on, button, count, wait).await;
        }
        let mut v = self.web_target(on, wait).await?;
        let name = s(&v, "name").to_string();
        if let Some(o) = v["options"].as_array() {
            return Ok(format!("\"{name}\" has {}; choose with type", o.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" | ")));
        }
        let ticked = v["ticked"].as_bool();
        if ticked.is_some() && ticked == set {
            return Ok(format!("\"{name}\" was already {}", if set == Some(true) { "ticked" } else { "unticked" }));
        }
        if let Some(q) = gate::press(&name) {
            self.right_one("", false).await?;
            let b = self.browser().await?.active()?;
            if self.weigh(q, &format!("on {}", gate::host(&b.url))).await? {
                v = self.web_target(on, wait).await?;
            }
        }
        let p = Self::screen(&v);
        self.cursor(p.0, p.1, "click");
        let b = self.browser().await?;
        self.arrive().await;
        if matching::ROWS.contains(&s(&v, "role")) && let Ok(all) = b.eval(&format!("__dive.rows({},{})", v["x"], v["y"])).await {
            self.picks(&name, s(&v, "role"), all["rows"].as_array().into_iter().flatten().filter_map(|r| r.as_str().map(Into::into)).collect());
        }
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

    /// The window in use, looked at once. None if it can't be read.
    async fn looked(&self) -> Option<&a11y::Desktop> {
        let a = self.a11y.as_ref()?;
        a.look(&self.others().await, None).await.ok()?;
        Some(a)
    }

    /// What the page in the window last looked at says about `q`, also where it isn't in view; all of it without a `q`. None if there is no page, or nothing.
    async fn on_page(a: &a11y::Desktop, q: &str) -> Option<String> {
        if !a.paged() {
            return None;
        }
        Some(matching::pick(&a.whole().await?, q)).filter(|t| !t.is_empty())
    }

    /// Whether the window in use says `q`: what shows first, and only where that doesn't, the whole of its page.
    /// Where the user went to another window of theirs since `mine` was in front: that one.
    async fn desk_has(&self, q: &str, mine: Option<&Value>) -> bool {
        let Some(a) = self.a11y.as_ref() else { return false };
        let mut all = self.others().await;
        let known = |w: &Value| self.bench.lock().unwrap().as_ref().is_some_and(|b| w["id"].as_u64().is_some_and(|id| b.all.contains(&id)));
        if let Some(m) = mine && front(&all).is_some_and(|w| w["pid"] != m["pid"] && known(w)) && all.iter().any(|w| w["id"] == m["id"]) {
            all.iter_mut().for_each(|w| w["focused"] = json!(w["id"] == m["id"]));
        }
        if a.look(&all, None).await.is_err() {
            return false;
        }
        // By what click goes by, or the very words: else it is said to be there and then isn't found.
        let words = matching::norm(q);
        let has = |t: &str| matching::norm(t).contains(&words);
        let title = |w: &Value| w["focused"] == true && w["title"].as_str().is_some_and(has);
        a.sought(q, false).map_or(true, |n| n.is_some()) || all.iter().any(title) || a.find_words(q, false).is_some() || a.read(q).lines().any(has) || Self::on_page(a, q).await.is_some_and(|t| has(&t))
    }

    /// Clicks every control of that name in the window in use, down to the end of its page.
    async fn click_every(&self, on: &str, set: Option<bool>, wait: u64) -> Result<String> {
        let first = self.desk_node(on, wait).await?;
        if let Some(q) = gate::press(&first.name) {
            self.weigh(q, "every one in the window").await?;
        }
        let (a, epoch) = (self.a11y.as_ref().unwrap(), self.epoch.load(Ordering::SeqCst));
        let (mut done, mut n) = (HashSet::new(), 0);
        for _ in 0..60 {
            loop {
                // Where each press makes another one like it there is no end to them.
                if done.len() >= 500 {
                    bail!("stopped after {n} of them, as there are always more");
                }
                a.look(&self.others().await, None).await?;
                let next = a.called(&first.name, first.role).into_iter().find(|c| !done.contains(&c.id));
                let Some(c) = next else { break };
                if self.epoch.load(Ordering::SeqCst) != epoch {
                    bail!("stopped after {n} of them");
                }
                done.insert(c.id);
                if !c.has(24) || set.is_some_and(|s| s == c.has(a11y::CHECKED)) {
                    continue;
                }
                self.press_node(&c, "left", 1).await?;
                n += 1;
            }
            if a.turn(0.8).await.is_none_or(|by| by.abs() < 0.01) {
                break;
            }
        }
        Ok(format!("clicked all {n} \"{}\"", first.name))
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
                self.arrive().await;
                self.browser().await?.hover(v["x"].as_f64().unwrap_or(0.0), v["y"].as_f64().unwrap_or(0.0)).await?;
                return Ok(format!("pointing at \"{}\"", s(&v, "name")));
            }
        };
        self.cursor(x, y, "move");
        let _h = self.hands.lock().await;
        let d = self.desk.as_ref().ok_or_else(|| anyhow!("no desktop control here"))?;
        self.clear_way(&[(x, y)]).await;
        self.arrive().await;
        d.hover(x, y).await?;
        Ok(format!("pointing at \"{name}\""))
    }

    /// Whether the time to wait is up. Unless the program said how long, a page that is still loading gets more, and a moment to be read once it is there.
    fn up(&self, end: Instant, wait: u64) -> bool {
        let mut seen = self.loading.lock().unwrap();
        if self.a11y.as_ref().is_some_and(|a| a.loading()) {
            *seen = Some(Instant::now());
        }
        let loads = wait == WAIT && seen.is_some_and(|t| t.elapsed() < Duration::from_millis(700));
        Instant::now() > if loads { end + LOADS } else { end }
    }

    async fn desk_node(&self, on: &str, wait: u64) -> Result<a11y::Node> {
        self.desk_find(on, wait, false).await
    }

    /// `field`: only what can be filled in, and what opens a list to choose from.
    async fn desk_find(&self, on: &str, wait: u64, field: bool) -> Result<a11y::Node> {
        let a = self.a11y.as_ref().ok_or_else(|| anyhow!("desktop apps can't be read here"))?;
        let began = Instant::now();
        let end = began + Duration::from_millis(wait);
        // By its number it is at hand from an earlier look, but may have moved since. Else, or if it has, it is looked for afresh.
        if a11y::numbered(on).is_some()
            && let Some(n) = a.find(on).filter(|n| !n.under)
        {
            let windows = self.others().await;
            if let Some(n) = a.now(n.clone(), &windows, self.quiet(), self.idle()).await {
                return Ok(n);
            }
            if let Some(n) = a.redrawn(&n, &windows).await {
                return Ok(n);
            }
        }
        let (numbered, mut tried, mut hunted) = (a11y::numbered(on), None::<Instant>, false);
        // The window may have been read already, as it still is.
        let mut ahead = self.seen_ahead().await.and_then(|s| s.look).map(|l| Ok(l.window));
        let (mut covered, mut view, mut asked) = (None::<Instant>, None, 0);
        loop {
            let seen = match ahead.take() {
                Some(l) => l,
                None => a.look(&self.others().await, None).await,
            };
            // What only has these words in it somewhere is taken when nothing better comes: where all has been at rest since the last thing done, nothing will.
            let still = self.quiet();
            let late = began.elapsed() > Duration::from_millis(600) || wait < 600 || still > Duration::from_millis(1000);
            // A bare number is a control's, unless something is called so: "7" of a calculator.
            let number = || on.chars().all(|c| c.is_ascii_digit()).then(|| a.find(&format!("d{on}"))).flatten();
            let named = |field| a.sought(on, field).map_err(|names| anyhow!("\"{on}\" could be any of: {}; say which", names.join(" | ")));
            let mut held = false;
            let mut found = if field && a11y::numbered(on).is_none() {
                match named(true)? {
                    None if late => named(false)?.filter(|n| n.opens() || n.cell()),
                    f => f,
                }
            } else {
                // A name written out beats a tick box that only has it in its own, as rows of a list do, or a tab of the browser.
                // Nor are plain words as long as what was just pressed is still opening: the entry of that name in its menu is on the way.
                let rested = still > Duration::from_millis(1000) || began.elapsed() > Duration::from_millis(2000.min(wait * 3 / 4));
                let settled = late || still > Duration::from_millis(300);
                // Least of all a sentence, or a heading: the dialog that is just closing may be called like the button behind it, which comes back only then.
                let words = if settled { a.find_words(on, !rested).filter(|w| rested || w.role != "heading") } else { None };
                // It is there, only not taken yet: then nothing like it is looked for elsewhere.
                held = words.is_none() && !rested && a.find_words(on, false).is_some_and(|w| !w.under);
                let loose = |n: &a11y::Node| (n.rim || matches!(n.role, "checkbox" | "radio" | "switch" | "toggle")) && matching::norm(&n.name) != matching::norm(on);
                match (named(false)?, words) {
                    (Some(n), Some(w)) if loose(&n) && !w.under && (n.rim || matching::norm(&w.name) == matching::norm(on)) => Some(w),
                    // Whether there is such a name isn't known yet.
                    (Some(n), None) if !settled && numbered.is_none() && loose(&n) => None,
                    (n, w) => n.or(w),
                }
            }
            .or_else(number);
            // Made anew, or saying another count than when it was seen.
            let gone = found.is_none() && a.gone(on).await;
            if found.is_none() && !field && (gone || a11y::numbered(on).is_none()) {
                found = a.again(on);
            }
            match found {
                Some(n) if n.under => {
                    // Menus and lists opened from a dialog often lie on top of it without being in it: the browser knows.
                    if a.paged() && a.open_to(&n).await {
                        return Ok(n);
                    }
                    // It may be about to close.
                    if covered.get_or_insert_with(Instant::now).elapsed() > Duration::from_millis(700) || Instant::now() > end {
                        bail!("\"{}\" is covered by {}, which lies on top: see to that first", n.name, a.over());
                    }
                }
                // A part of a page that has no place yet is only just coming.
                Some(n) if n.area.is_none() && self.desk.is_some() && a.paged() && !n.rim && began.elapsed() < Duration::from_millis(wait.min(700)) => {}
                // The browser's own is meant only if nothing of that name comes on the page, and never what closes the window: a dialog's "Close" may be on its way.
                Some(n) if n.rim && numbered.is_none() && (matching::norm(&n.name) == "close" || !late) => {}
                Some(n) => return Ok(n),
                None => covered = None,
            }
            // What a page makes anew is there again at once.
            if gone && began.elapsed() > Duration::from_millis(300) {
                bail!("{on} is no longer there; look again");
            }
            // Elsewhere on the page, perhaps.
            if covered.is_none() && !gone && !held && a.paged() && tried.is_none_or(|t| t.elapsed() > Duration::from_millis(500)) {
                let there = a.reach(on).await;
                tried = Some(Instant::now());
                if there {
                    continue;
                }
            }
            // Unless the program said how long, it is given up once all is loaded and nothing moves on the screen, not even a sign that says to wait.
            if wait == WAIT && view.is_none() && began.elapsed() > Duration::from_millis(100 * asked) {
                (view, asked) = (self.followed(), asked + 5);
            }
            let still = view.iter().any(|v| v.lives() && !v.now().bare && !v.now().waits && v.now().any.max(v.now().faint).elapsed() > Duration::from_millis(1500));
            if self.up(end, wait) || began.elapsed() > GIVEN_UP && still && !a.loading() {
                if still && !std::mem::replace(&mut hunted, true) && covered.is_none() && a.longer() {
                    self.known_front().await?;
                    if Self::hunt(a, on).await {
                        continue;
                    }
                }
                let t = seen.map(|w| w.app).unwrap_or_else(|_| "the window".into());
                // So that the next try is right.
                let names = a.names();
                let near = matching::nearest(on, names.iter().map(String::as_str));
                let there = if near.is_empty() { "; nothing of it can be read by name, so click its place on a picture()".into() } else { format!("; there is: {}", near.join(" | ")) };
                bail!("no \"{on}\" in {t}{there}");
            }
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    }

    /// Goes down a page that only fetches or shows the rest of itself on the way there, until something of this name comes into view. Back to where it was if nothing does.
    async fn hunt(a: &a11y::Desktop, on: &str) -> bool {
        let (mut was, mut far, end) = (a.stock().await, 0.0, Instant::now() + Duration::from_secs(4));
        while Instant::now() < end
            && let Some(by) = a.turn(50.0).await
        {
            far += by;
            if a.reach(on).await {
                return true;
            }
            // At its end what is fetched for it comes a moment later.
            let (at_end, fetched) = (by.abs() < 0.01, Instant::now() + Duration::from_millis(500));
            let mut now = a.stock().await;
            while at_end && now == was && Instant::now() < fetched {
                tokio::time::sleep(Duration::from_millis(50)).await;
                now = a.stock().await;
            }
            if at_end && now == was {
                break;
            }
            was = now;
        }
        a.turn(-far).await;
        false
    }

    /// The windows but for our browser's, which is read as a page.
    async fn others(&self) -> Vec<Value> {
        let b = self.browser_ready();
        self.windows().await.into_iter().filter(|w| !b.as_ref().is_some_and(|b| b.owns(w))).collect()
    }

    async fn windows(&self) -> Vec<Value> {
        match &self.desk {
            Some(d) => {
                let all = d.windows().await;
                if let Some(a) = &self.a11y {
                    a.dense.store(d.dense().to_bits(), Ordering::Relaxed);
                }
                *self.areas.lock().unwrap() = all.as_ref().ok().map(|all| {
                    let here = all.iter().find(|w| w["focused"] == true).map(|w| w["workspace"].clone());
                    let seen = all.iter().filter(|w| w["minimized"] != true && here.as_ref().is_none_or(|h| w["workspace"] == *h || w["workspace"] == -1));
                    seen.map(|w| ["x", "y", "w", "h"].map(|k| w[k].as_f64().unwrap_or(0.0))).collect()
                });
                all.unwrap_or_default()
            }
            None => vec![],
        }
    }

    /// The windows before something is opened. What is new is told from these, and none at all would make every window new: a busy desktop is waited for.
    async fn windows_before(&self) -> Vec<Value> {
        if let Some(d) = &self.desk {
            let _ = d.windows_in(Duration::from_secs(3)).await;
        }
        self.windows().await
    }

    /// Until the windows change, for `most` at the longest.
    async fn windows_change(&self, most: Duration) {
        match &self.desk {
            Some(d) => d.news(most).await,
            None => tokio::time::sleep(most).await,
        }
    }

    /// The windows, and what the one in use says. One that could be read before is given a moment: while its title changes it can't be found.
    async fn read_front(&self, a: &a11y::Desktop) -> Seen {
        let end = Instant::now() + Duration::from_millis(300);
        loop {
            let windows = self.others().await;
            crate::mark("windows");
            let look = a.see(&windows, None).await.ok();
            crate::mark("tree");
            let pid = front(&windows).and_then(|w| w["pid"].as_u64()).unwrap_or(0);
            let told = look.as_ref().is_some_and(|l| l.window.flat.len() > 1);
            if told || Instant::now() > end || !self.legible.lock().unwrap().contains(&pid) {
                if told {
                    self.legible.lock().unwrap().insert(pid);
                }
                match &look {
                    Some(l) => a.keep(l),
                    None => a.lose(),
                }
                return Seen { windows, look, drawn: None };
            }
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
    }

    /// Whether the window in use is what shows at the middle of this box.
    async fn is_front(&self, area: Option<[f64; 4]>) -> bool {
        let Some(b) = area else { return false };
        let front = front(&self.windows().await).and_then(|w| w["id"].as_u64());
        front.is_some() && front == Some(self.window_at((b[0] + b[2] / 2.0, b[1] + b[3] / 2.0)).await)
    }

    /// Brings the window a control is in to the front: what is worked on is to be seen.
    async fn bring(&self, n: &a11y::Node) {
        if let Some(id) = n.behind {
            let _ = self.raise(id).await;
            tokio::time::sleep(Duration::from_millis(80)).await;
        }
    }

    /// A row that was pressed: from here on what is sent is for it.
    fn picks(&self, name: &str, role: &str, rows: Vec<String>) {
        if matching::ROWS.contains(&role) {
            *self.picked.lock().unwrap() = Some((matching::heading(name).into(), rows));
        }
    }

    /// Before something is sent: the one that was picked from the list is the one that is open. A chat can take a moment to open, and a click can miss.
    async fn right_one(&self, field: &str, desk: bool) -> Result<()> {
        let Some((wanted, rows)) = self.picked.lock().unwrap().clone() else { return Ok(()) };
        let end = Instant::now() + Duration::from_millis(1500);
        loop {
            let title = if desk {
                let all = self.windows().await;
                front(&all).map(|w| s(w, "title").to_string()).unwrap_or_default()
            } else {
                self.browser().await?.eval("document.title").await.ok().and_then(|t| t.as_str().map(Into::into)).unwrap_or_default()
            };
            let Some(other) = matching::open_instead(&[&title, field], &wanted, &rows) else {
                // It has been where it was meant to go. What is opened next may be found in another way than by its row.
                *self.picked.lock().unwrap() = None;
                return Ok(());
            };
            if Instant::now() > end {
                crate::record::failed("wrong one open", json!({"wanted": wanted, "open": other}));
                bail!("nothing was sent: \"{other}\" is open, not \"{wanted}\", which you picked. Open the right one and look at its name before you send");
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    async fn desk_click(&self, on: &str, button: &str, count: u32, wait: u64) -> Result<String> {
        let mut n = self.desk_node(on, wait).await?;
        // One that is off for a moment comes on: while something is saved or loaded.
        let end = Instant::now() + Duration::from_millis(wait.min(2000));
        while !n.has(24) && Instant::now() < end {
            tokio::time::sleep(Duration::from_millis(100)).await;
            n = self.desk_node(on, 0).await?;
        }
        if !n.has(24) {
            bail!("\"{}\" is disabled", n.name);
        }
        if let Some(q) = gate::press(&n.name) {
            self.right_one("", true).await?;
            if self.weigh(q, "in the app you are using").await? {
                n = self.desk_node(on, 0).await?;
            }
        }
        // The user may have gone to another window while it was waited for.
        self.known_front().await?;
        let r = self.press_node(&n, button, count).await;
        if r.is_ok() && let Some(a) = &self.a11y {
            self.picks(&n.name, n.role, a.rows(&n));
        }
        r
    }

    async fn press_node(&self, n: &a11y::Node, button: &str, count: u32) -> Result<String> {
        if let Some(b) = n.area {
            self.cursor(b[0] + b[2] / 2.0, b[1] + b[3] / 2.0, "click");
        }
        let a = self.a11y.as_ref().unwrap();
        self.bring(n).await;
        let (_, mine) = tokio::join!(self.arrive(), a.first_ask(n));
        // A button's own action comes a moment later than the mouse would, and what is pressed after it must not come before it.
        let last = self.lit.lock().unwrap().clone();
        if let Some(l) = last.as_ref().filter(|l| l.2 && (l.1.at == n.at || !follows(&l.1, n))) {
            tokio::time::sleep(LIT.saturating_sub(l.0.elapsed())).await;
        }
        // A page may make its list anew for the press before: the button that stood there until then takes a press and does nothing.
        let page = n.web && n.behind.is_none() && self.desk.is_some();
        let next = last.as_ref().is_some_and(|l| l.0.elapsed() < SHIFTS && follows(&l.1, n) && (!page || l.1.name == n.name));
        if let Some(l) = last.as_ref().filter(|_| page && next) {
            tokio::time::sleep(LIT.saturating_sub(l.0.elapsed())).await;
        }
        // What was done before may have moved it while the cursor was on its way.
        let shifted = a.shifted(n).await;
        let mut moved = None;
        if shifted {
            let windows = self.others().await;
            moved = a.now(n.clone(), &windows, Duration::ZERO, Duration::ZERO).await;
            if moved.is_none() {
                moved = a.redrawn(n, &windows).await;
            }
        }
        let lost = shifted && moved.is_none();
        let n = moved.as_ref().unwrap_or(n);
        let mut over = if lost { None } else { a.beneath(n, &mine).await };
        let freed = if over.is_some() { a.centre(n).await } else { None };
        let n = freed.as_ref().unwrap_or(n);
        if let Some(b) = freed.as_ref().and_then(|n| n.area) {
            self.cursor(b[0] + b[2] / 2.0, b[1] + b[3] / 2.0, "click");
            let (_, mine) = tokio::join!(self.arrive(), a.first_ask(n));
            over = a.beneath(n, &mine).await;
        }
        // Something stays over it wherever it is: only its own action can't meet that. Plain words are pressed for what lies there.
        if let Some(by) = over.filter(|_| !matches!(n.role, "text" | "heading")) {
            if button == "left" && count == 1 && a.press(n).await? {
                self.desk.as_ref().inspect(|d| d.acted());
                return Ok(format!("pressed {} \"{}\"", n.role, n.name));
            }
            bail!("\"{}\" is covered by {}, so it was not clicked: see to that first", n.name, if by.is_empty() { "something else on the page".into() } else { format!("\"{by}\"") });
        }
        // Nor does the row of a table do by itself what a click on it does.
        let one = button == "left" && count == 1 && !matches!(n.role, "text" | "heading") && !(n.role == "cell" && n.area.is_some());
        // In a window that has just come the pointer may not meet it yet: its own action, which is only later, can't miss.
        // Nor can it where the button before may yet move the others.
        // A page gets the real mouse, which it can tell from the other, but for the next of several of a name: there the neighbour would be hit.
        let own = one && (!page || next);
        let met = own && !next && !lost && self.desk.as_ref().is_some_and(|d| !d.newcomer()) && a.meets(n).await && self.is_front(n.area).await;
        // Counted from when it was done: on a busy computer that alone took over half a second.
        let lit = |itself| *self.lit.lock().unwrap() = Some((Instant::now(), n.clone(), itself));
        if own && !met && a.press(n).await? {
            lit(!page);
            self.desk.as_ref().inspect(|d| d.acted());
            return Ok(format!("pressed {} \"{}\"", n.role, n.name));
        }
        let (Some(b), Some(d)) = (n.area, &self.desk) else {
            let writes = matches!(n.role, "textbox" | "terminal");
            if a.focus(n).await && button == "left" {
                if writes {
                    return Ok(format!("\"{}\" has the keyboard", n.name));
                }
                self.desk.as_ref().unwrap().key("Enter").await?;
                return Ok(format!("pressed \"{}\" with the keyboard", n.name));
            }
            bail!("\"{}\" can't be pressed without the Computer Dive shell extension", n.name)
        };
        if lost {
            bail!("\"{}\" has moved out of sight since it was looked at, so it was not clicked; look again", n.name);
        }
        let _h = self.hands.lock().await;
        let (x, y) = (b[0] + b[2] / 2.0, b[1] + b[3] / 2.0);
        self.clear_way(&[(x, y)]).await;
        d.click(x, y, button, count).await?;
        if one {
            lit(false);
        }
        Ok(format!("clicked {} \"{}\"", n.role, n.name))
    }

    /// Clicks in the middle of this.
    async fn tap(&self, b: [f64; 4]) -> Result<()> {
        let (x, y) = (b[0] + b[2] / 2.0, b[1] + b[3] / 2.0);
        self.cursor(x, y, "click");
        self.arrive().await;
        self.known_front().await?;
        let _h = self.hands.lock().await;
        self.clear_way(&[(x, y)]).await;
        self.desk.as_ref().unwrap().click(x, y, "left", 1).await
    }

    async fn type_in(&self, on: &str, text: &str, enter: bool, clear: bool, wait: u64) -> Result<String> {
        // At a place: what is there gets the keyboard first, as for anybody else.
        let place = self.point(on);
        let on = if let Some((x, y)) = self.point(on) {
            if let Some(d) = &self.desk {
                d.apart(x, y).await;
            }
            self.click(on, "left", 1, wait, None).await?;
            if !self.arrived(place).await {
                bail!("the window at {on} was clicked but did not come to the front, so nothing was typed");
            }
            ""
        } else {
            on
        };
        if self.here().await == Place::Desk || on.starts_with('d') && on[1..].parse::<u32>().is_ok() {
            let d = self.desk.as_ref().ok_or_else(|| anyhow!("no desktop control here"))?;
            let a = self.a11y.as_ref().ok_or_else(|| anyhow!("desktop apps can't be read here"))?;
            let n = if on.is_empty() {
                // What was just clicked may still be about to give the keyboard to a field.
                let end = Instant::now() + Duration::from_millis(400);
                loop {
                    let seen = self.read_front(a).await.look.is_some();
                    // The field that was clicked, not the one that had the keyboard until then and is still said to.
                    if let Some(n) = a.focused_field()
                        && (Instant::now() > end || a.keyed(&n).await && place.is_none_or(|(x, y)| n.holds(x, y) || !a.fields().iter().any(|f| f.holds(x, y))))
                    {
                        break Some(n);
                    }
                    if !seen {
                        break None;
                    }
                    if Instant::now() > end {
                        let fields = a.fields();
                        match &fields[..] {
                            // Whatever has the keyboard isn't told apart here.
                            [] => break None,
                            [one] => break Some(one.clone()),
                            // LibreOffice, while it is busy, doesn't say for a while that a cell or a box has it that was just clicked in.
                            _ if d.clicked().is_some_and(|(x, y)| fields.iter().any(|f| f.holds(x, y))) => break None,
                            _ => bail!("nothing has the keyboard and there are {} fields, so nothing was typed; say which: {}", fields.len(), fields.iter().map(|f| format!("\"{}\"", f.name)).collect::<Vec<_>>().join(", ")),
                        }
                    }
                    tokio::time::sleep(Duration::from_millis(30)).await;
                }
            } else {
                match self.desk_find(on, wait.min(400), true).await {
                    Ok(n) => Some(n),
                    Err(_) if a11y::numbered(on).is_none() => {
                        // The one field there is goes by any name, unless something else is called so or the page is still on its way. Where several go by it, only if it is one of them.
                        let meant = |n: &a11y::Node| match a.sought(on, false) { Ok(other) => other.is_none(), Err(names) => names.contains(&n.name) };
                        match a.only_field().filter(|n| !n.under && !a.dated() && self.quiet() > Duration::from_millis(300) && !a.loading() && meant(n)) {
                            Some(n) => Some(n),
                            None => Some(self.desk_find(on, wait, true).await?),
                        }
                    }
                    Err(e) => return Err(e),
                }
            };
            if n.as_ref().is_some_and(|n| n.password) {
                bail!("that is a password field; the user types it themselves");
            }
            let field = n.as_ref().map(|n| n.name.clone()).unwrap_or_default();
            if enter && let Some(q) = gate::enter(&field, text) {
                self.right_one(&field, true).await?;
                self.weigh(q, &field).await?;
            }
            if let Some(b) = n.as_ref().and_then(|n| n.area) {
                self.cursor(b[0] + 12.0, b[1] + b[3] / 2.0, "type");
            }
            if let Some(n) = &n && let Some(told) = self.choose(a, n, text, wait, true).await? {
                return Ok(told + if enter { ". Enter was not pressed" } else { "" });
            }
            let _h = self.hands.lock().await;
            if let Some(n) = &n {
                self.bring(n).await;
            }
            self.arrive().await;
            // It may have come up while the field was looked for.
            self.known_front().await?;
            let mut unseen = "";
            if let Some(n) = &n {
                if ["slider", "spinner"].contains(&n.role) && let Ok(v) = text.trim().trim_end_matches('%').parse::<f64>() {
                    // Firefox takes a number so without telling the page, so in a page it is typed.
                    let typed = n.web && n.role == "spinner" && n.has(a11y::EDITABLE);
                    if typed || !a.set_number(n, v).await {
                        // Browsers let only the keyboard in. Without it, all of what has it would be replaced.
                        if !a.focus(n).await && !n.has(a11y::FOCUSED) {
                            bail!("\"{field}\" would not take the keyboard, so nothing was typed");
                        }
                        if n.role == "spinner" {
                            d.key("ctrl+a").await?;
                        }
                        self.write(d, text.trim(), false, None).await?;
                        if !a.comes_to(n, v, 500).await {
                            bail!("\"{field}\" did not take {v}; it is at {}", n.value);
                        }
                    }
                    return Ok(format!("\"{field}\" is at {v}"));
                }
                if n.role == "spinner" && matching::moment(text).is_some() && a.whole_of(n).is_none() {
                    bail!("\"{field}\" takes a number, not all of \"{text}\": give each part to the field it belongs to");
                }
                // A date or a time in one go, into its parts in the order they stand in.
                let whole = if n.parts.is_empty() { a.whole_of(n) } else { Some(n.clone()) };
                if let Some(w) = whole {
                    let has = |p| w.parts.iter().any(|x| x.1 == p);
                    let Some((day, clock)) = matching::moment(text).filter(|m| m.0.is_some() == has(Part::Day) && m.1.is_some() == has(Part::Hour) && (has(Part::Second) || m.1.and_then(|c| c.2).unwrap_or(0) == 0)) else {
                        bail!("\"{}\" is a {} field and can't take \"{text}\"; give all of it like {}", w.name, w.role, match w.role { "date" => "2027-01-31", "time" => "14:30", _ => "2027-01-31T14:30" });
                    };
                    let ([y, m, d_], (h, min, sec)) = (day.unwrap_or_default(), clock.unwrap_or_default());
                    for (i, (at, part)) in w.parts.iter().enumerate() {
                        let v = match part { Part::Year => y, Part::Month => m, Part::Day => d_, Part::Minute => min, Part::Second => sec.unwrap_or(0), Part::Half => 1 + (h >= 12) as u32, Part::Hour if has(Part::Half) => (h + 11) % 12 + 1, Part::Hour => h };
                        let keys = match part { Part::Year => format!("{v:04}"), _ => format!("{v:02}") };
                        // On a busy computer the first key can come before the keyboard is there: then once more.
                        for again in [false, true] {
                            // From one part to the next the keyboard mostly goes by itself, but not after every number.
                            if (i == 0 || again || !a.gets(at, a11y::FOCUSED).await) && !a.focus_part(at).await && !a.gets(at, a11y::FOCUSED).await {
                                bail!("\"{}\" would not take the keyboard, so nothing {}was typed", w.name, if i > 0 { "more " } else { "" });
                            }
                            if *part == Part::Half {
                                // Its letters are others in every language; up goes from one to the other.
                                for _ in 0..2 {
                                    if a.part_is(at, *part, v, 0).await {
                                        break;
                                    }
                                    self.known_front().await?;
                                    d.key("Up").await?;
                                    a.part_is(at, *part, v, 300).await;
                                }
                            } else {
                                for c in keys.chars() {
                                    self.write(d, &c.to_string(), false, None).await?;
                                }
                            }
                            if a.part_is(at, *part, v, 900).await {
                                break;
                            }
                            if again {
                                bail!("\"{}\" did not take {text}", w.name);
                            }
                        }
                    }
                    return Ok(format!("\"{}\" is at {}{}", w.name, text.trim(), if enter { ". Enter was not pressed" } else { "" }));
                }
                if clear && !on.is_empty() && n.role == "textbox" && a.set_text(n, text).await {
                    a.focus(n).await;
                } else {
                    // One that has the keyboard keeps it: asking again can move it, to where it was a moment ago.
                    if !(on.is_empty() && n.has(a11y::FOCUSED)) && !a.focus(n).await && !n.has(a11y::FOCUSED) {
                        let Some(b) = n.area else { bail!("\"{}\" would not take the keyboard, so nothing was typed", n.name) };
                        let (x, y) = (b[0] + b[2] / 2.0, b[1] + b[3] / 2.0);
                        self.clear_way(&[(x, y)]).await;
                        d.click(x, y, "left", 1).await?;
                    }
                    if clear && !on.is_empty() && n.role == "textbox" {
                        d.key("ctrl+a").await?;
                        self.known_front().await?;
                        d.key("BackSpace").await?;
                    }
                    // Keys only reach what the keyboard layout has, and are slow for long text.
                    let keys = text.is_ascii() && text.len() < 60;
                    if !keys && clear && !on.is_empty() && n.role == "textbox" {
                        // The app is told directly, which is faster than the keys that empty the field: they would take the new text with them.
                        let end = Instant::now() + Duration::from_millis(400);
                        while a.told(&n.at).await.is_some_and(|t| !t.trim().is_empty()) && Instant::now() < end {
                            tokio::time::sleep(Duration::from_millis(5)).await;
                        }
                    }
                    if keys || !a.insert(n, text).await {
                        unseen = self.write(d, text, n.role == "terminal", Some(n)).await?;
                        // A page under load takes the last letters later than the next click, which would leave them out. One that writes it in its own way is only waited for until it is done with that.
                        let (end, mut last) = (Instant::now() + Duration::from_millis(1000), (String::new(), Instant::now()));
                        let mute = a.mute.lock().unwrap().contains(&n.at);
                        while n.role == "textbox" && let Some(now) = a.contents(n).await.filter(|now| !mute || !now.is_empty()) {
                            if now != last.0 {
                                last = (now, Instant::now());
                            }
                            let short = last.0.chars().count() < text.chars().count();
                            if last.0.contains(text) || last.1.elapsed() > Duration::from_millis(if short { 400 } else { 60 }) || Instant::now() > end {
                                break;
                            }
                            tokio::time::sleep(Duration::from_millis(10)).await;
                        }
                        // One that says nothing of what is in it isn't waited for the next time.
                        if !text.is_empty() && last.0.is_empty() {
                            a.mute.lock().unwrap().insert(n.at.clone());
                        } else {
                            a.mute.lock().unwrap().remove(&n.at);
                        }
                    }
                }
            } else {
                unseen = self.write(d, text, false, None).await?;
            }
            if enter {
                self.may_enter().await.map_err(|e| anyhow!("\"{text}\" was typed, but then Enter was not pressed: {e}"))?;
                d.key("Enter").await?;
            }
            let w = self.windows().await;
            let whose = front(&w).map(|f| format!(" in {}", s(f, "app"))).unwrap_or_default();
            let into = if field.is_empty() { "typed where the keyboard was".into() } else { format!("typed into \"{field}\"") };
            return Ok(format!("{into}{whose}{}{unseen}", if enter { " and pressed Enter" } else { "" }));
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
            self.right_one(&name, false).await?;
            self.weigh(q, &format!("on {}", gate::host(&b.active()?.url))).await?;
        }
        let p = Self::screen(&v);
        self.cursor(p.0 - v["box"][2].as_f64().unwrap_or(0.0) / 2.0 + 14.0, p.1, "type");
        self.arrive().await;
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

    /// Chooses `text` in a drop-down, whatever it is made of: by its letters where that is enough, else by opening it. None if `n` is something to write in.
    async fn choose(&self, a: &a11y::Desktop, n: &a11y::Node, text: &str, wait: u64, again: bool) -> Result<Option<String>> {
        let (list, d, mut told, mut known) = (n.role == "combobox", self.desk.as_ref().unwrap(), true, vec![]);
        if !(list && !n.has(a11y::EDITABLE) || n.opens()) {
            return Ok(None);
        }
        self.bring(n).await;
        self.known_front().await?;
        let chose = |o: &str| Ok(Some(format!("chose \"{o}\" in \"{}\"", n.name)));
        // The one that is meant; of two that fit alike neither is taken.
        let which = |all: &[String]| matching::best(60.0, all.iter().map(|o| (matching::score(text, o, ""), o.clone(), o.clone()))).map_err(|names| anyhow!("\"{text}\" could be any of: {}; say which", names.join(" | ")));
        if list {
            // In one that is open they only move the light.
            let shut = !n.has(a11y::EXPANDED);
            let letters = a.by_letters(n);
            let (mut now, mut all) = a.choices(n).await;
            // One that has just come may not have them yet, and Firefox tells them only once it is open.
            for _ in 0..if letters && all.is_empty() { 8 } else { 0 } {
                tokio::time::sleep(Duration::from_millis(40)).await;
                (now, all) = a.choices(n).await;
                if !all.is_empty() {
                    break;
                }
            }
            if shut && (now == text || n.value == text) {
                return chose(text);
            }
            known = all.clone();
            told = !letters || !n.web || shut && !all.is_empty();
            let best = which(&all)?;
            if !all.is_empty() && best.is_none() {
                let near = matching::nearest(text, all.iter().map(String::as_str));
                bail!("\"{}\" has no \"{text}\"; it has {}", n.name, near.join(" | "));
            }
            // Not where another begins with the same letters, or the keyboard lacks one of them.
            let begin = |best: &String| all.iter().filter(|o| matching::norm(o).starts_with(&matching::norm(best))).count();
            if letters && shut && let Some(best) = best.filter(|b| Desk::by_keys(b) && begin(b) == 1) && (a.focus(n).await || n.has(a11y::FOCUSED)) {
                // Letters that come within a second of others count as one word with them: then once more, by itself.
                for last in [false, true] {
                    let h = self.hands.lock().await;
                    self.write(d, &best, false, None).await?;
                    drop(h);
                    let end = Instant::now() + Duration::from_millis(400);
                    while Instant::now() < end {
                        self.looked().await;
                        if a.choices(n).await.0 == best || a.same(n).is_some_and(|n| matching::norm(&n.value) == matching::norm(&best)) {
                            return chose(&best);
                        }
                        tokio::time::sleep(Duration::from_millis(20)).await;
                    }
                    if last {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(1000)).await;
                }
            }
        }
        // The letters may have opened it, or changed what it is at.
        self.looked().await;
        let is = a.same(n).unwrap_or_else(|| n.clone());
        let (open, had) = (is.has(a11y::EXPANDED), is.value);
        // In one that is open already only what is an entry by its kind can be told from the rest of the window.
        let before = a.there(open);
        let qt = list && !n.web && a.by_letters(n);
        if !open && !qt {
            self.known_front().await?;
            self.press_node(n, "left", 1).await?;
        }
        let (mut began, mut wrote, mut shown, mut turned, mut tried) = (Instant::now(), None, (vec![], None), 0, None::<Instant>);
        // What only has the words in it is taken once all has been seen: the very name may be further down.
        let (mut want, mut partly, mut listed) = (text.to_string(), vec![], vec![]);
        let o = loop {
            self.looked().await;
            let fit = a.choice(&want, &before, n);
            let sure = |fit: Vec<(f32, a11y::Node)>| fit.into_iter().next().filter(|f| f.0 >= 100.0).map(|f| f.1);
            // What only comes once something was looked for may be an offer to make it, or say that there is none.
            let real = |name: &str| wrote.is_none() || listed.contains(&clip(name, 40)) || matching::norm(name).starts_with(&matching::norm(text));
            partly.extend(fit.iter().filter(|f| f.0 < 100.0 && real(&f.1.name)).map(|f| f.1.name.clone()));
            if let Some(o) = sure(fit) {
                if let Some(q) = gate::press(&o.name)
                    && self.weigh(q, "in the app you are using").await?
                {
                    began = Instant::now();
                }
                // While it is still unfolding a click would go by it.
                self.calmed().await;
                self.looked().await;
                // It may have closed meanwhile, or the user gone to another window: then what stands there now is something else.
                self.known_front().await?;
                if let Some(o) = sure(a.choice(&want, &before, n)) {
                    // GTK's entries say that they can be pressed by themselves, and nothing comes of it. They lose a click where the pointer wasn't yet.
                    let at = o.area.unwrap_or_default();
                    if !n.web {
                        let _h = self.hands.lock().await;
                        d.hover(at[0] + at[2] / 2.0, at[1] + at[3] / 2.0).await?;
                        tokio::time::sleep(Duration::from_millis(60)).await;
                    }
                    self.tap(at).await?;
                    break o.name;
                }
            }
            // Firefox only says what a list has once it is open, Qt shows it in a window of its own, and Chrome doesn't tell of entries that stand outside
            // the page: the keyboard goes to the entry there.
            let is_open = a.same(n).is_some_and(|n| n.has(a11y::EXPANDED));
            let apart = qt && is_open;
            let far = n.web && is_open && began.elapsed() > Duration::from_millis(300);
            let all = if apart { a.choices(n).await.1 } else if far && !known.is_empty() { known.clone() } else if told { vec![] } else { a.unfolded(&before).await };
            if apart || !all.is_empty() {
                let best = which(&all);
                let Ok(Some(best)) = best else {
                    self.known_front().await?;
                    d.key("Escape").await?;
                    best?;
                    bail!("\"{}\" has no \"{text}\"; it has {}", n.name, matching::nearest(text, all.iter().map(String::as_str)).join(" | "));
                };
                let mut there = false;
                // By its letters, or step by step where the keyboard lacks them or another begins with the same.
                for steps in [false, true].into_iter().skip(!Desk::by_keys(&best) as usize) {
                    let h = self.hands.lock().await;
                    if steps {
                        self.known_front().await?;
                        d.key("Home").await?;
                        for _ in 0..all.iter().position(|o| *o == best).unwrap_or(0) {
                            d.key("Down").await?;
                        }
                    } else {
                        self.write(d, &best, false, None).await?;
                    }
                    drop(h);
                    let end = Instant::now() + Duration::from_millis(if steps { 1500 } else { 500 });
                    while !there && Instant::now() < end {
                        tokio::time::sleep(Duration::from_millis(20)).await;
                        self.looked().await;
                        there = a.at_entry(&best) || a.at_option(n, &best).await;
                    }
                    if there {
                        break;
                    }
                }
                let _h = self.hands.lock().await;
                self.known_front().await?;
                d.key(if there { "Enter" } else { "Escape" }).await?;
                if !there {
                    bail!("\"{}\" was opened but would not go to \"{best}\", so nothing was chosen", n.name);
                }
                known = all;
                break best;
            }
            // In a window that has just come the first click may go by it.
            if qt
                && tried.is_none_or(|t| t.elapsed() > Duration::from_millis(600))
                && let Some(b) = a.same(n).and_then(|n| n.area)
            {
                tried = Some(Instant::now());
                self.tap(b).await?;
            }
            // Some have a field to look in once they are open.
            if wrote.is_none() && began.elapsed() > Duration::from_millis(300) && let Some(f) = a.focused_field().filter(|f| !before.contains(&f.at)) {
                listed = a.fresh(&before);
                let _h = self.hands.lock().await;
                self.write(d, text, false, Some(&f)).await?;
                (began, wrote) = (Instant::now(), Some(f.name));
            }
            // A long one has only those that are in view: on to its end, and then from its start.
            let now = (a.fresh(&before), a.keyboard());
            let long = list && now.0.len() > 7;
            if !partly.is_empty() && want == text && if long { turned >= 40 } else { began.elapsed() > Duration::from_millis(300) } {
                if let Some(one) = which(&partly)? {
                    (want, began, turned) = (one, Instant::now(), turned.min(20));
                }
                partly.clear();
            }
            // A busy app shows the next ones late: that it stays the same counts only after a while.
            if long && turned < 40 && began.elapsed() > Duration::from_millis(if turned == 0 { 300 } else if now == shown { 600 } else { 150 }) {
                if now == shown {
                    turned = if turned < 20 { 20 } else { 40 };
                }
                let _h = self.hands.lock().await;
                self.known_front().await?;
                d.key(if turned == 20 { "Home" } else { "Page_Down" }).await?;
                (turned, shown, began) = (turned + 1, now, Instant::now());
            }
            if began.elapsed() > Duration::from_millis(wait.min(2000)) {
                // What it opened is a place to write in, and nothing to choose from.
                let mut has: Vec<String> = a.fresh(&before);
                has.truncate(12);
                if let (Some(f), false) = (&wrote, list) {
                    return Ok(Some(format!("opened \"{}\" and typed into \"{f}\" there, but nothing was chosen{}", n.name, if has.is_empty() { String::new() } else { format!("; it has {}", has.join(" | ")) })));
                }
                if !open && (!has.is_empty() || a.same(n).is_some_and(|n| n.has(a11y::EXPANDED))) {
                    let _h = self.hands.lock().await;
                    self.known_front().await?;
                    d.key("Escape").await?;
                }
                bail!("\"{}\" was opened and has no \"{text}\"{}", n.name, if has.is_empty() { String::new() } else { format!("; it has {}", has.join(" | ")) });
            }
            tokio::time::sleep(Duration::from_millis(30)).await;
        };
        if list {
            let end = Instant::now() + Duration::from_millis(if again { 500 } else { 800 });
            loop {
                self.looked().await;
                let Some(now) = a.same(n) else { break };
                let is = matching::norm(&now.value);
                let other = is != matching::norm(&o) && known.iter().any(|k| matching::norm(k) == is);
                // Some say something shorter than what was chosen; that it is another than before is enough, but not where that is another of its entries.
                if now.value.is_empty() || is == matching::norm(&o) || now.value != had && !other {
                    break;
                }
                if Instant::now() > end {
                    // Where several can be chosen it may say the same as before, and a second time would take it back.
                    let taken = if known.is_empty() { a.taken(&o, &before) } else { Some(a.choices(n).await.0 == o) };
                    if taken == Some(true) {
                        break;
                    }
                    // It went by while the list was still opening: nothing is changed, so it can be done once more.
                    if again && now.value == had && (taken == Some(false) || taken.is_none() && !n.web) {
                        return Box::pin(self.choose(a, &now, text, wait, false)).await;
                    }
                    bail!("\"{o}\" was chosen, but \"{}\" is at \"{}\"", now.name, now.value);
                }
                tokio::time::sleep(Duration::from_millis(30)).await;
            }
        }
        chose(&o)
    }

    /// Types where the keyboard is, as long as it stays there: the user may go to another window at any moment, and the rest is not for that one.
    /// What is pasted is looked for in the field `into`; returned is what there is to say about that.
    async fn write(&self, d: &Desk, text: &str, terminal: bool, into: Option<&a11y::Node>) -> Result<&'static str> {
        if !Desk::by_keys(text) {
            self.known_front().await?;
            let was = match (&self.a11y, into) {
                (Some(a), Some(n)) => a.contents(n).await.map(|was| (a, n, was)),
                _ => None,
            };
            // Where it can be seen to arrive the clipboard is given back at once, and there is time to wait for that.
            d.write(text, terminal, if was.is_some() { Duration::from_secs(20) } else { unseen_keep() }).await?;
            let Some((a, n, was)) = was else { return Ok("; whether it arrived can't be seen from here, so check that") };
            let end = Instant::now() + Duration::from_millis(1000);
            while !a.contents(n).await.is_some_and(|now| went_in(&was, &now, text)) {
                if Instant::now() > end {
                    return Ok("; it isn't to be seen there, so check that it arrived");
                }
                tokio::time::sleep(Duration::from_millis(15)).await;
            }
            d.arrived().await;
            return Ok("");
        }
        for at in (0..text.len()).step_by(4) {
            self.known_front().await.map_err(|e| if at == 0 { e } else { anyhow!("of \"{text}\" only \"{}\" was typed, then: {e}", &text[..at]) })?;
            d.write(&text[at..text.len().min(at + 4)], terminal, Duration::ZERO).await?;
        }
        Ok("")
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
        let over = held(&self.windows().await);
        crate::keys::parse(chord)?;
        let enter = ["enter", "return", "ctrl+enter"].iter().any(|k| chord.eq_ignore_ascii_case(k));
        if enter {
            let field = if desk {
                self.a11y.as_ref().and_then(|a| a.first_field()).map(|n| n.name).unwrap_or_default()
            } else {
                self.browser().await?.eval("__dive.target('focused')").await.map(|v| s(&v, "name").to_string()).unwrap_or_default()
            };
            if let Some(q) = gate::enter(&field, "").or(gate::press(&field)) {
                self.right_one(&field, desk).await?;
                self.weigh(q, &field).await?;
            }
        }
        let hands = self.hands.lock().await;
        for i in 0..times.max(1) {
            if desk && !over {
                let there = if enter { self.may_enter().await } else { self.known_front().await.map(|_| ()) };
                there.map_err(|e| if i == 0 { e } else { anyhow!("{chord} was pressed {i} of {times} times, then: {e}") })?;
            }
            match &self.desk {
                Some(d) if desk || over || crate::system::for_the_desktop(chord) => d.key(chord).await?,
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
        drop(hands);
        // What it knows from other computers may do nothing on this one, and would pass for done.
        match crate::system::bound(chord).await {
            Some(what) => {
                let what = what?;
                let open = async || held(&self.windows().await);
                let end = Instant::now() + Duration::from_millis(300);
                let mut opened = !over && open().await;
                while !over && !opened && Instant::now() < end && let Some(d) = &self.desk {
                    d.news(Duration::from_millis(100)).await;
                    opened = open().await;
                }
                Ok(format!("pressed {chord} ({what}){}", if opened { OVER } else { "" }))
            }
            None => Ok(format!("pressed {chord}")),
        }
    }

    /// Zoom, tabs, find: the browser itself answers these, and only to a real keyboard.
    async fn browser_key(&self, b: &Browser, d: Option<&Arc<Desk>>, chord: &str) -> Result<()> {
        let d = d.ok_or_else(|| anyhow!("{chord} needs the desktop"))?;
        b.focus_page().await?;
        if b.eval("document.hasFocus()").await? != true {
            let title = b.active()?.title;
            let w = self.windows().await.into_iter().find(|w| !title.is_empty() && s(w, "title").starts_with(&title)).and_then(|w| w["id"].as_u64());
            if let Some(id) = w {
                self.raise(id).await?;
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
            let words = to.filter(|t| !["top", "bottom"].contains(&t.to_lowercase().as_str())).or(Some(on).filter(|o| !o.is_empty() && self.point(o).is_none()));
            let all = self.windows().await;
            // By screens in a window that isn't a page there is only the wheel.
            let plain = words.is_none() && to.is_none() && front(&all).is_some_and(|w| self.a11y.as_ref().is_some_and(|a| a.plain(w)));
            // Where the window can't be read the wheel and the keys still do.
            if let Some(a) = if plain { None } else { self.looked().await } {
                if let Some(w) = words {
                    return if a.reach(w).await { Ok(format!("\"{w}\" is in view")) } else { bail!("nothing called \"{w}\" to scroll to in this window") };
                }
                if to.is_none() && a.paged() && let Some(went) = a.turn(by).await {
                    return Ok(if went.abs() < 0.01 { format!("already at the {}, nothing moved", if by > 0.0 { "end" } else { "top" }) } else { format!("scrolled {went:.1} screens") });
                }
            } else if let Some(w) = words {
                bail!("this window can't be read, so there's no scrolling to \"{w}\" in it; scroll by screens and go by the picture");
            }
            let _h = self.hands.lock().await;
            match to {
                Some(t) if t.eq_ignore_ascii_case("top") => d.key("ctrl+Home").await?,
                Some(t) if t.eq_ignore_ascii_case("bottom") => d.key("ctrl+End").await?,
                _ => {
                    let f = front(&all).map(|w| ["x", "y", "w", "h"].map(|k| w[k].as_f64().unwrap_or(0.0))).unwrap_or([0.0, 0.0, d.size().0 as f64, d.size().1 as f64]);
                    let aim = d.aim.lock().unwrap().filter(|p| p.0 >= f[0] && p.0 < f[0] + f[2] && p.1 >= f[1] && p.1 < f[1] + f[3]);
                    let at = self.point(on).or(aim).unwrap_or((f[0] + f[2] / 2.0, f[1] + f[3] / 2.0));
                    self.cursor(at.0, at.1, "scroll");
                    self.clear_way(&[at]).await;
                    self.arrive().await;
                    d.wheel(at, (by * 8.0).round() as i32, false).await?
                }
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
            let _ = tokio::time::timeout(Duration::from_millis(400), b.eval("__dive.felt()")).await;
        }
    }

    /// One line drawn through all places without letting go, at a speed that can be watched and that apps can follow.
    async fn line(&self, places: &[String]) -> Result<String> {
        let d = self.desk.clone().ok_or_else(|| anyhow!("no desktop control here"))?;
        let all = places.iter().map(|t| self.point(t).ok_or_else(|| anyhow!("a line goes through places like '640,400'; \"{t}\" is none"))).collect::<Result<Vec<_>>>()?;
        let (Some(&a), Some(&b)) = (all.first(), all.last().filter(|_| all.len() > 1)) else { bail!("a line needs two places or more") };
        self.confirm(format!("Draw a line from {},{} to {},{}", a.0, a.1, b.0, b.1), "it can't be told what is there").await?;
        let _h = self.hands.lock().await;
        let _ = d.frames().await;
        if let Some(now) = self.glance() {
            self.pressed.lock().unwrap().drags.push(([a, b], now));
        }
        let path = along(&all);
        self.cursor(a.0, a.1, "drag");
        self.clear_way(&path).await;
        self.arrive().await;
        let line = path.clone();
        // On its own, so a halt can't leave the button held down.
        let mut hand = tokio::spawn(async move { d.stroke(line).await });
        let began = Instant::now();
        loop {
            tokio::select! {
                r = &mut hand => break r??,
                _ = tokio::time::sleep(Duration::from_millis(50)) => {
                    let at = path[(began.elapsed().as_millis() as usize / crate::desk::STEP_MS as usize).min(path.len() - 1)];
                    self.cursor(at.0, at.1, "drag");
                }
            }
        }
        self.cursor(b.0, b.1, "drag");
        Ok(format!("drew a line through {} places", all.len()))
    }

    /// Where one end of a drag is on the screen, and what to call it: a place, or a thing by its name.
    async fn drag_end(&self, on: &str, desk: bool, wait: u64) -> Result<((f64, f64), String)> {
        if let Some(p) = self.point(on) {
            return Ok((p, on.into()));
        }
        if !desk {
            let v = self.web_target(on, wait).await?;
            if v["went"] == true {
                bail!("\"{}\" had to be brought into view, so a place on the page is another one now and nothing was dragged; look again and give it anew", s(&v, "name"));
            }
            return Ok((Self::screen(&v), format!("\"{}\"", s(&v, "name"))));
        }
        let n = self.desk_node(on, wait).await?;
        let b = n.area.ok_or_else(|| anyhow!("it isn't known where \"{}\" is", n.name))?;
        Ok(((b[0] + b[2] / 2.0, b[1] + b[3] / 2.0), format!("\"{}\"", n.name)))
    }

    async fn drag(&self, from: &str, to: &str, wait: u64) -> Result<String> {
        if self.point(from).is_some() {
            self.confirm(format!("Drag from {from} to {to}"), "it can't be told what is there").await?;
        }
        let _h = self.hands.lock().await;
        if let (Some(a), Some(b)) = (self.point(from), self.point(to)) {
            match &self.desk {
                Some(d) => {
                    let page = self.arm(1).await;
                    self.drag_by(d, a, b).await?;
                    Self::felt(page).await
                }
                None => self.browser().await?.drag(a, b).await?,
            }
            return Ok("dragged".into());
        }
        let desk = self.here().await == Place::Desk;
        if desk || self.point(from).or(self.point(to)).is_some() {
            let d = self.desk.clone().ok_or_else(|| anyhow!("no desktop control here"))?;
            let before = self.a11y.as_ref().map(|a| a.scrolls());
            let ((p, a), (q, b)) = (self.drag_end(from, desk, wait).await?, self.drag_end(to, desk, wait).await?);
            if let Some(place) = [from, to].into_iter().find(|e| self.point(e).is_some())
                && self.a11y.as_ref().map(|a| a.scrolls()) != before
            {
                bail!("the other end had to be brought into view, so {place} is another place now and nothing was dragged; look again and give it anew");
            }
            self.drag_by(&d, p, q).await?;
            return Ok(format!("dragged {a} to {b}"));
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

    /// The other windows, and the tabs of the user's browser, which nothing else tells of while another window covers them.
    pub async fn also_open(&self) -> String {
        match self.at_hand(|w| w.open.clone()).await.flatten() {
            Some(t) => t,
            None => self.open_beside(&self.windows().await).await,
        }
    }

    pub async fn windows_beside(&self) -> String {
        beside(&self.windows().await)
    }

    async fn open_beside(&self, all: &[Value]) -> String {
        let tabs = tokio::time::timeout(Duration::from_millis(900), self.their_tabs(all)).await.unwrap_or_default();
        let mut t = beside(all);
        if !tabs.is_empty() {
            t += &format!("\n(Tabs in their browser: {}. tab('words of its title') goes to one, from any window.)", tabs.iter().take(20).map(|t| format!("\"{}\"", clip(t, 40))).collect::<Vec<_>>().join(", "));
        }
        t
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
        if self.here().await == Place::Desk {
            let Some(a) = &self.a11y else { return Ok(None) };
            a.look(&self.others().await, None).await?;
            return Ok(a.every().await.map(Into::into));
        }
        let Some(b) = self.browser_ready() else { return Ok(None) };
        b.ready(Duration::from_secs(4)).await;
        b.eval("__dive.every()").await.map(Some)
    }

    /// The same for any window, which stays where it is.
    pub async fn look_at(&self, who: &str, full: bool, max: usize, which: Option<&str>) -> Result<String> {
        if who == "program" && which.is_none() {
            self.back_to_work().await;
        }
        self.describe(who, full, max, which, None).await
    }

    /// `seen`: what the window in use says, if it has just been read.
    async fn describe(&self, who: &str, full: bool, max: usize, which: Option<&str>, seen: Option<Seen>) -> Result<String> {
        let told = self.describe_now(who, full, max, which, seen).await;
        // Taken after the reading: what came meanwhile counts as seen, and is waited past rather than for.
        if who != "hub" && which.is_none() {
            *self.seen.lock().unwrap() = self.glance();
        }
        told
    }

    async fn describe_now(&self, who: &str, full: bool, max: usize, which: Option<&str>, seen: Option<Seen>) -> Result<String> {
        if let Some(w) = which {
            let a = self.a11y.as_ref().ok_or_else(|| anyhow!("desktop apps can't be read here"))?;
            let l = a.look(&self.windows().await, Some(w)).await?;
            return Ok(self.delta(who, &format!("{} — {} [behind; using its controls by number brings it to the front]", l.app, l.title), if who == "program" { l.flat } else { l.text }, full, max));
        }
        // The hub looks for itself, also in the middle of a long program: what the model is still to be told stays for the model.
        let aside = who == "hub";
        if !aside {
            self.unseen.store(false, Ordering::Relaxed);
            self.blind.store(false, Ordering::Relaxed);
            self.pictorial.store(false, Ordering::Relaxed);
        }
        let said = self.browser_ready().map(|b| if aside { b.saying() } else { b.said() }).unwrap_or_default();
        // Programs wait for words to come up, and what was read ahead would never tell them.
        let seen = if seen.is_none() && !matches!(who, "program" | "ctl") { self.seen_ahead().await } else { seen };
        if seen.is_some() || self.here().await == Place::Desk {
            let a = self.a11y.as_ref().unwrap();
            let Seen { windows: w, look, drawn } = match seen {
                Some(s) => s,
                None => self.read_front(a).await,
            };
            if let Some(look) = look {
                let drawn = drawn.unwrap_or_else(|| self.undescribed(&look));
                let l = look.window;
                *self.names.lock().unwrap() = a.names();
                if let Some(b) = self.browser_ready() {
                    b.named().await;
                }
                let behind = self.browser_ready().and_then(|b| b.active().ok()).filter(|t| t.url != "about:blank").map(|t| format!(" [your own browser is behind it, on \"{}\"]", t.title)).unwrap_or_default();
                if !aside {
                    self.blind.store(l.mute || l.flat.len() < 4, Ordering::Relaxed);
                    self.pictorial.store(l.pictorial, Ordering::Relaxed);
                }
                if l.flat.len() > 1 || l.page.at.is_some() {
                    let mut head = format!("{} — {}", l.app, l.title);
                    let p = &l.page;
                    if !p.url.is_empty() {
                        head = format!("{} — {} [in the user's {}]", l.title, p.url.chars().take(140).collect::<String>(), l.app);
                    }
                    if p.tabs.len() > 1 {
                        let all: Vec<String> = p.tabs.iter().take(20).enumerate().map(|(n, t)| format!("{} {}", n + 1, t.1.chars().take(28).collect::<String>())).collect();
                        head += &format!(" [tab {} of {}: {}]", p.tab + 1, p.tabs.len(), all.join(" | "));
                    }
                    self.seen_tab(p);
                    if let Some((_, w)) = (who == "lead").then(|| self.left(&w, None)).flatten() {
                        head += &format!(" [what you were working in is behind this: \"{}\"]", clip(&w, 60));
                    }
                    if let Some((long, above)) = p.screens.filter(|s| s.0 > 1.2) {
                        head += &format!(" [screen {:.1} of {long:.1}]", above + 1.0);
                    }
                    if p.busy {
                        head += " [still loading]";
                    }
                    let mut lines = if who == "program" { l.flat } else { l.text };
                    if let Some(([x, y, w, h], share)) = drawn {
                        if share > 0.1 {
                            lines.push(format!("(something is drawn at [{x:.0},{y:.0},{w:.0},{h:.0}] of which nothing can be read: see the picture)"));
                        }
                        if !aside && (share > 0.1 || share > 0.01 && a.silent()) {
                            self.pictorial.store(true, Ordering::Relaxed);
                        }
                    }
                    return Ok(self.delta(who, &(head + &behind), lines, full, max));
                }
            }
            // Never another window's text in its place.
            if let Some(f) = w.iter().find(|w| w["focused"] == true) {
                self.names.lock().unwrap().clear();
                if !aside {
                    self.blind.store(true, Ordering::Relaxed);
                }
                return Ok(format!("{} — {}\n(This window can't be read as text: go by the picture, click places, use the keyboard.)", s(f, "app"), s(f, "title")));
            }
        }
        let Some(b) = self.browser_ready() else { return Ok("Nothing is open yet.".into()) };
        b.ready(Duration::from_secs(4)).await;
        let v = b.eval(&format!("__dive.look({{max:{max},aside:{aside}}})")).await?;
        let texts = |v: &Value| v.as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect::<Vec<_>>();
        let mut names = vec![];
        // For programs a line for each thing; for the model as it belongs together.
        let mut read = |v: &Value| {
            let flat = texts(&v["lines"]);
            names.extend(flat.iter().filter(|l| !l.starts_with(['-', '#'])).filter_map(|l| l.split('"').nth(1)).filter(|n| n.len() > 1 && n.len() < 40).map(String::from));
            match serde_json::from_value::<Vec<crate::scene::Piece>>(v["pieces"].clone()) {
                Ok(p) if who != "program" && !p.is_empty() => [crate::scene::lines(p), texts(&v["notes"])].concat(),
                _ => flat,
            }
        };
        let mut lines = read(&v);
        if who == "program" {
            lines.extend(texts(&v["nameless"]));
        }
        if !aside {
            self.pictorial.store(v["drawn"].as_f64().unwrap_or(0.0) > 0.2, Ordering::Relaxed);
        }
        let mut max = max;
        if v["frames"].as_u64().unwrap_or(0) > 0 {
            let (w, h) = (v["w"].as_f64().unwrap_or(0.0), v["h"].as_f64().unwrap_or(0.0));
            let frames = b.frames(w, h, false).await;
            let inside = format!("__dive.look({{max:40,aside:{aside}}})");
            for r in futures_util::future::join_all(frames.iter().map(|f| b.eval_frame(f, w, h, &inside))).await.into_iter().flatten() {
                let inside = read(&r);
                if !inside.is_empty() {
                    lines.push(format!("[in a frame from {}]", gate::host(s(&r, "url"))));
                    max += inside.len() + 1;
                    lines.extend(inside);
                }
            }
        }
        lines.extend(said.iter().map(|t| format!("- the page put up a message box: \"{t}\"")));
        *self.names.lock().unwrap() = names;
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
        if self.unanswered(&b) && self.over().elapsed() >= crate::change::LOADS {
            head += " [still loading]";
        }
        if let Some(m) = v["media"].as_object() {
            head += &format!(" [video {}s of {}s{}]", m["t"], m["d"], if m["paused"] == true { ", paused" } else { ", playing" });
        }
        Ok(self.delta(who, &head, lines, full, max))
    }

    /// This worker has forgotten what it saw, so the next look tells it all.
    pub fn forget(&self, who: &str) {
        self.scenes.lock().unwrap().remove(who);
    }

    /// Only what changed since this worker's last look, when that is shorter.
    fn delta(&self, who: &str, head: &str, mut lines: Vec<String>, full: bool, max: usize) -> String {
        lines.splice(0..0, self.panel_lines());
        let key = head.split(" [").next().unwrap_or(head).to_string();
        let old = self.scenes.lock().unwrap().insert(who.into(), (key.clone(), lines.clone()));
        let news = |n: usize| if who != "hub" { self.news.store(n, Ordering::Relaxed) };
        news(lines.len());
        if !full
            && let Some((k, o)) = old
            && k == key
        {
            let (add, gone) = self::news(&o, &lines);
            news(add.iter().filter(|l| l.starts_with('+')).count() + gone.len());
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

    /// Nobody will ask what came of the last action.
    pub fn unwatch(&self) {
        *self.view.lock().unwrap() = None;
    }

    /// Until what the last action has begun in the user's window has come to rest, before a program reads what came of it.
    pub async fn calmed(&self) {
        if *self.place.lock().unwrap() != Place::Desk {
            return;
        }
        match self.followed() {
            Some(v) => drop(v.calm(self.over(), Duration::from_millis(1100)).await),
            None => tokio::time::sleep(Duration::from_millis(300)).await,
        }
    }

    /// When the last action was over.
    fn over(&self) -> Instant {
        self.ended.lock().unwrap().unwrap_or_else(Instant::now)
    }

    /// The screen as it is once what was done has come to rest, and a picture of it if one is wanted (Some; of an area, if given).
    pub async fn outcome(&self, who: &str, max: usize, shot: Option<Option<[i32; 4]>>) -> (Result<String>, Option<Result<(String, Vec<u8>)>>) {
        // Read since the last thing that was done, so the work is still where it was.
        let ahead = self.at_hand(|w| self.at_work(&w.seen.windows)).await == Some(true);
        if !ahead {
            self.back_to_work().await;
        }
        // Without an action since, the screen is only followed while it is being read.
        let view = self.view.lock().unwrap().clone().filter(|v| v.lives()).or_else(|| self.watch());
        if std::env::var_os("DIVE_DEBUG").is_some() {
            // For bench/kinds.py: what still moves after the look.
            tokio::spawn({ let v = view.clone(); async move { tokio::time::sleep(Duration::from_secs(5)).await; drop(v) } });
        }
        let (Some(v), Some(a), true) = (view, &self.a11y, ahead || self.here().await == Place::Desk) else {
            self.settle().await;
            let seen = self.look(who, false, max).await;
            return (seen, match shot { Some(area) => { self.still().await; Some(self.screenshot(area).await) } None => None });
        };
        let end = Instant::now() + Duration::from_millis(1100);
        let (mut most, was, mut missed) = (900, a.worded(), None);
        loop {
            let t = Instant::now();
            let calm = v.calm(self.over(), Duration::from_millis(most)).await;
            let began = Instant::now();
            crate::mark("calm");
            let m = v.now();
            let words = async {
                match if missed.is_none() { self.seen_ahead().await } else { None } {
                    Some(s) => s,
                    None => self.read_front(a).await,
                }
            };
            let (seen, picture) = tokio::join!(words, async { Some(self.screenshot(shot?).await) });
            crate::debug(&format!("outcome: rest {} ms ({calm}, {:.4} different, moved {} ms ago, done {} ms ago), look {} ms", (began - t).as_millis(), m.far, (began - m.since).as_millis(), (began - self.over()).as_millis(), began.elapsed().as_millis()));
            // It moved on while it was being read: what was read may be half of the one and half of the other.
            if calm && v.now().faint > began && Instant::now() < end {
                continue;
            }
            if seen.look.as_ref().is_some_and(|l| self.lost(&was, l) == Some(true)) && missed.get_or_insert_with(Instant::now).elapsed() < Duration::from_millis(400) {
                tokio::time::sleep(Duration::from_millis(40)).await;
                continue;
            }
            let told = self.describe(who, false, max, None, Some(seen)).await;
            // Seen to change and still changing, and not a word of it: an app's text comes a little after its picture.
            if !calm && most == 900 && m.far > crate::change::NEW && told.as_ref().is_ok_and(|l| l.ends_with("\nnothing changed")) {
                most = 150;
                continue;
            }
            // Nobody looks at it again after this, so it isn't followed any longer.
            self.unwatch();
            return (told, picture);
        }
    }

    /// Whether the text of the last look says next to nothing of what has changed on the screen since the model last saw a picture of it.
    pub fn untold(&self) -> bool {
        if !self.sharp.load(Ordering::Relaxed) || self.news.load(Ordering::Relaxed) > 1 {
            return false;
        }
        let ours = self.avoid();
        match (self.glance(), &*self.pictured.lock().unwrap()) {
            (Some(now), Some(was)) => now.moved(was, &ours) > crate::change::NEW,
            (now, _) => now.is_some(),
        }
    }

    /// Whether the page of our own browser waits for an answer it asked for because of what was done.
    fn unanswered(&self, b: &Browser) -> bool {
        b.asked_since(self.over() - Duration::from_millis(400))
    }

    /// Lets the page finish reacting before it is described.
    pub async fn settle(&self) {
        if *self.place.lock().unwrap() == Place::Desk {
            let view = self.view.lock().unwrap().take().filter(|v| v.lives()).or_else(|| self.watch());
            if let Some(v) = view {
                v.calm(self.over(), Duration::from_millis(500)).await;
                return;
            }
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
        let settle = format!("__dive.settle({q},{m})");
        let _ = b.eval(&settle).await;
        // What it has asked for because of what was done is worth waiting for; what it asks for all the time, or for long, is not.
        let end = self.over() + crate::change::LOADS;
        if self.unanswered(&b) && Instant::now() < end {
            while self.unanswered(&b) && Instant::now() < end {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            let _ = b.eval(&settle).await;
        }
    }

    /// Waits for `max`. A `guess` at how long something takes to show ends sooner: once that has come and is at rest.
    /// `done` is what it follows: an action, "wait" for something that has been seen to come, "start" at the head of a program, or None.
    pub async fn pause(&self, max: Duration, done: Option<&str>, guess: bool) {
        let rest = async {
            let quiet = match done {
                _ if !guess => return std::future::pending().await,
                // A command left running says nothing on the screen of how far it is.
                Some("start") | None if !self.commands.lock().unwrap().is_empty() => return std::future::pending().await,
                // So long a wait is for a job: over only once it has been seen at work and then done.
                _ if max > LONG_WAIT => return self.worked().await,
                Some("click" | "press" | "key" | "open" | "back" | "forward" | "tab" | "scroll" | "hover" | "drag") => 150,
                // Pages look things up a moment after the last letter.
                Some("type" | "paste") => 400,
                // What was waited for is there: the rest of it follows.
                Some("wait") => return self.comes(None, false).await,
                // It has looked and wants more: that is something that wasn't there when it did.
                Some("start") => {
                    let seen = self.seen.lock().unwrap().clone();
                    return self.comes(seen, true).await;
                }
                _ => return self.comes(None, true).await,
            };
            if *self.place.lock().unwrap() == Place::Desk {
                let view = self.view.lock().unwrap().clone();
                if let Some(v) = view.filter(|v| done != Some("open") && v.lives()) {
                    return v.rest(self.over()).await;
                }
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
        *self.due.lock().unwrap() = Some(Instant::now() + max);
        let _ = tokio::time::timeout(max, rest).await;
    }

    /// Until the screen is at rest; with `new`, only once it also differs from how it looked `before` (None: now) by more than a clock or a mark.
    async fn comes(&self, before: Option<Glance>, new: bool) {
        let Some(f) = (match &self.desk { Some(d) => d.frames().await.ok(), None => None }) else { return std::future::pending().await };
        let before = Some(before.unwrap_or_else(|| Glance::take(&f, self.desk.as_ref().map_or(1.0, |d| d.dense()), &mut vec![])));
        // A page that is busy doesn't answer; then all of the window counts.
        let bars = tokio::time::timeout(Duration::from_millis(300), self.above_page()).await.ok().flatten();
        let Some(mut v) = self.watching(before.clone(), bars).await else { return std::future::pending().await };
        loop {
            tokio::time::sleep(Duration::from_millis(12)).await;
            self.desk.as_ref().inspect(|d| d.needed());
            let m = v.now();
            if (!new || m.far > crate::change::NEW / 10.0) && m.any.elapsed() >= m.quiet() {
                return;
            }
            // The capture may be begun anew, as it is just after its first start.
            if !v.lives() {
                let Some(again) = self.watching(before.clone(), bars).await else { return std::future::pending().await };
                v = again;
            }
        }
    }

    /// Until something that went on for a while on the screen, such as a page coming in or an answer being written, has stopped and stayed so.
    /// What never moves says nothing of how far a job is, and what never stops isn't over.
    async fn worked(&self) {
        let Some(mut v) = self.watching(None, None).await else { return std::future::pending().await };
        let (mut at, mut run) = (v.now().any, None::<(Instant, Instant)>);
        loop {
            tokio::time::sleep(Duration::from_millis(100)).await;
            self.desk.as_ref().inspect(|d| d.needed());
            if !v.lives() {
                // It only follows for a while.
                let Some(again) = self.watching(None, None).await else { return std::future::pending().await };
                at = again.now().any;
                v = again;
            }
            // A sign that turns while the job is on moves by itself: here that counts.
            let moved = v.now().any;
            if moved != at {
                at = moved;
                run = Some(run.filter(|r| moved - r.1 < Duration::from_secs(1)).map_or((moved, moved), |r| (r.0, moved)));
            }
            if run.is_some_and(|r| r.1 - r.0 >= Duration::from_secs(2) && r.1.elapsed() >= Duration::from_secs(3)) {
                // What plays is waited for in full, also where its picture stands still.
                if let Some(d) = &self.desk && crate::system::playing(&d.bus).await {
                    return std::future::pending().await;
                }
                return;
            }
        }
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
        // What never rests, like a video, is taken as it is.
        let end = Instant::now() + Duration::from_millis(700);
        while let Some(left) = Duration::from_millis(110).checked_sub(self.rested(&f)).filter(|_| Instant::now() < end) {
            tokio::time::sleep(left.max(Duration::from_millis(5))).await;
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
                // Words they haven't read stay, unless it was they who asked for something since.
                self.show(json!({"t": "erase", "keep": !self.spoken_to()}));
            }
        }
    }

    /// Adds one shape to the drawing `id`. Shapes are drawn one by one, as soon as each is known.
    pub async fn stroke(&self, id: &str, shape: Value, ttl: &Value) -> Result<()> {
        let shape = self.place_shape(shape).await?;
        // And to draw it.
        self.pointer.lock().unwrap().to = None;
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
        if let Some(px) = place::size(&sh["size"]) {
            sh["size"] = px.into();
        }
        // Text may be placed as words are: `at` a point, a part of the screen, a control; [x,y,w,h] also says how wide.
        if sh["k"] == "text" && sh["x"].is_null() && !sh["at"].is_null() {
            let (x, y) = match self.wish(&sh["at"]).await {
                Some(place::Wish::At(x, y) | place::Wish::Near(x, y)) => (x, y),
                Some(place::Wish::Beside([x, y, w, _])) => (x + w + 10.0, y),
                Some(place::Wish::Within([x, y, w, _])) => {
                    sh["w"] = w.into();
                    (x, y)
                }
                Some(place::Wish::Side { x, y, screen }) => (16.0 + x * (screen.0 - 32.0), 16.0 + y * (screen.1 - 90.0)),
                None => bail!("there is no {} on the screen to write by", sh["at"]),
            };
            (sh["x"], sh["y"]) = (x.into(), y.into());
        }
        if sh["k"] == "grid" {
            let (rows, cols) = (num(&sh, "rows").unwrap_or(3.0).clamp(1.0, 40.0), num(&sh, "cols").unwrap_or(3.0).clamp(1.0, 40.0));
            let (sw, sh_) = self.desk.as_ref().map_or((1280.0, 800.0), |d| (d.size().0 as f64, d.size().1 as f64));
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
        let (_, jpeg) = self.grab(None, f64::MAX, Kind::Jpeg(92)).await?;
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
        let Some(f) = (if area.is_none() { self.frames().await.ok() } else { None }) else { return self.grab(area, self.wide(), self.kind()).await };
        // One that is being made just now of the same screen will do as well.
        if self.ready.drawn.lock().unwrap().as_ref().is_some_and(|t| self.same(t, FRESH)) {
            drop(self.ready.drawing.lock().await);
        }
        let have = self.ready.large.lock().unwrap().clone().filter(|s| self.same(&s.then, FRESH));
        let s = match have {
            Some(s) => s,
            None => self.shoot(f, self.wide(), self.kind()).await?,
        };
        crate::mark("encoded");
        self.given(&s.view);
        Ok((s.view.told() + &s.moving.as_ref().map_or(String::new(), |m| format!("; {m}")), s.picture.to_vec()))
    }

    /// As wide as the screen where the model takes it like that, so that a place in the picture is that place on the screen.
    fn wide(&self) -> f64 {
        self.desk.as_ref().filter(|_| self.sharp.load(Ordering::Relaxed)).map_or(1280.0, |d| (d.size().0 as f64).min(1920.0))
    }

    /// The whole screen, small: enough to see how it is laid out where its text says what is there. With it the model begins its program
    /// at once far more often than with the text alone, and it is soon sent.
    pub async fn sketch(&self) -> Result<(String, Vec<u8>)> {
        let Ok(f) = self.frames().await else { return self.grab(None, self.wide() / 2.0, Kind::Webp).await };
        let s = self.small(f).await?;
        let (v, p) = (&s.view, &s.picture);
        self.given(v);
        crate::mark("sketch");
        Ok((v.told(), p.to_vec()))
    }

    /// The small picture of the screen as it is this moment: the one that is ready, unless anything but our own icon has changed since it was made.
    async fn small(&self, f: Arc<Frames>) -> Result<Arc<Shot>> {
        let mut small = self.small.lock().await;
        let have = self.ready.small.lock().unwrap().clone();
        if let Some(s) = have.filter(|s| self.same(&s.then, FRESH)) {
            return Ok(s);
        }
        let mut then = self.then(Default::default());
        let mut v = self.view(f, None, self.wide() / 2.0).await?;
        then.tiles = v.tiles.clone();
        let (rgb, w, h) = (std::mem::take(&mut v.rgb), v.w, v.h);
        let (rgb, p) = tokio::task::spawn_blocking(move || Kind::Webp.encode(&rgb, w as u32, h as u32).map(|p| (rgb, Arc::new(p)))).await??;
        small.put(rgb, then.at, p.clone());
        let s = Arc::new(Shot { then, view: v, picture: p, moving: None });
        *self.ready.small.lock().unwrap() = Some(s.clone());
        Ok(s)
    }

    /// What the screen showed over the last seconds, as far as it was looked at: up to three small pictures, and the one of now.
    pub async fn past(&self, secs: f64) -> Result<(String, Vec<u8>)> {
        let from = Instant::now().checked_sub(Duration::from_secs_f64(secs.clamp(0.5, 60.0))).ok_or_else(|| anyhow!("no pictures of that time"))?;
        let now = self.small(self.frames().await?).await?.picture.clone();
        let before = self.small.lock().await.since(from, 3);
        let when: Vec<String> = before.iter().map(|b| format!("{:.1} s ago", b.0.elapsed().as_secs_f64())).chain(["now".into()]).collect();
        let kind = self.kind();
        let picture = tokio::task::spawn_blocking(move || {
            let all: Vec<_> = before.into_iter().map(|b| b.1).chain([now]).collect();
            let (rgb, w, h) = picture::sheet(&all).ok_or_else(|| anyhow!("no pictures of that time"))?;
            kind.encode(&rgb, w, h)
        })
        .await??;
        Ok((format!("the screen as it came to be, left to right, then the row below: {}; for looking only, places are not to be read off it", when.join(", ")), picture))
    }

    /// How the last reflex program went, below the picture there is, if there is one: places in that stay where they are.
    pub async fn with_strip(&self, picture: Option<Result<(String, Vec<u8>)>>) -> Option<Result<(String, Vec<u8>)>> {
        let Some(s) = self.strip.lock().unwrap().take() else { return picture };
        let (told, over) = match picture {
            Some(Ok((n, p))) => (format!("{n}\nbelow it, {}", s.told), Some(p)),
            _ => (s.told.clone(), None),
        };
        let kind = self.kind();
        let made = tokio::task::spawn_blocking(move || {
            let (rgb, w, h) = match over.as_ref().map(|p| picture::below(p, (&s.rgb, s.w, s.h))) {
                Some(all) => all.ok_or_else(|| anyhow!("no picture"))?,
                None => (s.rgb, s.w, s.h),
            };
            kind.encode(&rgb, w as u32, h as u32)
        });
        Some(made.await.map_err(Into::into).and_then(|r| r).map(|p| (told, p)))
    }

    /// The same as a file any program opens.
    pub async fn photo(&self) -> Result<(String, Vec<u8>)> {
        self.grab(None, self.wide(), Kind::Jpeg(75)).await
    }

    fn kind(&self) -> Kind {
        if self.sharp.load(Ordering::Relaxed) { Kind::Webp } else { Kind::Jpeg(75) }
    }

    async fn frames(&self) -> Result<Arc<Frames>> {
        self.desk.as_ref().ok_or_else(|| anyhow!("no desktop control here"))?.frames().await
    }

    /// Part of the screen as it is this moment, or all of it, at most so wide.
    async fn view(&self, f: Arc<Frames>, area: Option<[i32; 4]>, widest: f64) -> Result<View> {
        // The area is given as windows count it, the frame has the screen's own pixels.
        let dense = self.desk.as_ref().map_or(1.0, |d| d.dense());
        // Apart, so that the window can be read meanwhile.
        Ok(tokio::task::spawn_blocking(move || {
            let mut px = vec![];
            let (w, h, _) = f.latest(&mut px);
            let [x, y, aw, ah] = area.map_or([0, 0, w as i32, h as i32], |a| a.map(|v| (v as f64 * dense).round() as i32));
            let (x, y) = (x.clamp(0, w as i32 - 1) as usize, y.clamp(0, h as i32 - 1) as usize);
            let (aw, ah) = ((aw.max(1) as usize).min(w - x), (ah.max(1) as usize).min(h - y));
            let step = (aw as f64 / widest).max(1.0);
            let (ow, oh) = ((aw as f64 / step) as usize, (ah as f64 / step) as usize);
            View { rgb: picture::shrink(&px, w, [x, y, aw, ah], step, [ow, oh]), w: ow, h: oh, area: [x, y, aw, ah], step, dense, glance: area.is_none().then(|| Glance::of(&px, w, dense)), tiles: Arc::new(if area.is_none() { Tiles::of(&px, w) } else { Tiles::default() }) }
        })
        .await?)
    }

    /// The model gets this one: the places it names are places in it.
    fn given(&self, v: &View) {
        *self.shot.lock().unwrap() = (v.area[0] as f64 / v.dense, v.area[1] as f64 / v.dense, v.step / v.dense);
        if v.glance.is_some() {
            self.pictured.lock().unwrap().clone_from(&v.glance);
        }
    }

    async fn grab(&self, area: Option<[i32; 4]>, widest: f64, kind: Kind) -> Result<(String, Vec<u8>)> {
        if let Ok(f) = self.frames().await {
            let v = self.view(f, area, widest).await?;
            crate::mark("frame");
            if widest < f64::MAX {
                self.given(&v);
            }
            let told = v.told();
            let p = tokio::task::spawn_blocking(move || kind.encode(&v.rgb, v.w as u32, v.h as u32)).await??;
            crate::mark("encoded");
            return Ok((told, p));
        }
        // Where there is a desktop a browser of our own would only come up in front of what is to be seen.
        if self.desk.is_some() {
            bail!("the screen can't be seen just now");
        }
        let b = self.browser().await?;
        Ok(("the browser page".into(), b.screenshot().await?))
    }

    /// Runs a shell command.
    pub async fn run(self: &Arc<Self>, cmd: &str) -> Result<String> {
        self.weigh("Run a command".into(), cmd).await?;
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
                        // The command can be over before the last of what it printed has been read.
                        if over.is_ok() {
                            let _ = tokio::time::timeout(Duration::from_millis(200), &mut reader).await;
                        }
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

    /// The play area for a reflex: the page's own area in the browser, else the whole screen. Without the page's first row: a bar of the browser's
    /// above it can draw its edge there, a line as wide as the window that is found before anything of the game.
    pub async fn play_area(&self) -> Option<[i32; 4]> {
        if self.here().await != Place::Web {
            return None;
        }
        let v = self.browser_ready()?.eval("(()=>{const c=[...document.querySelectorAll('canvas')].sort((a,b)=>b.clientWidth*b.clientHeight-a.clientWidth*a.clientHeight)[0];const o=__dive.origin();const r=c&&c.clientWidth>200?c.getBoundingClientRect():{x:0,y:0,width:innerWidth,height:innerHeight};const t=r.y<1?1:0;return [r.x+o[0],r.y+o[1]+t,r.width,r.height-t]})()").await.ok()?;
        let g = |i: usize| v[i].as_f64().map(|f| f.round() as i32);
        Some([g(0)?, g(1)?, g(2)?, g(3)?])
    }

    /// Runs a program on every frame, in the place of the one that plays, if one does. Gives back how it went: at its end, or `tell` seconds on, and then it plays on.
    pub async fn reflex(&self, code: &str, area: Option<[i32; 4]>, seconds: f32, tell: Option<f32>, quit: Arc<AtomicBool>) -> Result<String> {
        self.confirm("Let a program use the mouse and keyboard".into(), &format!("up to {seconds} s")).await?;
        let d = self.desk.clone().ok_or_else(|| anyhow!("reflexes need the desktop"))?;
        let last = self.play.lock().unwrap().take();
        let mut before = None;
        let mut kept = match last {
            Some(p) if p.over.borrow().is_none() && (area.is_none() || area == p.area) => Some(p),
            Some(p) => {
                before = p.over.borrow().clone().flatten();
                p.end().await;
                None
            }
            None => None,
        };
        let (r, strip) = loop {
            let (play, old) = match kept.take() {
                Some(p) => (p, true),
                None => (self.new_play(d.clone(), area).await?, false),
            };
            let (done, told) = tokio::sync::oneshot::channel();
            let order = reflex::Order { code: code.into(), seconds: seconds.clamp(1.0, 600.0), tell: tell.map(|t| t.max(0.5)), quit: quit.clone(), done };
            let sent = play.orders.send(order).is_ok();
            let mut over = play.over.clone();
            *self.play.lock().unwrap() = Some(play);
            if sent && let Ok(told) = told.await {
                break told;
            }
            // The one that played was ending as this came, and never took it: a new one does.
            let ended = old && !quit.load(Ordering::Relaxed) && tokio::time::timeout(Duration::from_secs(2), over.wait_for(Option::is_some)).await.is_ok_and(|r| r.is_ok());
            if !ended {
                bail!("the program before it ended just now; run it again");
            }
            before = over.borrow().clone().flatten();
        };
        *self.strip.lock().unwrap() = strip;
        let mut r = serde_json::to_value(r?)?;
        if let Some(b) = before {
            r["before"] = format!("the one before it had ended: {b}").into();
        }
        Ok(r.to_string())
    }

    /// The program that plays, as something to wait for: Some once it has ended, with why if nobody was told.
    pub fn playing(&self) -> Option<watch::Receiver<Option<Option<String>>>> {
        // One that ended while the model was at something else it has yet to be told of.
        self.play.lock().unwrap().as_ref().map(|p| p.over.clone()).filter(|o| !matches!(&*o.borrow(), Some(None)))
    }

    /// Takes the frames, the keyboard and the mouse for the programs that will be sent to it.
    async fn new_play(&self, d: Arc<Desk>, area: Option<[i32; 4]>) -> Result<Play> {
        let area = match area {
            Some(a) => Some(a),
            None => self.play_area().await,
        };
        if self.here().await == Place::Web && let Some(b) = self.browser_ready() {
            // Keys must reach the page, not the address bar.
            b.focus_page().await?;
        }
        let me = self.me.upgrade().ok_or_else(|| anyhow!("closed"))?;
        let ((orders, get), (tell, over), quit) = (std::sync::mpsc::channel(), watch::channel(None), Arc::new(AtomicBool::new(false)));
        let (epoch, stop) = (self.epoch.load(Ordering::SeqCst), quit.clone());
        tokio::spawn(async move {
            let _h = me.hands.lock().await;
            let (how, strip) = reflex::run(d, area, (me.epoch.clone(), epoch), stop, get).await;
            if strip.is_some() {
                *me.strip.lock().unwrap() = strip;
            }
            tell.send_replace(Some(how));
        });
        Ok(Play { orders, quit, over, area })
    }

    /// Ends the program that plays; gives back what to wait for until it has let go of the keyboard and mouse.
    pub fn end_play(&self) -> Option<Play> {
        let p = self.play.lock().unwrap().take()?;
        p.quit.store(true, Ordering::Relaxed);
        Some(p)
    }

    /// What moves on the screen just now and where to, in a line; None if nothing does.
    async fn motion(&self) -> Option<String> {
        let d = self.desk.as_ref()?;
        let f = d.frames_now()?;
        let still = self.rested(&f) >= Duration::from_millis(110);
        let always = self.stir.lock().unwrap().busy().share() > 0.0;
        if still && !always {
            return None;
        }
        let ours = self.avoid();
        let dense = d.dense();
        let mut was = vec![];
        let (w, h, at) = f.latest(&mut was);
        let (mut seq, first) = (f.seq.clone(), f.newest());
        tokio::time::sleep(Duration::from_millis(40)).await;
        // On a busy computer the next frame may take a while; where something always moves it comes.
        let _ = tokio::time::timeout(Duration::from_millis(if always { 200 } else { 100 }), seq.wait_for(|n| *n > first)).await;
        tokio::task::spawn_blocking(move || {
            let mut is = vec![];
            let (w2, h2, then) = f.latest(&mut is);
            let secs = then.saturating_sub(at) as f64 / 1e6;
            let all = crate::looks::moving(crate::looks::Px { px: &was, w, h }, crate::looks::Px { px: &is, w: w2, h: h2 }, secs);
            let lines: Vec<String> = all.into_iter().map(|(b, to)| (b.map(|v| v as f64 / dense), to)).filter(|(b, _)| !ours.iter().any(|o| b[0] + b[2] > o[0] && b[0] < o[0] + o[2] && b[1] + b[3] > o[1] && b[1] < o[1] + o[3])).map(|(b, to)| {
                let how = match to {
                    Some((x, y)) => {
                        let part = |v: f64, a: &str, b: &str| if v.abs() / dense < 10.0 { None } else { Some(format!("{:.0} px/s {}", v.abs() / dense, if v < 0.0 { a } else { b })) };
                        [part(x, "left", "right"), part(y, "up", "down")].into_iter().flatten().collect::<Vec<_>>().join(" and ")
                    }
                    None => "changing where it is".into(),
                };
                format!("{:.0}×{:.0} at {:.0},{:.0}: {how}", b[2], b[3], b[0] + b[2] / 2.0, b[1] + b[3] / 2.0)
            }).collect();
            (!lines.is_empty()).then(|| format!("moving as it was taken (size, middle): {}", lines.join("; ")))
        })
        .await
        .ok()?
    }
}

/// A reflex program that plays.
pub struct Play {
    orders: std::sync::mpsc::Sender<reflex::Order>,
    quit: Arc<AtomicBool>,
    /// Set once it has ended, with why if nobody was told.
    over: watch::Receiver<Option<Option<String>>>,
    area: Option<[i32; 4]>,
}

impl Play {
    pub async fn end(mut self) {
        self.quit.store(true, Ordering::Relaxed);
        let _ = tokio::time::timeout(Duration::from_secs(1), self.over.wait_for(|o| o.is_some())).await;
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

    /// Name, file, what kind of thing it is, and what else it is known by.
    type Installed = (String, PathBuf, String, Vec<String>);

    /// Every installed app.
    fn list() -> &'static Vec<Installed> {
        static L: std::sync::OnceLock<Vec<Installed>> = std::sync::OnceLock::new();
        L.get_or_init(|| {
            let mut out: Vec<Installed> = vec![];
            for f in dirs().iter().filter_map(|d| std::fs::read_dir(d).ok()).flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "desktop")) {
                let Ok(t) = std::fs::read_to_string(&f) else { continue };
                let t = t.split("\n[Desktop Action").next().unwrap_or(&t);
                let get = |k: &str| t.lines().find_map(|l| l.strip_prefix(k)).unwrap_or("").to_string();
                if get("NoDisplay=") == "true" || get("Hidden=") == "true" {
                    continue;
                }
                let also = also(&f, &get("Exec="), &get("StartupWMClass="));
                out.push((get("Name="), f, get("GenericName="), also));
            }
            out
        })
    }

    /// The names of an app that aren't written on its icon: the command that starts it, the end of its id and the class of its windows.
    fn also(file: &std::path::Path, exec: &str, class: &str) -> Vec<String> {
        const RUNNERS: [&str; 8] = ["env", "flatpak", "run", "snap", "sh", "bash", "gio", "python3"];
        let base = |w: &str| w.trim_matches('"').rsplit('/').next().unwrap_or(w).to_string();
        let command = exec.split_whitespace().filter(|w| !w.contains('=') && !w.starts_with(['-', '%', '@'])).map(base).find(|w| !RUNNERS.contains(&w.as_str()));
        let id = file.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
        let end = id.rsplit('.').find(|p| !["desktop", "app"].contains(&p.to_lowercase().as_str())).unwrap_or(id);
        [command.unwrap_or_default(), id.into(), end.into(), class.into()].iter().map(|n| matching::norm(n).replace(' ', "")).filter(|n| !n.is_empty()).collect()
    }

    pub fn find(q: &str) -> Option<(String, PathBuf)> {
        let q = matching::norm(q);
        let q = q.strip_suffix(" app").unwrap_or(&q).trim_start_matches("the ");
        let spaceless = q.replace(' ', "");
        list()
            .iter()
            .map(|(n, f, g, also)| {
                let other = if !g.is_empty() && matching::norm(g) == q { 85.0 } else if also.contains(&spaceless) { 80.0 } else { 0.0 };
                (matching::score(q, n, "").max(other), n, f)
            })
            .filter(|x| x.0 >= 70.0)
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|x| (x.1.clone(), x.2.clone()))
    }

    /// The windows of an installed app. Its launcher may leave out part of the name its window goes by, or the other way round
    /// ("T3 Code", "T3 Code (Beta)"); a longer name that is another installed app's is that app.
    pub fn windows<'a>(all: &'a [Value], name: &str) -> Vec<&'a Value> {
        let of = |is: &dyn Fn(&str) -> bool| all.iter().filter(|w| w["w"] != 0 && is(s(w, "app"))).collect::<Vec<_>>();
        let exact = of(&|app| app == name);
        if !exact.is_empty() {
            return exact;
        }
        let begins = |a: &str, b: &str| !b.is_empty() && (a == b || a.starts_with(&format!("{b} ")));
        let n = matching::norm(name);
        of(&|app| {
            let a = matching::norm(app);
            (begins(&a, &n) || begins(&n, &a)) && !list().iter().any(|x| x.0 == app)
        })
    }

    /// An app by the name of its launcher: what it is called, its file, and how it is started.
    pub fn launcher(id: &str) -> Option<(String, PathBuf, String)> {
        let file = dirs().into_iter().map(|d| d.join(id)).find(|f| !id.is_empty() && f.is_file())?;
        let t = std::fs::read_to_string(&file).ok()?;
        let get = |k: &str| t.lines().find_map(|l| l.strip_prefix(k)).map(str::to_string);
        Some((get("Name=")?, file, get("Exec=")?))
    }

    /// The program of a browser that knows Chromium's profiles.
    pub fn chromium_program(exec: &str) -> Option<String> {
        let exe = exec.split_whitespace().next()?.trim_matches('"');
        let name = PathBuf::from(exe).file_name()?.to_string_lossy().to_lowercase();
        ["chrom", "brave", "edge", "vivaldi", "opera"].iter().any(|b| name.contains(b)).then(|| exe.to_string())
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
            let none = std::collections::HashMap::<&str, zbus::Variant>::new();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_work_waits_for_a_flight_there_is_to_see_and_not_for_a_run_of_them() {
        let (mut c, t) = (super::Cursor::default(), std::time::Instant::now());
        let ms = std::time::Duration::from_millis;
        c.send(100.0, 100.0, t);
        assert_eq!(c.lands, Some(t + super::ARRIVE));
        // The same place again, or nearly: it is there.
        c.send(105.0, 98.0, t + ms(2000));
        assert_eq!(c.lands, Some(t + super::ARRIVE));
        // And that is where it is now: the next act there does not take it to have been elsewhere.
        assert_eq!(c.to, Some((105.0, 98.0)));
        let run: Vec<bool> = (1..7).map(|i| {
            c.send(100.0 * f64::from(i) + 200.0, 100.0, t + ms(3000 + 110 * i as u64));
            c.lands.is_some()
        }).collect();
        assert_eq!(run, [true, true, true, false, false, false]);
        c.send(50.0, 50.0, t + ms(9000));
        assert!(c.lands.is_some());
    }

    #[test]
    fn how_long_a_text_takes_to_read_follows_from_all_of_it() {
        // ui/tests/web.test.mjs holds the page to the same.
        let ms = |t: &str| super::reading(t).as_millis();
        assert_eq!(ms("Done."), 2000);
        assert_eq!((ms(&"word ".repeat(40)), ms(&"word ".repeat(200))), (13_200, 61_200));
        assert_eq!(ms("Run `cargo build --release` in /home/me/project/core\nthen 4111222233334444"), 5925);
        assert_eq!(ms("See [the page](https://a.org/very/long/address?x=1) **now**"), 2400);
        assert_eq!(ms("图书馆九点开门"), 2250);
    }

    #[test]
    fn our_own_colours_are_checked_before_they_are_used() {
        assert_eq!(dyed(&json!({"cursor": "Red", "orb": "#0F8", "liquid": null})).unwrap(), json!({"t": "colors", "cursor": "#e5484d", "orb": "#00ff88"}));
        assert_eq!(dyed(&json!({"liquid": "default"})).unwrap(), json!({"t": "colors", "liquid": ""}));
        for wrong in [json!({"cursor": "url(x)"}), json!({"cursor": "beef00"}), json!({"cursor": "#+12345"}), json!({"cursor": 3}), json!({"tail": "red"}), json!({})] {
            assert!(dyed(&wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_line_goes_through_every_place() {
        let all = [(0.0, 0.0), (100.0, 0.0), (100.0, 50.0), (100.0, 50.0)];
        let way = along(&all);
        assert!(all.iter().all(|p| way.contains(p)) && way.windows(2).all(|p| (p[1].0 - p[0].0).hypot(p[1].1 - p[0].1) <= 8.0), "{way:?}");
        assert!(along(&[(0.0, 0.0), (100_000.0, 0.0)]).len() < 510, "a long one takes longer steps");
    }

    #[test]
    fn the_keyboard_is_told_apart_from_the_rest_of_a_line() {
        assert_eq!(super::bare("d3 button \"Save (all)\" (on, focused)"), "d3 button \"Save (all)\" (on)");
        assert_eq!(super::bare("4 textbox \"To\" = \"me (you)\" (focused)"), "4 textbox \"To\" = \"me (you)\"");
        assert_eq!(super::bare("- what they focused (focused on)"), "- what they focused (focused on)");
        // One thing in a row changed: the rest of the row is still there.
        let of = |l: &[&str]| l.iter().map(|l| l.to_string()).collect::<Vec<_>>();
        let was = of(&["- Oak | 24 | d1 button \"Add\" | d2 button \"Look\"", " d3 textbox \"To\" (focused)", "- White to move", "d4 combobox \"C\" = \"A\" (closed, options: A | B)"]);
        let now = of(&["- Oak | 24 | d1 button \"Add\" (disabled, focused)", " d3 textbox \"To\"", "- Black to move", "d4 combobox \"C\" = \"A\" (closed, options: A | B)"]);
        assert_eq!(super::news(&was, &now), (of(&["+ - Oak | 24 | d1 button \"Add\" (disabled, focused)", "+ - Black to move"]), of(&["gone d2 button", "gone - White to move"])));
        let moved = of(&["- Oak | 24 | d1 button \"Add\" (focused) | d2 button \"Look\"", " d3 textbox \"To\"", "- White to move", "d4 combobox \"C\" = \"A\" (closed, options: A | B)"]);
        assert_eq!(super::news(&was, &moved), (of(&["focused now: d1 button \"Add\""]), vec![]));
    }

    #[test]
    fn an_apps_windows_may_go_by_a_longer_name() {
        let all = [("Zebra Notes (Beta)", 1), ("Zebra", 2), ("Zebras", 3), ("", 4), ("My Zebra Notes", 5)].map(|(app, id)| json!({"app": app, "id": id, "w": 100}));
        let ids = |name: &str| apps::windows(&all, name).iter().filter_map(|w| w["id"].as_u64()).collect::<Vec<_>>();
        assert_eq!(ids("Zebra Notes"), [1, 2]);
        assert_eq!(ids("Zebras"), [3]);
        assert_eq!(ids("Zebra Notes (Beta)"), [1]);
        assert_eq!(ids("Notes"), [0u64; 0]);
    }
}
