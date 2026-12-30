//! Desktop apps through the accessibility bus (AT-SPI): the active window as text, and actions on its controls.
use crate::matching;
use crate::scene::{Piece, What};
use anyhow::{Context, Result, anyhow, bail};
use futures_util::future::join_all;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use zbus::Connection;
use zbus::OwnedObjectPath;

pub type Ref = (String, OwnedObjectPath);
type Item = (Ref, Ref, Ref, i32, i32, Vec<String>, String, u32, String, Vec<u32>);
/// A box as an app tells it.
type Extents = (i32, i32, i32, i32);

const ACC: &str = "org.a11y.atspi.Accessible";
const ACTIVE: u32 = 1;
pub const CHECKED: u32 = 4;
pub const EDITABLE: u32 = 7;
pub const EXPANDED: u32 = 10;
const FOCUSABLE: u32 = 11;
pub const FOCUSED: u32 = 12;
const PRESSED: u32 = 20;
pub const SELECTED: u32 = 23;
const CHECKABLE: u32 = 41;
const SENSITIVE: u32 = 24;
const SHOWING: u32 = 25;
const BUSY: u32 = 3;
const EXPANDABLE: u32 = 9;
const HAS_POPUP: u32 = 42;
const MODAL: u32 = 16;
const SELECTABLE: u32 = 22;
const PARTLY: u32 = 32;
const REQUIRED: u32 = 33;
const WRONG: u32 = 36;
const READ_ONLY: u32 = 43;
/// Roles.
const TAB: u32 = 37;
const CELL: u32 = 56;
const PAGE: u32 = 95;
const SECTION: u32 = 85;
const LINK: u32 = 88;
const LABEL: u32 = 29;
/// The relation of a control to its label.
const LABELLED_BY: u32 = 2;
const COMBO: u32 = 11;
const HEADING: u32 = 83;
const ROW: u32 = 90;
const TABLE: u32 = 55;
const PARAGRAPH: u32 = 73;
/// A field for a date or a time.
const DATED: u32 = 12;
/// What browsers, and apps with a browser in them, say they are built with.
const BROWSERS: [&str; 2] = ["Chromium", "Gecko"];
/// Questions that wait for an answer at the same time. An app answers one after the other, and what has to wait too long is given up.
const AT_ONCE: usize = 64;
/// What stands in one row, or belongs to one thing in a list.
const ROWS: [u32; 4] = [ROW, 32, 91, 109];
/// What lies on top of the rest, and what is told with its name when it has one.
const BOXES: [u32; 2] = [2, 16];
/// What has rows: list, table, tree, tree table, list box.
const LISTS: [u32; 5] = [31, 55, 65, 66, 98];
const GROUPS: [u32; 19] = [2, 16, 28, 31, 33, 38, 39, 41, 55, 63, 65, SECTION, 87, 98, 99, 101, 102, 109, 110];
/// Drawings, pictures and films.
const PICTURES: [u32; 5] = [6, 18, 27, 80, 107];
/// A browser's own buttons that every browser has: nobody needs to be told of them again and again.
const USUAL: [&str; 28] = ["close", "close tab", "back", "forward", "reload", "minimize", "maximize", "restore", "new tab", "open a new tab", "tab search", "search tabs", "search and manage tabs", "list all tabs", "sidebars", "view site information",
    "address and search bar", "search with google or enter address", "bookmark this tab", "bookmark this page", "share this page", "save to pocket", "chrome", "firefox", "extensions", "account", "main menu", "open application menu"];
/// What can be worked in a page, and where its words are.
const CONTROLS: [u32; 20] = [7, 8, 11, 32, 33, TAB, 35, 40, 43, 44, 45, 51, 52, 59, 62, 79, LINK, 91, 129, 130];
const WORDS: [u32; 7] = [29, 61, 73, 81, 83, SECTION, 116];
/// How long a box has to stay where it is to count as at rest: as it is found, and after a scroll. While a page scrolls
/// smoothly, Chromium tells where things are only every 150 ms or so.
const AT_REST: Duration = Duration::from_millis(100);
const SCROLLED: Duration = Duration::from_millis(220);

/// A spreadsheet as far as it is in view; rows and columns counted from 0.
struct Sheet {
    left: i32,
    right: i32,
    end: i32,
    /// Boxes of the first cells.
    columns: Vec<Extents>,
    /// Number, box of the first cell, and what is in the cells up to the last with something in it.
    rows: Vec<(i32, Extents, Cells)>,
}

type Cells = Vec<(Ref, String)>;

/// A date or a time as it is put together: what it is in, its parts with what they say, all that is in it, and what it comes to.
struct Moment<'a> {
    at: Ref,
    parts: Vec<(Ref, Part, String)>,
    all: Vec<Ref>,
    node: Option<(&'a Item, &'static str, String)>,
}

/// What LibreOffice calls itself.
const OFFICE: &str = "soffice";

/// `C14` as column and row, from 0.
fn cell(name: &str) -> Option<(i32, i32)> {
    let n = name.find(|c: char| c.is_ascii_digit()).filter(|n| (1..4).contains(n))?;
    let column = name[..n].bytes().try_fold(0, |all, c| c.is_ascii_uppercase().then(|| all * 26 + (c - b'A') as i32 + 1))?;
    Some((column - 1, name[n..].parse::<i32>().ok()? - 1))
}

/// The letters a column goes by.
fn letters(mut n: i32) -> String {
    let mut out = String::new();
    while n >= 0 {
        out.insert(0, (b'A' + (n % 26) as u8) as char);
        n = n / 26 - 1;
    }
    out
}

#[derive(Clone, Debug)]
pub struct Node {
    pub id: u32,
    pub at: Ref,
    pub name: String,
    pub role: &'static str,
    pub value: String,
    pub states: u64,
    /// Screen box, when the window position is known.
    pub area: Option<[f64; 4]>,
    pub password: bool,
    /// The window it is in, when that isn't the one in use.
    pub behind: Option<u64>,
    /// In a web page, where it can be seen: Firefox says it pressed such a control also when nothing came of it, so it takes a click.
    pub web: bool,
    /// The browser's own, around the page. What is in the page comes first.
    pub rim: bool,
    /// Something that lies on top covers it, so a click on it would meet that.
    pub under: bool,
    /// What a date or a time is made of, in the order it stands: its fields, and which part each is.
    pub parts: Vec<(Ref, Part)>,
    /// Its box as the app told it, and how many of the app's pixels there were to one of ours: to find it again once it has moved.
    raw: (i32, i32, i32, i32),
    scale: f64,
}

impl Node {
    pub fn has(&self, s: u32) -> bool {
        self.states >> s & 1 == 1
    }

    /// A button that says it opens something, such as a list to choose from.
    pub fn opens(&self) -> bool {
        matches!(self.role, "button" | "toggle") && (self.has(EXPANDABLE) || self.has(HAS_POPUP))
    }

    /// A cell that can be worked in.
    pub fn cell(&self) -> bool {
        self.role == "cell" && self.has(FOCUSABLE)
    }

    pub fn holds(&self, x: f64, y: f64) -> bool {
        self.area.is_some_and(|b| x >= b[0] && x <= b[0] + b[2] && y >= b[1] && y <= b[1] + b[3])
    }
}

/// The parts of a date and of a time.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Part {
    Year,
    Month,
    Day,
    Hour,
    Minute,
    Second,
    /// Morning or afternoon.
    Half,
}

impl Part {
    /// Told by how far it goes, whatever language it is named in. Firefox doesn't say that, but has names; its hours never say how far they go.
    fn of(role: &str, name: &str, value: &str) -> Option<Part> {
        let ends = value.rsplit_once('(').and_then(|v| v.1.trim_end_matches(')').split_once(" to ")).and_then(|(a, b)| Some((a.parse::<f64>().ok()?, b.parse::<f64>().ok()?)));
        let n = name.to_lowercase();
        Some(match ends {
            _ if n.starts_with("am/pm") => Part::Half,
            Some((_, hi)) if hi >= 9999.0 => Part::Year,
            Some((_, hi)) if (28.0..32.0).contains(&hi) => Part::Day,
            Some((_, 59.0)) if n.starts_with("second") => Part::Second,
            Some((_, 59.0)) => Part::Minute,
            Some((_, 23.0)) => Part::Hour,
            Some((_, 2.0)) => Part::Half,
            Some((_, 12.0)) if n.starts_with("hour") => Part::Hour,
            Some((_, 12.0)) => Part::Month,
            _ if role != "spinner" => return None,
            _ => [("year", Part::Year), ("month", Part::Month), ("day", Part::Day), ("hour", Part::Hour), ("minute", Part::Minute), ("second", Part::Second)].into_iter().find(|w| n.starts_with(w.0))?.1,
        })
    }
}

/// In whatever language: the second one that goes to 59 is the seconds, and one to 12 is the hour where a month came before it, or where there are minutes but no year.
fn told_apart<T>(parts: &mut [(T, Part, String)]) {
    let has = |p: Part| parts.iter().any(|x| x.1 == p);
    let hour = if has(Part::Hour) || !has(Part::Minute) { None } else if has(Part::Year) { Some(1) } else { Some(0) };
    if let Some(p) = hour.and_then(|n| parts.iter_mut().filter(|p| p.1 == Part::Month).nth(n)) {
        p.1 = Part::Hour;
    }
    if let Some(p) = parts.iter_mut().filter(|p| p.1 == Part::Minute).nth(1) {
        p.1 = Part::Second;
    }
}

/// What a date or a time comes to, as it is given: `2027-01-31`, `14:30`, or both; empty as long as a part is missing. And what it is.
fn moment(parts: &[(Part, String)]) -> Option<(&'static str, String)> {
    let has = |p: Part| parts.iter().find(|x| x.0 == p).map(|x| x.1.as_str());
    let number = |p: Part| has(p).and_then(|v| v.split(' ').next()?.parse::<u32>().ok());
    let date = has(Part::Year).and(has(Part::Month)).and(has(Part::Day)).is_some();
    let time = has(Part::Hour).and(has(Part::Minute)).is_some();
    let what = match (date, time) { (true, true) => "datetime", (true, _) => "date", (_, true) => "time", _ => return None };
    let day = match (number(Part::Year), number(Part::Month), number(Part::Day)) { (Some(y @ 1..), Some(m @ 1..), Some(d @ 1..)) => Some(format!("{y:04}-{m:02}-{d:02}")), _ => None };
    let clock = number(Part::Hour).zip(number(Part::Minute)).and_then(|(h, m)| match has(Part::Half) {
        None => Some((h, m)),
        // An empty one says 0 of 1 to 2, or "--".
        Some(v) => match v.to_lowercase().chars().next()? { '1' | 'a' => Some((h % 12, m)), '2' | 'p' => Some((h % 12 + 12, m)), _ => None },
    }).map(|(h, m)| format!("{h:02}:{m:02}{}", number(Part::Second).map_or(String::new(), |s| format!(":{s:02}"))));
    Some((what, match what { "date" => day, "time" => clock, _ => day.zip(clock).map(|(d, c)| format!("{d}T{c}")) }.unwrap_or_default()))
}

/// A window as it was read, with all that is needed to find its controls again.
#[derive(Clone)]
pub struct Look {
    pub window: Window,
    nodes: Vec<Node>,
    words: Vec<Node>,
    gaps: Vec<[f64; 4]>,
    stood: (Option<Value>, Option<[f64; 4]>),
    over: Option<String>,
}

impl Look {
    /// What shows of the page in it, or of the window; and where everything is that is told of it.
    pub fn told(&self) -> (Option<[f64; 4]>, Vec<[f64; 4]>) {
        let side = |w: &Value, k: &str| w[k].as_f64().unwrap_or(0.0);
        let view = self.stood.1.or_else(|| self.stood.0.as_ref().map(|w| ["x", "y", "w", "h"].map(|k| side(w, k))));
        (view, self.nodes.iter().chain(&self.words).filter_map(|n| n.area).chain(self.gaps.iter().copied()).collect())
    }
}

/// The page a browser shows, or an app built like one.
#[derive(Clone, Debug, Default)]
pub struct Page {
    /// Its document: another one with every page that is loaded.
    pub at: Option<Ref>,
    pub url: String,
    /// The browser's tabs, and which of them is in front. None in an app that only is built like one.
    pub tabs: Vec<(Ref, String)>,
    pub tab: usize,
    /// What the tabs are in, and the window that is in.
    strip: Option<Ref>,
    frame: Option<Ref>,
    /// Where the address stands, and its place on the screen.
    pub bar: Option<(Ref, [f64; 4])>,
    /// How many screens it is long, and how many of them are above what shows.
    pub screens: Option<(f64, f64)>,
    /// It is still loading.
    pub busy: bool,
}

impl Page {
    /// The tab in front.
    pub fn front(&self) -> Option<&Ref> {
        self.tabs.get(self.tab).map(|t| &t.0)
    }

    /// It is a browser's, not an app's.
    pub fn browser(&self) -> bool {
        !self.tabs.is_empty()
    }
}

/// A control's kind, name and place, the name it had before that, and the first and the last look that saw it.
type Was = (&'static str, String, [f64; 4], String, [u32; 2]);

pub struct Desktop {
    /// Our browser's process, which is read as a page instead and answers slowly while one loads.
    pub own: AtomicU32,
    /// Screen pixels to each that windows count, as f64 bits.
    pub dense: AtomicU64,
    /// Which process each app on the bus is.
    pids: Mutex<HashMap<String, u32>>,
    bus: Connection,
    ids: Mutex<(HashMap<Ref, u32>, u32)>,
    last: Mutex<Vec<Node>>,
    /// What each number has stood for, to find it again.
    had: Mutex<HashMap<u32, Was>>,
    /// Fields that didn't say what is in them when something was typed there.
    pub mute: Mutex<HashSet<Ref>>,
    /// How many looks there have been.
    looks: AtomicU32,
    /// How many times a page was moved to bring something into view.
    scrolled: AtomicU32,
    /// Plain words in it and where they are: much that can be pressed doesn't say so.
    words: Mutex<Vec<Node>>,
    /// Where its empty cells are.
    gaps: Mutex<Vec<[f64; 4]>>,
    /// All the text of the window last looked at.
    text: Mutex<Vec<String>>,
    /// What apps on the bus are built with.
    kits: Mutex<HashMap<String, String>>,
    /// Straight to the browsers and what is built like them. The bus takes longer to pass a question on than they take to answer it.
    lines: Mutex<HashMap<String, Connection>>,
    /// Their windows that said nothing about a page, and when they were last asked to.
    roused: Mutex<HashMap<Ref, Instant>>,
    /// The page in the window last looked at.
    page: Mutex<Page>,
    /// Where that window stood then, and the part of it the page showed in.
    stood: Mutex<(Option<Value>, Option<[f64; 4]>)>,
    /// When the page of the window last looked at was first seen in it.
    since: Mutex<Option<Instant>>,
    /// What lies on top of the rest in it, by its name.
    over: Mutex<Option<String>>,
}

#[derive(Clone)]
pub struct Window {
    pub app: String,
    pub title: String,
    pub text: Vec<String>,
    /// The same with every control and every piece of text on a line of its own, for programs.
    pub flat: Vec<String>,
    /// There is a page in it that says next to nothing: pictures, a game, a drawing.
    pub mute: bool,
    /// A good part of it is a canvas, a picture without words to it, or a film.
    pub pictorial: bool,
    pub page: Page,
}

fn role(r: u32, editable: bool) -> &'static str {
    match r {
        7 => "checkbox",
        8 | 35 | 45 | 59 => "menuitem",
        11 => "combobox",
        32 => "listitem",
        33 | 129 => "menu",
        37 => "tab",
        40 | 79 => "textbox",
        43 => "button",
        44 => "radio",
        51 => "slider",
        52 => "spinner",
        10 | 47 | 56..=58 => "cell",
        60 => "terminal",
        61 | 73 if editable => "textbox",
        62 => "toggle",
        88 => "link",
        91 => "treeitem",
        130 => "switch",
        42 | 103 => "progress",
        13 | 26 => "icon",
        29 | 61 | 64 | 73 | 81 | 83 | 116 => "text",
        _ => "",
    }
}

impl Desktop {
    pub async fn open(session: &Connection) -> Result<Desktop> {
        let r = session.call_method(Some("org.a11y.Bus"), "/org/a11y/bus", Some("org.a11y.Bus"), "GetAddress", &()).await.context("no accessibility bus")?;
        let addr: String = r.body().deserialize()?;
        let bus = zbus::connection::Builder::address(addr.as_str()).build().await?;
        // Electron and Chromium apps only describe themselves once something says it is reading.
        let status = ("org.a11y.Status", "IsEnabled", zbus::Variant::from(true));
        let _ = session.call_method(Some("org.a11y.Bus"), "/org/a11y/bus", Some("org.freedesktop.DBus.Properties"), "Set", &status).await;
        Ok(Desktop { over: Default::default(), own: Default::default(), had: Default::default(), looks: Default::default(), mute: Default::default(), scrolled: Default::default(), dense: AtomicU64::new(1f64.to_bits()), pids: Default::default(), bus, ids: Default::default(), last: Default::default(), words: Default::default(), gaps: Default::default(), text: Default::default(), kits: Default::default(), lines: Default::default(), roused: Default::default(), page: Default::default(), stood: Default::default(), since: Default::default() })
    }

    async fn call<B, R>(&self, at: &Ref, iface: &str, method: &str, body: &B) -> Result<R>
    where
        B: serde::Serialize + zbus::DynamicType,
        R: serde::de::DeserializeOwned + zbus::zvariant::Type,
    {
        Ok(self.ask(at, iface, method, body, 400).await?.body().deserialize::<R>()?)
    }

    /// Asks an app something and waits up to `ms` for the answer.
    async fn ask<B: serde::Serialize + zbus::DynamicType>(&self, at: &Ref, iface: &str, method: &str, body: &B, ms: u64) -> Result<zbus::Message> {
        let line = self.lines.lock().unwrap().get(&at.0).cloned();
        let answer = async {
            if let Some(l) = line {
                match l.call_method(None::<&str>, &at.1, Some(iface), method, body).await {
                    Err(zbus::Error::InputOutput(_)) => drop(self.lines.lock().unwrap().remove(&at.0)),
                    r => return r,
                }
            }
            self.bus.call_method(Some(at.0.as_str()), &at.1, Some(iface), method, body).await
        };
        Ok(tokio::time::timeout(Duration::from_millis(ms), answer).await.map_err(|_| anyhow!("an app did not answer"))??)
    }

    async fn property<T: TryFrom<zbus::OwnedVariant>>(&self, at: &Ref, iface: &str, what: &str) -> Option<T> {
        self.ask(at, "org.freedesktop.DBus.Properties", "Get", &(iface, what), 400).await.ok()?.body().deserialize::<zbus::OwnedVariant>().ok()?.try_into().ok()
    }

    /// Chrome, Electron and the like say nothing about what is in their pages until somebody asks for the attributes of something of theirs, which is
    /// how they tell a reader from the many programs that only want the names of windows. True when that was worth doing now.
    async fn rouse(&self, app: &Ref, frame: &Ref) -> bool {
        if self.kit(app).await != "Chromium" {
            return false;
        }
        {
            // A window of theirs without a page, such as a file dialog, isn't waited for at every look.
            let mut r = self.roused.lock().unwrap();
            if r.get(frame).is_some_and(|t| t.elapsed() < Duration::from_secs(5)) {
                return false;
            }
            r.insert(frame.clone(), Instant::now());
        }
        self.call::<_, HashMap<String, String>>(app, ACC, "GetAttributes", &()).await.is_ok()
    }

    /// What an app is built with, as it says itself.
    async fn kit(&self, app: &Ref) -> String {
        if let Some(k) = self.kits.lock().unwrap().get(&app.0) {
            return k.clone();
        }
        let Some(kit) = self.property::<String>(app, "org.a11y.atspi.Application", "ToolkitName").await else { return String::new() };
        if BROWSERS.contains(&kit.as_str())
            && let Some(l) = self.straight(app).await
        {
            self.lines.lock().unwrap().insert(app.0.clone(), l);
        }
        self.kits.lock().unwrap().insert(app.0.clone(), kit.clone());
        kit
    }

    /// A connection to the app itself, where it takes one.
    async fn straight(&self, app: &Ref) -> Option<Connection> {
        let at: String = self.call(app, "org.a11y.atspi.Application", "GetApplicationBusAddress", &()).await.ok().filter(|a: &String| !a.is_empty())?;
        let open = zbus::connection::Builder::address(at.as_str()).p2p().build();
        tokio::time::timeout(Duration::from_millis(400), open).await.ok()?.ok()
    }

    async fn state(&self, at: &Ref) -> u64 {
        self.call::<_, Vec<u32>>(at, ACC, "GetState", &()).await.map(|v| bits(&v)).unwrap_or(0)
    }

    async fn number(&self, at: &Ref, what: &str) -> Option<f64> {
        self.property(at, "org.a11y.atspi.Value", what).await
    }

    /// Puts a slider or number field at `v`.
    pub async fn set_number(&self, n: &Node, v: f64) -> bool {
        let body = ("org.a11y.atspi.Value", "CurrentValue", zbus::Variant::from(v));
        self.ask(&n.at, "org.freedesktop.DBus.Properties", "Set", &body, 400).await.is_ok() && self.comes_to(n, v, 150).await
    }

    /// Whether a number field gets to `v` within so many ms: a browser says yes first and does it after.
    pub async fn comes_to(&self, n: &Node, v: f64, ms: u64) -> bool {
        let end = Instant::now() + Duration::from_millis(ms);
        loop {
            if self.number(&n.at, "CurrentValue").await.is_some_and(|x| (x - v).abs() < 1e-6 * v.abs().max(1.0)) {
                return true;
            }
            if Instant::now() > end {
                return false;
            }
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
    }

    /// The date or time field that `n` is a part of.
    pub fn whole_of(&self, n: &Node) -> Option<Node> {
        self.last.lock().unwrap().iter().find(|w| w.parts.iter().any(|p| p.0 == n.at)).cloned()
    }

    /// Whether a part of a date or time gets to `v` in time: a busy browser takes more than half a second to show it. Whether it is morning can also stand there as a word.
    pub async fn part_is(&self, at: &Ref, part: Part, v: u32, within: u64) -> bool {
        let end = Instant::now() + Duration::from_millis(within);
        loop {
            let (now, text) = tokio::join!(self.number(at, "CurrentValue"), self.held(at));
            // 0 is also what an empty one says.
            let half = part == Part::Half && text.trim().to_lowercase().starts_with(["a", "p"][v as usize - 1]);
            if now.is_some_and(|n| n > 0.0 && n == v as f64) || text.trim().parse() == Ok(v) || half || v == 0 && now == Some(0.0) && text.is_empty() {
                return true;
            }
            if Instant::now() > end {
                return false;
            }
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
    }

    /// The words that a control says it is labelled by.
    async fn label(&self, at: &Ref) -> Option<String> {
        let all = self.call::<_, Vec<(u32, Vec<Ref>)>>(at, ACC, "GetRelationSet", &()).await.ok()?;
        let by = all.into_iter().find(|r| r.0 == LABELLED_BY)?.1.into_iter().next()?;
        Some(self.name(&by).await.trim_end_matches(':').to_string()).filter(|l| !l.is_empty())
    }

    /// Gives the keyboard to a part of a date or time.
    pub async fn focus_part(&self, at: &Ref) -> bool {
        self.call::<_, bool>(at, "org.a11y.atspi.Component", "GrabFocus", &()).await.unwrap_or(false)
    }

    /// Any window by its app's name or its title, the one in use or not.
    async fn window(&self, which: &str) -> Result<(Ref, Ref, String, String)> {
        let all = join_all(self.apps().await?.into_iter().map(|a| a.0).map(|app| async move {
            let (name, frames) = tokio::join!(self.name(&app), self.call::<_, Vec<Ref>>(&app, ACC, "GetChildren", &()));
            let frames = frames.unwrap_or_default();
            let titles = join_all(frames.iter().map(|f| self.name(f))).await;
            frames.into_iter().zip(titles).map(|(f, t)| (app.clone(), f, name.clone(), t)).collect::<Vec<_>>()
        }))
        .await;
        let own = |a: &str| a == "gnome-shell" || a.starts_with("computer-dive");
        let all: Vec<_> = all.into_iter().flatten().filter(|w| !own(&w.2) && !w.3.is_empty()).collect();
        let open = all.iter().map(|w| w.3.as_str()).collect::<Vec<_>>().join(" | ");
        let best = all.iter().map(|w| (matching::score(which, &w.3, "").max(matching::score(which, &w.2.replace(['-', '_'], " "), "")), w)).filter(|s| s.0 >= 45.0).max_by(|a, b| a.0.total_cmp(&b.0));
        best.map(|b| b.1.clone()).ok_or_else(|| anyhow!("no window \"{which}\" can be read; there are: {open}"))
    }

    /// What each app that can be read calls itself, by its process.
    pub async fn app_names(&self) -> Vec<(u32, String)> {
        let apps = self.apps().await.unwrap_or_default();
        join_all(apps.into_iter().map(|a| async move { (a.1, self.name(&a.0).await) })).await
    }

    /// Every app that can be read, with its process.
    async fn apps(&self) -> Result<Vec<(Ref, u32)>> {
        let root: Ref = ("org.a11y.atspi.Registry".into(), OwnedObjectPath::try_from("/org/a11y/atspi/accessible/root")?);
        let apps: Vec<Ref> = self.call(&root, ACC, "GetChildren", &()).await?;
        let own = self.own.load(Ordering::Relaxed);
        let all = join_all(apps.into_iter().map(|a| async {
            let known = self.pids.lock().unwrap().get(&a.0).copied();
            let pid = match known {
                Some(p) => p,
                None => {
                    let m = self.bus.call_method(Some("org.freedesktop.DBus"), "/org/freedesktop/DBus", Some("org.freedesktop.DBus"), "GetConnectionUnixProcessID", &(a.0.as_str(),)).await;
                    let p = m.ok().and_then(|m| m.body().deserialize::<u32>().ok()).unwrap_or(0);
                    self.pids.lock().unwrap().insert(a.0.clone(), p);
                    p
                }
            };
            (a, pid)
        }))
        .await;
        Ok(all.into_iter().filter(|a| a.1 == 0 || a.1 != own).collect())
    }

    /// The window the user is working in: (app, frame, title). The app of process `pid` is asked first, so that another
    /// that is slow to answer holds nothing up.
    async fn active(&self, pid: u32) -> Result<(Ref, Ref, String, String)> {
        let (first, rest): (Vec<_>, Vec<_>) = self.apps().await?.into_iter().partition(|a| pid != 0 && a.1 == pid);
        for apps in [first, rest] {
            if let Some(w) = self.active_of(apps.into_iter().map(|a| a.0).collect()).await {
                return Ok(w);
            }
        }
        bail!("no desktop window is active")
    }

    async fn active_of(&self, apps: Vec<Ref>) -> Option<(Ref, Ref, String, String)> {
        let found = join_all(apps.into_iter().map(|app| async move {
            let frames: Vec<Ref> = self.call(&app, ACC, "GetChildren", &()).await.unwrap_or_default();
            let st = join_all(frames.iter().map(|f| self.state(f))).await;
            frames.into_iter().zip(st).find(|(_, s)| s >> ACTIVE & 1 == 1).map(|(f, _)| (app, f))
        }))
        .await;
        for (app, frame) in found.into_iter().flatten() {
            let name = self.name(&app).await;
            if name == "gnome-shell" || name.starts_with("computer-dive") {
                continue;
            }
            let title = self.name(&frame).await;
            return Some((app, frame, name, title));
        }
        None
    }

    async fn name(&self, at: &Ref) -> String {
        self.text_of(at, "Name").await
    }

    async fn text_of(&self, at: &Ref, what: &str) -> String {
        self.property(at, ACC, what).await.unwrap_or_default()
    }

    /// What there is to know about one thing; `ask`: also what it can do.
    async fn item(&self, at: &Ref, app: &Ref, parent: &Ref, ask: bool) -> Item {
        let (role, st, name, ifs) = tokio::join!(self.call::<_, u32>(at, ACC, "GetRole", &()), self.call::<_, Vec<u32>>(at, ACC, "GetState", &()), self.name(at), async {
            if ask { self.call::<_, Vec<String>>(at, ACC, "GetInterfaces", &()).await.unwrap_or_default() } else { vec!["org.a11y.atspi.Text".into()] }
        },);
        let role = role.unwrap_or(0);
        let what = if name.is_empty() && !["", "text"].contains(&self::role(role, false)) { self.text_of(at, "Description").await } else { String::new() };
        (at.clone(), app.clone(), parent.clone(), 0, -1, ifs, name, role, what, st.unwrap_or_default())
    }

    /// Everything below `root` in all of these states and one of these roles (none: any), in one question. Browsers take it; few others do.
    async fn matches(&self, root: &Ref, states: &[u32], roles: &[u32]) -> Result<Vec<Ref>> {
        let mask = |n: usize, all: &[u32]| {
            let mut v = vec![0u32; n];
            all.iter().for_each(|b| v[*b as usize / 32] |= 1 << (b % 32));
            v.into_iter().map(|x| x as i32).collect::<Vec<i32>>()
        };
        const ALL: i32 = 1;
        const ANY: i32 = 2;
        let none = HashMap::<&str, &str>::new();
        let rule = (mask(2, states), ALL, none, ALL, mask(5, roles), ANY, Vec::<&str>::new(), ALL, false);
        let ask = (rule, 1u32, 0i32, true);
        // A page of many thousand things takes its time.
        Ok(self.ask(root, "org.a11y.atspi.Collection", "GetMatches", &ask, 1500).await?.body().deserialize()?)
    }

    /// Asks the same about many things.
    async fn each<'a, A, T, F: Future<Output = T>>(&self, all: &'a [A], ask: impl Fn(&'a A) -> F) -> Vec<T> {
        let turns = tokio::sync::Semaphore::new(AT_ONCE);
        let turns = &turns;
        join_all(all.iter().map(|a| {
            let answer = ask(a);
            async move {
                let _turn = turns.acquire().await;
                answer.await
            }
        }))
        .await
    }

    /// All that can be seen in a browser's window, or in that of an app built like one. Going down a long page level by level takes far longer.
    async fn in_view(&self, app: &Ref, frame: &Ref) -> Option<Vec<Item>> {
        // Chromium answers for its texts wherever there are any; Firefox has to be asked where.
        let kit = self.kit(app).await;
        if !BROWSERS.contains(&kit.as_str()) {
            return None;
        }
        let ask = kit == "Gecko";
        let mut todo = self.matches(frame, &[SHOWING], &[]).await.ok()?;
        todo.truncate(3000);
        let mut out: Vec<Item> = vec![self.item(frame, app, app, ask).await];
        let mut known: HashSet<Ref> = [frame.clone(), app.clone()].into();
        // What something is in may itself be out of view, but has to be known.
        while !todo.is_empty() {
            known.extend(todo.iter().cloned());
            let got = self
                .each(&todo, |at| async move {
                    let (up, mut item) = tokio::join!(self.above(at), self.item(at, app, app, ask));
                    item.2 = up.unwrap_or_else(|| app.clone());
                    item
                })
                .await;
            todo = got.iter().map(|i| i.2.clone()).filter(|p| !known.contains(p)).collect::<HashSet<_>>().into_iter().collect();
            out.extend(got);
        }
        Some(out)
    }

    /// What it is in.
    async fn above(&self, at: &Ref) -> Option<Ref> {
        self.property::<Ref>(at, ACC, "Parent").await.filter(|p| !p.1.as_str().ends_with("/null"))
    }

    /// Everything in a window. Toolkits give all they know in one call, but some (GTK 4) know only what was asked about
    /// before, so what is missing is fetched level by level, with all calls of a level in flight at once.
    async fn items(&self, app: &Ref, frame: &Ref) -> Vec<Item> {
        if let Some(all) = self.in_view(app, frame).await {
            return all;
        }
        let cache: Ref = (app.0.clone(), OwnedObjectPath::try_from("/org/a11y/atspi/cache").unwrap());
        // LibreOffice would tell of every entry of its shut menus, two thousand things; asking only for what shows takes a fraction of the time.
        let office = self.name(app).await == OFFICE;
        // GTK 4 goes on telling of rows and popups that are gone, and not of those that came in their place.
        let gtk = self.kit(app).await.eq_ignore_ascii_case("gtk");
        let known: Vec<Item> = if office { vec![] } else { self.call(&cache, "org.a11y.atspi.Cache", "GetItems", &()).await.unwrap_or_default() };
        let mut below: HashMap<&Ref, Vec<&Item>> = HashMap::new();
        for i in known.iter().filter(|i| i.0 != i.2) {
            below.entry(&i.2).or_default().push(i);
        }
        let known: HashMap<&Ref, &Item> = known.iter().map(|i| (&i.0, i)).collect();
        let mut out: Vec<Item> = vec![];
        let mut level = vec![(frame.clone(), frame.clone(), 0)];
        while !level.is_empty() && out.len() < 4000 {
            let (known, below) = (&known, &below);
            let got = join_all(level.iter().map(|(at, parent, place)| async move {
                let mut item = match known.get(at) {
                    Some(i) => (*i).clone(),
                    None if office && at != frame && self.state(at).await >> SHOWING & 1 == 0 => return ((at.clone(), app.clone(), parent.clone(), *place, 0, vec![], String::new(), 0, String::new(), vec![]), vec![]),
                    None => self.item(at, app, parent, true).await,
                };
                item.3 = *place;
                let kids: Vec<Ref> = if bits(&item.9) >> SHOWING & 1 == 0 && at != frame {
                    vec![]
                } else {
                    match below.get(at) {
                        Some(k) if item.4 >= 0 && (k.len() == item.4 as usize && !(gtk && LISTS.contains(&item.7)) || !gtk && k.len() > item.4 as usize) => {
                            // They are in no order there, but each knows its place.
                            let mut k = k.clone();
                            k.sort_by_key(|i| i.3);
                            k.iter().map(|i| i.0.clone()).collect()
                        }
                        None if item.4 == 0 => vec![],
                        _ => self.call(at, ACC, "GetChildren", &()).await.unwrap_or_default(),
                    }
                };
                (item, kids)
            }))
            .await;
            level = got.iter().flat_map(|(i, k)| k.iter().take(400).enumerate().map(|(n, c)| (c.clone(), i.0.clone(), n as i32))).collect();
            out.extend(got.into_iter().map(|g| g.0));
        }
        out
    }

    /// What can be seen of a spreadsheet, which has far too many cells to go through: the boxes of its columns by their letters, and the rows with something in them.
    async fn sheet(&self, at: &Ref) -> Option<Sheet> {
        let b = self.extents(at.clone()).await?;
        let corner = |x: i32, y: i32| async move {
            let c: Ref = self.call(at, "org.a11y.atspi.Component", "GetAccessibleAtPoint", &(x, y, 1u32)).await.ok()?;
            cell(&self.name(&c).await)
        };
        let (from, to) = tokio::join!(corner(b.0 + 3, b.1 + 3), corner(b.0 + b.2 - 3, b.1 + b.3 - 3));
        let ((left, top), (right, end)) = (from?, to?);
        let (wide, high) = ((right - left + 1).clamp(0, 60), (end - top + 1).clamp(0, 100));
        let places: Vec<(i32, i32)> = (0..high).flat_map(|r| (0..wide).map(move |c| (top + r, left + c))).collect();
        let cells = self.each(&places, |p| async move { self.call::<_, Ref>(at, "org.a11y.atspi.Table", "GetAccessibleAt", p).await.ok() }).await;
        let cells: Vec<Ref> = cells.into_iter().collect::<Option<_>>()?;
        let texts = self.each(&cells, |c| async move { self.call::<_, String>(c, "org.a11y.atspi.Text", "GetText", &(0i32, -1i32)).await.unwrap_or_default() }).await;
        let mut rows: Vec<(i32, Cells)> = vec![];
        for (r, row) in cells.iter().cloned().zip(texts).collect::<Vec<_>>().chunks((wide as usize).max(1)).enumerate() {
            let used = row.iter().rposition(|c| !c.1.trim().is_empty()).map_or(0, |n| n + 1);
            if used > 0 {
                rows.push((top + r as i32, row[..used].to_vec()));
            }
        }
        // One column more than is used, for what is to be added.
        let used = (rows.iter().map(|r| r.1.len()).max().unwrap_or(0) + 1).min(wide as usize);
        let columns = self.each(&cells[..used.min(cells.len())], |c| self.extents(c.clone())).await.into_iter().collect::<Option<Vec<_>>>()?;
        let firsts: Vec<Ref> = rows.iter().map(|r| r.1[0].0.clone()).collect();
        let boxes = self.each(&firsts, |c| self.extents(c.clone())).await.into_iter().collect::<Option<Vec<_>>>()?;
        Some(Sheet { left, end, right, columns, rows: rows.into_iter().zip(boxes).map(|((n, c), b)| (n, b, c)).collect() })
    }

    /// Firefox has plain words only as the text of the block they are in, with a mark where something else stands in it. Gives back what is chosen
    /// in drop-downs, which it only says in the name of their label.
    async fn spell(&self, items: &mut Vec<Item>) -> HashMap<Ref, String> {
        let mut inside: HashMap<Ref, Vec<usize>> = HashMap::new();
        for (n, i) in items.iter().enumerate().filter(|(_, i)| i.0 != i.2) {
            inside.entry(i.2.clone()).or_default().push(n);
        }
        let block = |i: &Item| {
            let s = bits(&i.9);
            matches!(role(i.7, false), "" | "text" | "cell" | "listitem") && s >> SHOWING & 1 == 1 && s >> EDITABLE & 1 == 0 && i.5.iter().any(|f| f.ends_with(".Text")) && (i.6.is_empty() || inside.contains_key(&i.0)) && (i.7 != PAGE || inside.contains_key(&i.0))
        };
        let which: Vec<usize> = items.iter().enumerate().filter(|(_, i)| block(i)).map(|(n, _)| n).take(600).collect();
        let at: Vec<Ref> = which.iter().map(|&n| items[n].0.clone()).collect();
        let texts = self.each(&at, |i: &Ref| {
            let i = i.clone();
            async move { self.call::<_, String>(&i, "org.a11y.atspi.Text", "GetText", &(0i32, -1i32)).await }
        });
        let mut chosen = HashMap::new();
        for (n, t) in which.into_iter().zip(texts.await) {
            let Ok(t) = t else { continue };
            let kids = inside.get(&items[n].0).cloned().unwrap_or_default();
            // The words of a link belong to the sentence it is in; other things are told of apart.
            let all = t.matches('\u{fffc}').count() == kids.len();
            let (mut own, mut k) = (String::new(), kids.iter());
            // Before the first word and after the last a link is only beside them, and is told of by itself.
            let word = |c: char| c.is_alphanumeric();
            let (first, last) = (t.find(word).unwrap_or(0), t.rfind(word).unwrap_or(0));
            for (at, c) in t.char_indices() {
                match c {
                    '\u{fffc}' => own += k.next().filter(|_| all && (first..last).contains(&at)).map(|k| &items[*k]).filter(|k| k.7 == LINK).map_or(" ", |k| k.6.as_str()),
                    c => own.push(c),
                }
            }
            let own = own.split_whitespace().collect::<Vec<_>>().join(" ");
            if items[n].7 == PAGE {
                // Words right in the page, which has to stay what it is.
                if let (false, Ok(at)) = (own.is_empty(), OwnedObjectPath::try_from(format!("{}/words", items[n].0.1.as_str()))) {
                    let page = items[n].clone();
                    items.push(((page.0.0.clone(), at), page.1, page.0, 0, 0, vec![], own.chars().take(400).collect(), 116, String::new(), page.9));
                }
            } else if items[n].7 == LABEL {
                if let (Some(v), Some(c)) = (items[n].6.strip_prefix(own.as_str()), kids.iter().find(|k| items[**k].7 == COMBO)) {
                    chosen.insert(items[*c].0.clone(), v.trim().to_string());
                }
                items[n].6 = own;
            } else if !own.is_empty() && items[n].7 != HEADING && (items[n].6.is_empty() || !kids.is_empty()) {
                items[n].6 = own.chars().take(400).collect();
                if items[n].7 != 73 && (!kids.is_empty() || !matches!(role(items[n].7, false), "cell" | "listitem")) {
                    items[n].7 = 116;
                }
            }
        }
        chosen
    }

    /// The window in use, or the one called `which`: (app, frame, name of the app, title).
    async fn the(&self, windows: &[Value], which: Option<&str>) -> Result<(Ref, Ref, String, String)> {
        let front = windows.iter().find(|w| w["focused"] == true);
        match which {
            Some(w) => self.window(w).await,
            // Electron apps don't say that their window is the active one.
            None => match (self.active(front.and_then(|w| w["pid"].as_u64()).unwrap_or(0) as u32).await, front.and_then(|w| w["title"].as_str())) {
                (Err(_), Some(t)) if !t.is_empty() => self.window(t).await.ok().filter(|w| w.3 == t).ok_or_else(|| anyhow!("the window in use can't be read")),
                // Chrome goes on calling its window active after another came to the front.
                (Ok(r), Some(t)) if r.3 != t => match if t.is_empty() { None } else { self.window(t).await.ok().filter(|w| w.3 == t) } {
                    Some(w) => Ok(w),
                    // Some go by another name here than on screen. But not by that of another window, nor are they another program's.
                    None if front.is_some_and(|f| self.runs(&r.0, f)) && !windows.iter().any(|w| w["focused"] != true && w["title"] == r.3.as_str()) => Ok(r),
                    None => Err(anyhow!("the window in use can't be read")),
                },
                (r, _) => r,
            },
        }
    }

    /// Whether the window is of the app's program, as far as can be told.
    fn runs(&self, app: &Ref, window: &Value) -> bool {
        let pid = self.pids.lock().unwrap().get(&app.0).copied().unwrap_or(0);
        pid == 0 || window["pid"].as_u64().is_none_or(|p| p == 0 || p == pid as u64)
    }

    /// The page in front, its address and its tabs, without reading it. None where there is no page, or not yet.
    pub async fn page(&self, windows: &[Value]) -> Option<Page> {
        let (_, frame, ..) = self.the(windows, None).await.ok()?;
        let strip = Some(self.page.lock().unwrap().clone()).filter(|p| p.frame.as_ref() == Some(&frame)).and_then(|p| p.strip);
        let mut p = Page { at: self.matches(&frame, &[SHOWING], &[PAGE]).await.ok()?.into_iter().next(), strip, frame: Some(frame.clone()), ..Default::default() };
        let (url, tabs) = tokio::join!(self.address(p.at.as_ref()), self.tabs(p.strip.as_ref()));
        (p.url, (p.tabs, p.tab)) = (url, tabs);
        if p.tabs.is_empty() {
            // Its tabs aren't known yet.
            let (all, inside) = tokio::join!(self.matches(&frame, &[], &[TAB]), async { match &p.at { Some(at) => self.matches(at, &[], &[TAB]).await.unwrap_or_default(), None => vec![] } });
            if let Some(tab) = all.ok()?.into_iter().find(|t| !inside.contains(t)) {
                p.strip = self.above(&tab).await;
                (p.tabs, p.tab) = self.tabs(p.strip.as_ref()).await;
            }
        }
        Some(p)
    }

    /// Where a document is from. Empty until it has arrived.
    async fn address(&self, page: Option<&Ref>) -> String {
        let Some(at) = page else { return String::new() };
        let mut all = self.call::<_, HashMap<String, String>>(at, "org.a11y.atspi.Document", "GetAttributes", &()).await.unwrap_or_default();
        all.remove("URI").or_else(|| all.remove("DocURL")).unwrap_or_default()
    }

    /// The tabs in a browser's strip, and which one is in front.
    async fn tabs(&self, strip: Option<&Ref>) -> (Vec<(Ref, String)>, usize) {
        let Some(at) = strip else { return Default::default() };
        let all: Vec<Ref> = self.call(at, ACC, "GetChildren", &()).await.unwrap_or_default();
        let all = self.each(&all, |t| async move { (t.clone(), tokio::join!(self.call::<_, u32>(t, ACC, "GetRole", &()), self.name(t), self.state(t))) }).await;
        let all: Vec<_> = all.into_iter().filter(|t| t.1.0.as_ref().is_ok_and(|r| *r == TAB)).collect();
        let front = all.iter().position(|t| t.1.2 >> SELECTED & 1 == 1).unwrap_or(0);
        (all.into_iter().map(|t| (t.0, titled(&t.1.1))).collect(), front)
    }

    /// The first and the last things a page is made of.
    async fn ends(&self, page: &Ref) -> Option<Vec<Ref>> {
        let kids: Vec<Ref> = self.call(page, ACC, "GetChildren", &()).await.ok()?;
        Some(kids.iter().take(2).chain(kids.iter().skip(2).rev().take(3)).cloned().collect())
    }

    /// How many screens a page is long and how many are above: what is in it says where it begins and ends.
    async fn screens(&self, page: &Ref, view: [f64; 4]) -> Option<(f64, f64)> {
        let some = self.ends(page).await?;
        let all: Vec<_> = self.each(&some, |k| self.extents(k.clone())).await.into_iter().flatten().filter(|b| b.3 > 0).collect();
        // The first may be a bar that stays where it is.
        let (top, end) = (all.iter().map(|b| b.1).min()? as f64, all.iter().map(|b| b.1 + b.3).max()? as f64);
        let long = (end - top) / view[3];
        (long > 1.2).then(|| (long, ((view[1] - top) / view[3]).clamp(0.0, long - 1.0)))
    }

    /// What is chosen in a drop-down and what else there is.
    async fn options(&self, at: &Ref, most: usize) -> (String, Vec<String>) {
        let got = self.entries(at, most).await;
        let chosen = got.iter().find(|o| o.1 >> SELECTED & 1 == 1).map(|o| o.0.clone()).unwrap_or_default();
        (chosen, got.into_iter().map(|o| o.0).filter(|n| !n.is_empty()).collect())
    }

    /// Whether an open drop-down is at this entry, which need not be in the window as it was last looked at.
    pub async fn at_option(&self, n: &Node, name: &str) -> bool {
        // Qt says no more than which is chosen.
        let at = if n.web { FOCUSED } else { SELECTED };
        self.entries(&n.at, 2000).await.iter().any(|o| o.0 == name && o.1 >> at & 1 == 1)
    }

    /// The entries of a drop-down by name and state.
    async fn entries(&self, at: &Ref, most: usize) -> Vec<(String, u64)> {
        let mut all: Vec<Ref> = self.call(at, ACC, "GetChildren", &()).await.unwrap_or_default();
        // They are in a list of their own.
        if let [list] = &all[..] {
            all = self.call(list, ACC, "GetChildren", &()).await.unwrap_or_default();
        }
        all.truncate(most);
        self.each(&all, |o| async move { tokio::join!(self.name(o), self.state(o)) }).await
    }

    async fn extents(&self, at: Ref) -> Option<(i32, i32, i32, i32)> {
        self.call::<_, (i32, i32, i32, i32)>(&at, "org.a11y.atspi.Component", "GetExtents", &(1u32,)).await.ok()
    }

    /// The window in use as text, or the one called `which`. Its controls are the ones that are meant from here on.
    pub async fn look(&self, windows: &[Value], which: Option<&str>) -> Result<Window> {
        let r = self.see(windows, which).await;
        match &r {
            Ok(l) => self.keep(l),
            Err(_) => self.lose(),
        }
        r.map(|l| l.window)
    }

    /// No window is meant any longer, or a name would still find a control in the one that was there before.
    pub fn lose(&self) {
        self.last.lock().unwrap().clear();
        self.words.lock().unwrap().clear();
    }

    /// Where all the words were in the window that is meant.
    pub fn worded(&self) -> Vec<[f64; 4]> {
        self.words.lock().unwrap().iter().filter(|n| matches!(n.role, "text" | "heading") && !n.rim).filter_map(|n| n.area).collect()
    }

    /// Makes what was seen the window that is meant.
    pub fn keep(&self, l: &Look) {
        {
            let mut had = self.had.lock().unwrap();
            if had.len() > 4000 {
                had.clear();
            }
            let look = self.looks.fetch_add(1, Ordering::Relaxed);
            for n in &l.nodes {
                let Some(area) = n.area else { continue };
                let (before, first) = match had.get(&n.id) {
                    Some(w) if w.1 != n.name => (w.1.clone(), w.4[0]),
                    Some(w) => (w.3.clone(), w.4[0]),
                    None => (String::new(), look),
                };
                had.insert(n.id, (n.role, n.name.clone(), area, before, [first, look]));
            }
        }
        let was = std::mem::replace(&mut *self.page.lock().unwrap(), l.window.page.clone()).at;
        if was != l.window.page.at {
            *self.since.lock().unwrap() = Some(Instant::now());
        }
        self.stood.lock().unwrap().clone_from(&l.stood);
        self.over.lock().unwrap().clone_from(&l.over);
        self.last.lock().unwrap().clone_from(&l.nodes);
        self.words.lock().unwrap().clone_from(&l.words);
        self.gaps.lock().unwrap().clone_from(&l.gaps);
        self.text.lock().unwrap().clone_from(&l.window.text);
    }

    /// The same without making it the one that is meant.
    pub async fn see(&self, windows: &[Value], which: Option<&str>) -> Result<Look> {
        let (app, frame, app_name, title) = self.the(windows, which).await?;
        let mut items = self.items(&app, &frame).await;
        if !paged(&items) && self.rouse(&app, &frame).await {
            let end = Instant::now() + Duration::from_millis(1200);
            while !paged(&items) && Instant::now() < end {
                tokio::time::sleep(Duration::from_millis(25)).await;
                items = self.items(&app, &frame).await;
            }
        }
        let (kit, office) = tokio::join!(self.kit(&app), async { self.name(&app).await == OFFICE });
        let mut chosen = if kit == "Chromium" { HashMap::new() } else { self.spell(&mut items).await };
        let full: HashSet<Ref> = items.iter().map(|i| i.2.clone()).collect();
        if kit == "Chromium" {
            // What a hint says of something that is only drawn, which Firefox gives as its name.
            let bare: Vec<usize> = items.iter().enumerate().filter(|(_, i)| i.7 == SECTION && i.6.is_empty() && bits(&i.9) >> SHOWING & 1 == 1 && !full.contains(&i.0)).map(|(n, _)| n).take(100).collect();
            let at: Vec<Ref> = bare.iter().map(|&n| items[n].0.clone()).collect();
            for (n, t) in bare.into_iter().zip(self.each(&at, |i| self.property::<String>(i, ACC, "Description")).await) {
                items[n].6 = t.unwrap_or_default();
            }
        }
        let parent: HashMap<&Ref, &Ref> = items.iter().map(|i| (&i.0, &i.2)).collect();
        let by: HashMap<&Ref, &Item> = items.iter().map(|i| (&i.0, i)).collect();
        let inside = |r: &Ref| {
            let (mut p, mut n) = (r, 0);
            while n < 64 {
                if *p == frame {
                    return true;
                }
                match parent.get(p) {
                    Some(q) if *q != p => p = q,
                    _ => return false,
                }
                n += 1;
            }
            false
        };
        // A control inside another control with the same name (the label in a button) is noise.
        // But not the words in a row of a list that also has a control: the row itself isn't told of then.
        let mixed: HashSet<&Ref> = items.iter().filter(|i| bits(&i.9) >> SHOWING & 1 == 1 && !["", "text", "listitem", "cell", "progress"].contains(&role(i.7, false)))
            .filter_map(|i| std::iter::successors(by.get(&i.2), |p| by.get(&p.2).filter(|q| q.0 != p.0)).take(6).find(|q| role(q.7, false) == "listitem")).map(|q| &q.0).collect();
        let labelled_parent = |i: &Item| {
            let mut p = &i.2;
            for _ in 0..4 {
                let Some(q) = by.get(p) else { return false };
                if !["", "text"].contains(&role(q.7, false)) {
                    return !mixed.contains(&q.0) && (i.6.is_empty() || q.6.is_empty() || q.6.contains(&i.6));
                }
                p = &q.2;
            }
            false
        };
        // A spreadsheet is told of by its rows.
        let grid = items.iter().find(|i| i.7 == TABLE && bits(&i.9) >> SHOWING & 1 == 1 && office).map(|i| i.0.clone());
        let label_below = |i: &Item| items.iter().filter(|c| c.2 == i.0 || by.get(&c.2).is_some_and(|p| p.2 == i.0)).find(|c| !c.6.is_empty()).map(|c| c.6.clone()).unwrap_or_default();
        let order = in_order(&items, &frame);
        let up = |i: &Item| std::iter::successors(by.get(&i.2).copied(), |p| by.get(&p.2).copied().filter(|q| q.0 != p.0)).take(40);
        // Chrome's own words for a picture without any.
        let hint = |n: &str| n.starts_with("To get missing image descriptions");
        let is_control = |q: &Item| !["", "text", "listitem", "cell", "progress"].contains(&role(q.7, bits(&q.9) >> EDITABLE & 1 == 1));
        let mut picked: Vec<(&Item, &'static str)> = items
            .iter()
            .filter_map(|i| {
                let s = bits(&i.9);
                let mut r = role(i.7, s >> EDITABLE & 1 == 1);
                // Part of a page that is made editable, as many chats have it, and not the paragraphs within.
                if r.is_empty() && s >> EDITABLE & 1 == 1 && s >> FOCUSABLE & 1 == 1 {
                    r = "textbox";
                }
                let hinted = i.7 == SECTION && !i.6.is_empty() && !full.contains(&i.0);
                if (PICTURES.contains(&i.7) || hinted) && !up(i).take(5).any(&is_control) {
                    r = "picture";
                }
                // The words of a heading are told once, and a mark only says something in a table.
                let twice = || up(i).take(4).any(|q| role(q.7, false) == "text" && !q.6.is_empty() && q.6.contains(&i.6));
                let words = || !i.6.is_empty() && !hint(&i.6) && !labelled_parent(i) && !twice() && (!crate::scene::mark(&i.6) || up(i).any(|q| q.7 == CELL));
                (s >> SHOWING & 1 == 1 && !r.is_empty() && inside(&i.0) && (r != "text" || words()) && (r != "listitem" || !crate::scene::mark(&i.6))).then_some((i, r))
            })
            .collect();
        // A menu without a name is told of by what is in it.
        let menus: HashSet<Ref> = picked.iter().filter(|p| p.1 == "menuitem").flat_map(|p| up(p.0).take(4).filter(|q| q.6.is_empty() && role(q.7, false) == "menu").map(|q| q.0.clone())).collect();
        picked.retain(|p| !menus.contains(&p.0.0));
        picked.sort_by_key(|p| order.get(&p.0.0).copied().unwrap_or(usize::MAX));
        // A drop-down that is shut shows only what is chosen in it.
        let shut = |i: &Item| up(i).take(8).find(|q| q.7 == COMBO).filter(|q| bits(&q.9) >> EXPANDED & 1 == 0).map(|q| q.0.clone());
        picked.retain(|(i, r)| match shut(i).filter(|_| matches!(*r, "menuitem" | "listitem" | "text")) {
            Some(c) => {
                if bits(&i.9) >> SELECTED & 1 == 1 {
                    chosen.insert(c, i.6.clone());
                } else {
                    // GTK has it as an entry without a name, with the words inside.
                    let name = if *r == "listitem" && i.6.is_empty() { label_below(i) } else if *r == "text" { i.6.clone() } else { String::new() };
                    if !name.is_empty() && by.get(&c).is_some_and(|q| q.6 != name) {
                        chosen.entry(c).or_insert(name);
                    }
                }
                false
            }
            None => true,
        });
        if office {
            // It has its menus twice, its window's name once more, and around each box to type in with a list two that are named like it.
            let mut told = HashSet::new();
            let list = |i: &Item| up(i).take(2).find(|q| q.7 == COMBO).map(|q| q.0.clone());
            let field: HashSet<Ref> = picked.iter().filter(|p| p.1 == "textbox").filter_map(|p| list(p.0)).collect();
            picked.retain(|(i, r)| (*r != "menu" || told.insert(i.6.clone())) && (*r != "text" || i.6 != title) && (*r != "combobox" || !field.contains(&i.0)));
        }
        let above = |i: &Item, what: u32| up(i).find(|p| p.7 == what).map(|p| p.0.clone());
        // A cell or an entry of a list with something in it is only that.
        // A field inside a field of the same name is one field, as editable parts of a page come, and a switch in a row that is one too.
        let twofold = |r: &str| matches!(r, "textbox" | "switch");
        let fields: HashSet<&Ref> = picked.iter().filter(|p| twofold(p.1)).map(|p| &p.0.0).collect();
        let outer: HashSet<Ref> = picked.iter().filter(|p| twofold(p.1)).flat_map(|p| up(p.0).take(4).filter(|q| q.6 == p.0.6 && fields.contains(&q.0)).map(|q| q.0.clone())).collect();
        picked.retain(|p| !outer.contains(&p.0.0));
        let filled: HashSet<Ref> = picked.iter().filter(|p| p.1 != "picture").flat_map(|p| up(p.0).filter(|q| matches!(role(q.7, false), "cell" | "listitem")).map(|q| q.0.clone()).collect::<Vec<_>>()).collect();
        picked.retain(|p| !matches!(p.1, "cell" | "listitem") || !filled.contains(&p.0.0) || bits(&p.0.9) >> EXPANDABLE & 1 == 1 || p.0.7 == CELL && bits(&p.0.9) >> SELECTED & 1 == 1);
        // A menu's button is a button with another in it, which is the one that says whether it is open.
        let pressed: HashSet<Ref> = picked.iter().filter(|p| p.1 == "toggle" && !p.0.6.is_empty()).filter_map(|p| up(p.0).take(2).find(|q| q.7 == 43 && q.6 == p.0.6).map(|q| q.0.clone())).collect();
        picked.retain(|p| !pressed.contains(&p.0.0));
        // Empty cells are counted apart, or a sheet of them would leave no room for what is under it.
        let (mut some, mut gaps) = (0, 0);
        let all = picked.len();
        picked.retain(|p| {
            let n = if p.1 == "cell" && p.0.6.is_empty() { &mut gaps } else { &mut some };
            *n += 1;
            *n <= 400
        });
        let left = all - picked.len();
        let mute = items.iter().any(|i| i.7 == PAGE && bits(&i.9) >> SHOWING & 1 == 1) && picked.iter().filter(|p| p.1 != "picture" && above(p.0, PAGE).is_some()).count() < 4;
        let mine = match which {
            Some(_) => windows.iter().find(|w| w["title"] == title.as_str()),
            None => windows.iter().find(|w| w["focused"] == true),
        };
        let behind = mine.filter(|w| w["focused"] != true).and_then(|w| w["id"].as_u64());
        // What is docked beside the page, a side panel say, is a page of its own.
        let mut pages = vec![];
        for i in items.iter().filter(|i| i.7 == PAGE && bits(&i.9) >> SHOWING & 1 == 1 && above(i, PAGE).is_none()) {
            pages.push((i, self.extents(i.0.clone()).await));
        }
        let wide = |b: &Option<(i32, i32, i32, i32)>| b.map_or(0, |b| b.2 as i64 * b.3 as i64);
        let page = pages.into_iter().rev().max_by_key(|p| wide(&p.1));
        let seen = page.as_ref().and_then(|p| p.1);
        let page = page.map(|p| p.0);
        // A browser's tabs stand outside the page.
        let strip = items.iter().find(|i| i.7 == TAB && bits(&i.9) >> SHOWING & 1 == 1 && above(i, PAGE).is_none()).filter(|_| page.is_some()).map(|i| i.2.clone());
        let at = page.map(|p| p.0.clone());
        let about = async {
            let view = seen.map(|b| [b.0 as f64, b.1 as f64, b.2 as f64, b.3 as f64]).filter(|v| v[3] > 0.0);
            let long = async { match (&at, view) { (Some(p), Some(v)) => self.screens(p, v).await, _ => None } };
            // An app's page has an address of its own too, which is of no use to anyone.
            tokio::join!(async { if strip.is_some() { self.address(at.as_ref()).await } else { String::new() } }, self.tabs(strip.as_ref()), long)
        };
        // What there is to choose from in the drop-downs, which they only show once they are open.
        let drops: Vec<&Item> = picked.iter().filter(|p| p.0.7 == COMBO && above(p.0, PAGE).is_some()).map(|p| p.0).take(8).collect();
        let places: Vec<Ref> = picked.iter().map(|p| p.0.0.clone()).collect();
        let options = join_all(drops.iter().map(|i| self.options(&i.0, 30)));
        // Qt's go by what is chosen in them; what they are for is in the words beside them.
        let labels = join_all(picked.iter().filter(|p| p.0.7 == COMBO && kit == "Qt" && !p.0.6.is_empty()).take(12).map(|p| async { Some((p.0.0.clone(), self.label(&p.0.0).await?)) }));
        let (boxes, whole, (url, (tabs, tab), screens), options, labels) = tokio::join!(self.each(&places, |i| self.extents(i.clone())), self.extents(frame.clone()), about, options, labels);
        let labels: HashMap<Ref, String> = labels.into_iter().flatten().collect();
        let sheet_now = match &grid { Some(g) => self.sheet(g).await, None => None };
        let options: HashMap<Ref, (String, Vec<String>)> = drops.iter().map(|i| i.0.clone()).zip(options).collect();
        let busy = page.is_some_and(|p| bits(&p.9) >> BUSY & 1 == 1);
        crate::mark(if busy { "busy" } else { "loaded" });
        let mut page_now = Page { at: at.clone(), url, tabs, tab, strip, frame: Some(frame.clone()), bar: None, screens, busy };
        let off = mine.map(|w| {
            let [x, y, wide, high] = ["x", "y", "w", "h"].map(|k| w[k].as_f64().unwrap_or(0.0));
            // Some count from the edge of their shadow, which GNOME leaves out.
            let shadow = |at: i32, size: i32, seen: f64| if at > 0 { at as f64 } else if (2.0..=120.0).contains(&(size as f64 - seen)) { ((size as f64 - seen) / 2.0).floor() } else { 0.0 };
            let f = whole.unwrap_or_default();
            // Qt counts from below the title bar and inside the border, which it draws itself.
            let (side, both) = (wide - f.2 as f64, high - f.3 as f64);
            if kit == "Qt" && (0.0..12.0).contains(&side) && (1.0..80.0).contains(&both) {
                return (x + side / 2.0, y + both - side / 2.0);
            }
            (x - shadow(f.0, f.2, wide), y - shadow(f.1, f.3, high))
        });
        // Chromium counts what is in a page in the screen's own pixels, so on a scaled screen the page ends below its window.
        let dense = f64::from_bits(self.dense.load(Ordering::Relaxed));
        let own = dense > 1.0 && matches!((whole, seen), (Some(f), Some(p)) if p.1 + p.3 > f.1 + f.3 + 4);
        // Firefox gives nothing at all when asked for more than there is.
        let most = if kit == "Gecko" { -1 } else { 2000i32 };
        let values = join_all(picked.iter().map(|(i, r)| async move {
            match *r {
                "textbox" | "terminal" if i.7 != 40 && i.5.iter().any(|f| f.ends_with(".Text")) => {
                    let mut t = self.call::<_, String>(&i.0, "org.a11y.atspi.Text", "GetText", &(0i32, most)).await.unwrap_or_default();
                    // Nor does LibreOffice, but only for its documents.
                    if t.is_empty() && i.7 == PARAGRAPH {
                        t = self.call(&i.0, "org.a11y.atspi.Text", "GetText", &(0i32, -1i32)).await.unwrap_or_default();
                    }
                    let t = t.trim();
                    if *r == "terminal" { t.lines().rev().take(12).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n") } else { t.chars().take(if i.7 == PARAGRAPH { 300 } else { 200 }).collect() }
                }
                // How many letters there are is all anyone learns of it.
                "textbox" if i.7 == 40 => {
                    let n: Option<i32> = self.property(&i.0, "org.a11y.atspi.Text", "CharacterCount").await;
                    if n.unwrap_or(0) > 0 { "•••".into() } else { String::new() }
                }
                "slider" | "spinner" | "progress" => {
                    let (v, lo, hi) = tokio::join!(self.number(&i.0, "CurrentValue"), self.number(&i.0, "MinimumValue"), self.number(&i.0, "MaximumValue"));
                    match (v, lo, hi) {
                        (Some(v), Some(lo), Some(hi)) if hi > lo && hi < 1e9 => format!("{v} ({lo} to {hi})"),
                        // Firefox has the parts of a date and of a time at 0 whatever is in them; only their text says it.
                        (Some(0.0), ..) if *r == "spinner" => {
                            let t = self.held(&i.0).await;
                            t.trim().parse::<u32>().map_or(if t.is_empty() { "0".into() } else { String::new() }, |n| n.to_string())
                        }
                        (Some(v), ..) => v.to_string(),
                        _ => String::new(),
                    }
                }
                _ => String::new(),
            }
        }))
        .await;
        // What lies on top, and all that it covers: its own box, or that of what is drawn around it to keep the rest from being used.
        let on_top = |q: &Item| BOXES.contains(&q.7) || bits(&q.9) >> MODAL & 1 == 1;
        let over = picked.iter().rev().find_map(|p| up(p.0).take_while(|q| q.0 != frame && q.7 != PAGE).find(|q| on_top(q)));
        let covers: Vec<(Ref, Extents)> = match over {
            Some(o) => {
                let all: Vec<Ref> = std::iter::once(o).chain(up(o).take_while(|q| q.0 != frame && q.7 != PAGE).take(4)).map(|q| q.0.clone()).collect();
                let boxes = self.each(&all, |r| self.extents(r.clone())).await;
                all.into_iter().zip(boxes).filter_map(|(r, b)| Some((r, b?))).collect()
            }
            None => vec![],
        };
        let shuts = over.is_some_and(|o| bits(&o.9) >> MODAL & 1 == 1);
        let under = |i: &Item, b: Extents| {
            let (x, y) = (b.0 + b.2 / 2, b.1 + b.3 / 2);
            !covers.is_empty() && i.0 != covers[0].0 && !up(i).any(|q| q.0 == covers[0].0) && over.is_some_and(|o| above(i, PAGE) == above(o, PAGE))
                && (shuts || covers.iter().any(|(r, c)| x >= c.0 && x < c.0 + c.2 && y >= c.1 && y < c.1 + c.3 && !up(i).any(|q| q.0 == *r)))
        };
        let over = over.map(|o| clip(&o.6, 60));
        // A date or a time comes as a field for each of its parts: told as one, and filled in as one.
        let mut whole_of: HashMap<Ref, usize> = HashMap::new();
        let mut moments: Vec<Moment> = vec![];
        for (n, (i, r)) in picked.iter().enumerate() {
            if !matches!(*r, "spinner" | "textbox" | "button") {
                continue;
            }
            let Some(q) = up(i).take(6).find(|q| q.7 == DATED || GROUPS.contains(&q.7) && !q.6.is_empty()) else { continue };
            // One that can be written in is a field for a number by itself, as for how many hours; a browser's own parts can't.
            let part = if *r == "spinner" && bits(&i.9) >> EDITABLE & 1 == 1 { None } else { Part::of(r, &i.6, &values[n]) };
            if let Some(m) = moments.iter_mut().find(|m| m.at == q.0) {
                m.parts.extend(part.map(|p| (i.0.clone(), p, values[n].clone())));
                m.all.push(i.0.clone());
            } else {
                moments.push(Moment { at: q.0.clone(), parts: part.map(|p| (i.0.clone(), p, values[n].clone())).into_iter().collect(), all: vec![i.0.clone()], node: None });
            }
        }
        for m in moments.iter_mut().filter(|m| m.parts.len() > 1) {
            told_apart(&mut m.parts);
            // What has a part twice isn't one date or time but several.
            let twice = m.parts.iter().enumerate().any(|(n, p)| m.parts[..n].iter().any(|q| q.1 == p.1));
            // Nothing else is in it, but for a button that opens a calendar.
            let q = by[&m.at];
            let bare = picked.iter().filter(|p| !m.all.contains(&p.0.0) && p.1 != "text" && up(p.0).take(6).any(|q| q.0 == m.at)).count() == 0;
            let fields = m.all.iter().filter(|r| by[*r].7 != 43).count();
            m.node = moment(&m.parts.iter().map(|p| (p.1, p.2.clone())).collect::<Vec<_>>()).filter(|_| bare && !twice && fields == m.parts.len()).map(|(what, value)| (q, what, value));
        }
        moments.retain(|m| m.node.is_some());
        for (n, m) in moments.iter().enumerate() {
            whole_of.extend(m.all.iter().map(|r| (r.clone(), n)));
        }
        let boxes_of = self.each(&moments, |m| self.extents(m.at.clone())).await;
        let mut told_of: HashSet<usize> = HashSet::new();
        let (mut nodes, mut text, mut flat) = (vec![], vec![], vec![]);
        let mut ids = self.ids.lock().unwrap();
        let mut pieces: Vec<Piece> = vec![];
        let place_of = |r: &Ref| order.get(r).copied().unwrap_or(usize::MAX);
        let named = |i: &Item| match (clip(&i.6, 60), BOXES.contains(&i.7) || bits(&i.9) >> MODAL & 1 == 1) {
            (n, true) if n.is_empty() => "a dialog, on top".into(),
            (n, true) => format!("dialog: {n}, on top"),
            (n, false) => n,
        };
        // The groups something is in, and whether that lies on top.
        let around_it = |i: &Item| {
            let mut all: Vec<&Item> = up(i).take_while(|q| q.0 != frame).collect();
            // In a page, what is around the page is of no interest.
            if let Some(n) = all.iter().rposition(|q| q.7 == PAGE) {
                all.truncate(n);
            }
            let on_top = |q: &Item| BOXES.contains(&q.7) || bits(&q.9) >> MODAL & 1 == 1;
            let top = all.iter().any(|q| on_top(q));
            let mut groups: Vec<(usize, String)> = vec![];
            for q in all.iter().rev().filter(|q| GROUPS.contains(&q.7) && (!q.6.trim().is_empty() || on_top(q)) || q.7 == PAGE && !q.6.trim().is_empty()) {
                let name = named(q);
                if groups.last().is_none_or(|g| g.1 != name) {
                    groups.push((place_of(&q.0), name));
                }
            }
            (groups, top)
        };
        let piece = |i: &Item, b: Extents, text: String, name: &str, what: What| {
            let (groups, top) = around_it(i);
            let row = up(i).find(|q| ROWS.contains(&q.7));
            Piece { area: b, text, name: name.into(), what, row: row.map(|q| place_of(&q.0)), cells: row.is_some_and(|q| q.7 == ROW), flow: if i.7 == 73 { Some(place_of(&i.0)) } else { up(i).take(4).find(|q| q.7 == 73).map(|q| place_of(&q.0)) }, groups, top }
        };
        // Pictures without a word to them count for how much of the window has to be seen.
        let room = seen.or(whole).map_or(0, |b| b.2 as i64 * b.3 as i64).max(1);
        let mut drawn = 0i64;
        let mut words = vec![];
        let scale = |i: &Item| if own && above(i, PAGE).is_some() { dense } else { 1.0 };
        let place = |i: &Item, b: (i32, i32, i32, i32)| {
            let k = scale(i);
            off.filter(|_| b.2 > 0).map(|o| [b.0 as f64 / k + o.0, b.1 as f64 / k + o.1, b.2 as f64 / k, b.3 as f64 / k])
        };
        // The page's own box is counted as what is in it.
        let view = seen.and_then(|b| {
            let k = if own { dense } else { 1.0 };
            off.map(|o| [b.0 as f64 / k + o.0, b.1 as f64 / k + o.1, b.2 as f64 / k, b.3 as f64 / k])
        });
        let web = |i: &Item, a: Option<[f64; 4]>| {
            above(i, PAGE).is_some() && matches!((view, a), (Some(v), Some(a)) if within(v, a))
        };
        // A browser's own buttons, the same in every look, take one line.
        let (mut rim, mut nameless, mut empty, browser) = (vec![], vec![], vec![], page_now.browser());
        let (mut sheets, mut keys) = (vec![], false);
        let close = |a: Extents, b: Extents| [(a.0, b.0), (a.1, b.1), (a.2, b.2), (a.3, b.3)].iter().all(|(a, b)| (a - b).abs() <= 6);
        for (((i, r), b), v) in picked.into_iter().zip(boxes).zip(values) {
            let unseen = b.is_some_and(|b| b.2 * b.3 <= 1);
            let b = b.unwrap_or((0, 0, 0, 0));
            let around = browser && above(i, PAGE).is_none();
            if r == "picture" {
                let (t, big) = (if hint(&i.6) { String::new() } else { clip(&i.6, 80) }, b.2 >= 90 && b.3 >= 60);
                let canvas = matches!(i.7, 6 | 18);
                let least = if i.7 == SECTION { 12 } else { 24 };
                // Drawings often lie one upon another.
                if around || b.2 < least || b.3 < least || !canvas && t.is_empty() && !big || canvas && sheets.iter().any(|s: &(Extents, String)| s.1 == t && close(s.0, b)) {
                    continue;
                }
                if canvas {
                    sheets.push((b, t.clone()));
                }
                if !matches!(i.7, 27 | SECTION) || t.is_empty() {
                    drawn += b.2 as i64 * b.3 as i64;
                }
                let a = place(i, b);
                let at = a.filter(|_| big).map_or(String::new(), |a| format!(" [{:.0},{:.0},{:.0},{:.0}]", a[0], a[1], a[2], a[3]));
                let kind = if canvas { "canvas" } else if i.7 == 107 { "video" } else { "picture" };
                let line = format!("({kind}{at}{}{t})", if t.is_empty() { "" } else { " " });
                flat.push(format!("- {line}"));
                pieces.push(piece(i, b, line, &t, What::Words));
                words.push(Node { id: 0, at: i.0.clone(), name: if t.is_empty() { kind.into() } else { t }, role: kind, value: String::new(), states: bits(&i.9) | 1 << SENSITIVE, area: a, password: false, behind, web: false, rim: around, under: under(i, b), parts: vec![], raw: b, scale: scale(i) });
                continue;
            }
            if r == "progress" {
                let line = format!("{}{v}", if i.6.is_empty() { "progress: ".into() } else { format!("{}: ", clip(&i.6, 60)) });
                if !around && !v.is_empty() {
                    flat.push(format!("- {line}"));
                    pieces.push(piece(i, b, line, "", What::Words));
                }
                continue;
            }
            // Said to show, but nobody can see it: a hint that waits for the pointer.
            if r == "text" && unseen {
                continue;
            }
            if r == "text" {
                let t = clip(&i.6, if i.7 == 73 || i.7 == 116 { 300 } else { 140 });
                if !t.is_empty() {
                    let heading = i.7 == HEADING;
                    flat.push(format!("{} {t}", if heading { "#" } else { "-" }));
                    if !around {
                        pieces.push(piece(i, b, t.clone(), &t, if heading { What::Heading } else { What::Words }));
                    }
                    words.push(Node { id: 0, at: i.0.clone(), name: t, role: if heading { "heading" } else { r }, value: String::new(), states: bits(&i.9) | 1 << SENSITIVE, area: place(i, b), password: false, behind, web: false, rim: around, under: under(i, b), parts: vec![], raw: b, scale: scale(i) });
                }
                continue;
            }
            // A button with just a picture has its name in its tooltip.
            if r == "cell" && !around {
                // Only a sheet's cells are worked one by one; those of a plain table are read.
                let t = clip(&i.6, 90);
                if t.is_empty() || bits(&i.9) & (1 << FOCUSABLE | 1 << SELECTABLE | 1 << SELECTED) == 0 {
                    if !t.is_empty() {
                        flat.push(format!("- {t}"));
                        words.push(Node { id: 0, at: i.0.clone(), name: t.clone(), role: r, value: String::new(), states: bits(&i.9) | 1 << SENSITIVE, area: place(i, b), password: false, behind, web: false, rim: false, under: under(i, b), parts: vec![], raw: b, scale: scale(i) });
                    } else if i.7 == CELL && above(i, ROW).is_some() {
                        empty.push(place(i, b));
                    }
                    let what = if t.is_empty() { What::Gap } else { What::Words };
                    pieces.push(piece(i, b, t.clone(), &t, what));
                    continue;
                }
            }
            // Its box to type in has no name, but the list beside it does.
            let beside = || if office && r == "textbox" { up(i).take(2).find(|q| q.7 == COMBO).and_then(|q| items.iter().find(|c| c.2 == q.0 && c.7 == COMBO)).map(|c| c.6.clone()).unwrap_or_default() } else { String::new() };
            let name = [i.6.clone(), label_below(i), i.8.clone(), beside()].into_iter().map(|n| clip(&n, 200)).find(|n| !n.is_empty() && !hint(n)).unwrap_or_default();
            if r == "listitem" && crate::scene::mark(&name) {
                continue;
            }
            // What can be pressed is told of also without one, and where it is.
            let bare = name.is_empty() && !["textbox", "terminal", "slider", "spinner"].contains(&r);
            if bare && (around || b.2 < 3 || b.3 < 3 || !["button", "link", "checkbox", "radio", "toggle", "switch", "combobox", "menuitem", "tab"].contains(&r)) {
                continue;
            }
            let id = number(&mut ids, &i.0);
            let mut n = Node {
                id,
                at: i.0.clone(),
                name,
                role: r,
                value: v,
                // LibreOffice doesn't say of the text of a document that it can be worked.
                states: bits(&i.9) | if office && matches!(i.7, PARAGRAPH | TABLE) { 1 << SENSITIVE } else { 0 },
                area: place(i, b),
                password: i.7 == 40,
                behind,
                web: web(i, place(i, b)),
                rim: around,
                under: under(i, b),
                parts: vec![],
                raw: b,
                scale: scale(i),
            };
            if sheet_now.is_some() && Some(&i.0) == grid.as_ref() {
                // Told of by its rows; here it only counts as what may have the keyboard.
                keys = n.has(FOCUSED);
                nodes.push(n);
                continue;
            }
            if let Some(l) = labels.get(&i.0) {
                n.value = std::mem::replace(&mut n.name, clip(l, 200));
            }
            let (known, choice) = options.get(&i.0).cloned().unwrap_or_default();
            if let Some(&m) = whole_of.get(&i.0) {
                nodes.push(n);
                if told_of.insert(m) {
                    let (moment, b) = (&moments[m], boxes_of[m].unwrap_or(b));
                    let Some((q, what, value)) = &moment.node else { continue };
                    let id = number(&mut ids, &q.0);
                    let name = [q.6.clone(), q.8.clone()].into_iter().map(|n| clip(&n, 200)).find(|n| !n.is_empty()).unwrap_or_default();
                    let like = if value.is_empty() { format!(" (empty, like {})", match *what { "date" => "2027-01-31", "time" => "14:30", _ => "2027-01-31T14:30" }) } else { format!(" = \"{value}\"") };
                    let line = format!("d{id} {what} \"{}\"{like}", clip(&name, 90));
                    flat.push(line.clone());
                    pieces.push(piece(q, b, line, &name, What::Control));
                    nodes.push(Node { id, at: q.0.clone(), name, role: what, value: value.clone(), states: bits(&q.9) | 1 << SENSITIVE, area: place(q, b), password: false, behind, web: web(q, place(q, b)), rim: false, under: under(q, b), parts: moment.parts.iter().map(|p| (p.0.clone(), p.1)).collect(), raw: b, scale: scale(q) });
                }
                continue;
            }
            let choice = if choice.is_empty() || n.states >> EXPANDED & 1 == 1 { String::new() } else { format!("options: {}", clip(&choice.join(" | "), 160)) };
            let picked_in = chosen.get(&i.0).cloned().unwrap_or(known);
            let val = if n.role == "combobox" && n.value.is_empty() { clip(&picked_in, 60) } else { n.value.clone() };
            if n.role == "combobox" {
                n.value.clone_from(&val);
            }
            let mut st: Vec<&str> = state(n.states);
            if n.role == "textbox" && n.has(READ_ONLY) && n.has(SENSITIVE) {
                st.push("read only");
            }
            if !choice.is_empty() {
                st.push(&choice);
            }
            if around {
                if n.role != "tab" {
                    rim.push(format!("{}{}", clip(&n.name, 40), if st.is_empty() { String::new() } else { format!(" ({})", st.join(", ")) }));
                }
                if let ("textbox" | "combobox", Some(a)) = (n.role, n.area) && page_now.bar.as_ref().is_none_or(|b| b.1[2] < a[2]) {
                    page_now.bar = Some((n.at.clone(), a));
                }
                nodes.push(n);
                continue;
            }
            if bare {
                let at = n.area.map_or(String::new(), |a| format!(" at {:.0},{:.0}", a[0] + a[2] / 2.0, a[1] + a[3] / 2.0));
                let st = if st.is_empty() { String::new() } else { format!(" ({})", st.join(", ")) };
                nameless.push(format!("d{id} {r}{at}{st}"));
                // For programs too, which else have only its place.
                flat.push(format!("d{id} {r} \"\"{st}"));
                nodes.push(n);
                continue;
            }
            let line = format!(
                "d{id} {r} \"{}\"{}{}",
                clip(&n.name, 90),
                if val.is_empty() { String::new() } else { format!(" = \"{val}\"") },
                if st.is_empty() { String::new() } else { format!(" ({})", st.join(", ")) }
            );
            flat.push(line.clone());
            pieces.push(piece(i, b, line, &n.name, What::Control));
            nodes.push(n);
        }
        text.extend(crate::scene::lines(pieces));
        if let (Some(s), Some(o)) = (sheet_now, off) {
            let mid = |b: &Extents| (b.0 as f64 + o.0 + b.2 as f64 / 2.0, b.1 as f64 + o.1 + b.3 as f64 / 2.0);
            let columns: Vec<String> = s.columns.iter().enumerate().map(|(n, b)| format!("{} {:.0}", letters(s.left + n as i32), mid(b).0)).collect();
            let mut all = vec![format!("- the sheet{}, in view to {}{}; a cell is clicked by its place, x of its column, y of its row: {}", if keys { " (focused)" } else { "" }, letters(s.right), s.end + 1, columns.join(", "))];
            for (n, b, cells) in &s.rows {
                all.push(format!("- row {} (y {:.0}): {}", n + 1, mid(b).1, cells.iter().map(|c| clip(&c.1, 60)).collect::<Vec<_>>().join(" | ")));
                for ((at, cell), c) in cells.iter().zip(&s.columns).filter(|c| !c.0.1.trim().is_empty()) {
                    let area = [c.0 as f64 + o.0, b.1 as f64 + o.1, c.2 as f64, b.3 as f64];
                    words.push(Node { id: 0, at: at.clone(), name: clip(cell, 90), role: "cell", value: String::new(), states: 1 << SENSITIVE | 1 << SHOWING, area: Some(area), password: false, behind, web: false, rim: false, under: false, parts: vec![], raw: (c.0, b.1, c.2, b.3), scale: 1.0 });
                }
            }
            flat.extend(all.iter().cloned());
            // Before the bars and buttons, which are the same every time.
            text.splice(0..0, all);
        }
        if page_now.at.is_some() && text.is_empty() && nameless.is_empty() {
            // A browser gives no address either for a page that is still being sent.
            let coming = busy || page_now.url.is_empty() && page_now.browser();
            text.push(format!("(Nothing of the page can be read{}.)", if coming { " yet: it is still loading; wait(words) goes on when they are there" } else { ": it may be all picture" }));
        }
        flat.dedup();
        let sheet: Vec<[f64; 4]> = empty.into_iter().flatten().collect();
        if let (true, Some(a)) = (sheet.len() >= 6, sheet.first()) {
            text.push(format!("(an empty cell is clicked by its place; the first is at {:.0},{:.0}, each {:.0}×{:.0})", a[0] + a[2] / 2.0, a[1] + a[3] / 2.0, a[2], a[3]));
        }
        if !nameless.is_empty() {
            let more = nameless.len().saturating_sub(12);
            nameless.truncate(12);
            text.push(format!("(without a name: {}{})", nameless.join("; "), if more > 0 { format!("; and {more} more") } else { String::new() }));
        }
        if left > 0 {
            text.push(format!("(and {left} more things than can be told; `read` finds nothing of them, scroll to them or take a picture)"));
        }
        rim.retain(|r| !USUAL.contains(&r.split(" (").next().unwrap_or(r).to_lowercase().as_str()));
        if !rim.is_empty() {
            text.push(format!("(the browser's own: {})", clip(&rim.join(" | "), 200)));
        }
        // The window goes by the page in it, with the browser's name after it.
        let title = page_now.tabs.get(page_now.tab).map(|t| t.1.clone()).filter(|t| !t.is_empty()).unwrap_or(title);
        let window = Window { app: app_name, title, text, flat, mute, pictorial: drawn * 5 > room, page: page_now };
        Ok(Look { window, nodes, words, gaps: sheet, stood: (mine.cloned(), view), over })
    }

    /// Finds a control by `d12` or by name in the last description.
    pub fn find(&self, on: &str) -> Option<Node> {
        self.sought(on, false).ok().flatten()
    }

    /// The same, or the names of those it can't be told apart from: pressing either could be wrong.
    /// `field`: only what takes a text, a number or a choice.
    pub fn sought(&self, on: &str, field: bool) -> Result<Option<Node>, Vec<String>> {
        let l = self.last.lock().unwrap();
        if let Some(id) = numbered(on) {
            return Ok(l.iter().find(|n| n.id == id).cloned());
        }
        let best = matching::best(45.0, l.iter().filter(|n| !field || FIELDS.contains(&n.role)).map(|n| {
            let s = matching::score(on, &n.name, n.role);
            // One that goes by the very name is waited for while it is off, rather than another taken.
            let off = if n.has(SENSITIVE) { 0.0 } else if s >= 98.0 { 0.5 } else { 20.0 };
            (s - off - if n.rim { 15.0 } else { 0.0 } - if n.under { 30.0 } else { 0.0 }, n.name.clone(), n.clone())
        }))?;
        // Of the people in a list one is as likely meant as the other, however long the rest of the row is.
        if best.as_ref().is_some_and(|n| matching::ROWS.contains(&n.role)) {
            let names = matching::namesakes(on, l.iter().filter(|n| matching::ROWS.contains(&n.role) && !n.under).map(|n| n.name.as_str()));
            if !names.is_empty() {
                return Err(names);
            }
        }
        Ok(best)
    }

    /// What the rows of its lists are called.
    pub fn rows(&self, beside: &Node) -> Vec<String> {
        // Those of its own list: they stand under one another. What folder it is in, say, is another list.
        let one = |n: &Node| n.area.zip(beside.area).is_none_or(|(a, b)| (a[0] - b[0]).abs() <= 8.0 && (a[2] - b[2]).abs() <= 8.0);
        let mut all: Vec<String> = self.last.lock().unwrap().iter().filter(|n| matching::ROWS.contains(&n.role) && one(n)).map(|n| matching::heading(&n.name).to_string()).filter(|h| !h.is_empty()).collect();
        all.sort();
        all.dedup();
        all
    }

    /// The control that went by this number or name, where the app has since made it anew or changed what it says: the number's by its name, else
    /// what stands in its place as the same kind of thing under the same name but for how many there are ("Inbox (4)" for "Inbox (3)").
    pub fn again(&self, on: &str) -> Option<Node> {
        let had = self.had.lock().unwrap();
        let l = self.last.lock().unwrap();
        let off = |n: &Node, at: &[f64; 4]| n.area.map_or(f64::MAX, |a| (a[0] - at[0]).abs() + (a[1] - at[1]).abs());
        if let Some(id) = numbered(on) {
            let (role, name, at, _, [_, seen]) = had.get(&id)?;
            let was = matching::countless(name);
            // Of a row that was taken away the button is gone with it: another row's, called the same, isn't it.
            let twin = had.iter().any(|(i, w)| *i != id && w.0 == *role && w.4[0] <= *seen && w.4[1] >= *seen && [&w.1, &w.3].iter().any(|n| matching::countless(n) == was));
            if was.is_empty() || twin {
                return None;
            }
            let mut same = l.iter().filter(|n| n.role == *role && n.name == *name);
            return match (same.next(), same.next()) {
                (Some(n), None) => Some(n.clone()),
                (Some(_), Some(_)) => None,
                (None, _) => l.iter().find(|n| n.role == *role && (n.id == id || off(n, at) < 4.0) && matching::countless(&n.name) == was).cloned(),
            };
        }
        let goes = |w: &Was| matching::score(on, &w.1, w.0).max(matching::score(on, &w.3, w.0));
        let (id, (role, _, at, ..)) = had.iter().map(|w| (goes(w.1), w)).filter(|s| s.0 >= 84.0).max_by(|a, b| a.0.total_cmp(&b.0))?.1;
        let was = matching::countless(on);
        l.iter().find(|n| n.role == *role && (n.id == *id || off(n, at) < 4.0) && !was.is_empty() && matching::countless(&n.name) == was).cloned()
    }

    /// What can be pressed at a place, as last seen: the smallest control there, else a small one that the place is just beside.
    fn under(&self, x: f64, y: f64) -> Option<Node> {
        let l = self.last.lock().unwrap();
        let away = |a: [f64; 4]| (a[0] - x).max(x - a[0] - a[2]).max(a[1] - y).max(y - a[1] - a[3]).max(0.0);
        let near = l.iter().filter_map(|n| n.area.map(|a| (away(a), a[2] * a[3], n))).filter(|n| n.0 == 0.0 || n.0 <= 6.0 && n.1 < 2500.0);
        near.min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))).map(|n| n.2.clone())
    }

    /// Whether a place only just misses a small control, as last seen.
    pub fn beside(&self, (x, y): (f64, f64)) -> bool {
        self.under(x, y).is_some_and(|n| !n.holds(x, y))
    }

    /// What a click at a place lands on, going by the last look, in words for after "clicked x,y"; and where to click: onto a small control that
    /// it only just misses. Says nothing where nothing is known.
    pub async fn at_place(&self, (x, y): (f64, f64), window: u64, windows: &[Value]) -> (String, (f64, f64)) {
        let unknown = (String::new(), (x, y));
        let (stood, frame) = (self.stood.lock().unwrap().0.clone(), self.page.lock().unwrap().frame.clone());
        // Only of the window that was looked at, standing where it did then.
        let (Some(was), Some(frame)) = (stood, frame) else { return unknown };
        if was["id"] != window || !windows.iter().any(|w| ["id", "x", "y", "w", "h"].iter().all(|k| w[*k] == was[*k])) {
            return unknown;
        }
        let told = |n: &Node| {
            let what = if n.name.is_empty() { format!("a {} without a name (d{})", n.role, n.id) } else { format!("{} \"{}\"", n.role, clip(&n.name, 60)) };
            format!(", on {what}{}", if n.has(SENSITIVE) { "" } else { ", which is disabled" })
        };
        let near = self.under(x, y);
        if let Some(n) = near.as_ref().filter(|n| n.holds(x, y)) {
            return if self.stays(n).await { (told(n), (x, y)) } else { unknown };
        }
        // Where the place is by the window's own count, going by any control whose place is known both ways.
        let Some(n) = near.clone().or_else(|| self.last.lock().unwrap().iter().find(|n| n.area.is_some()).cloned()) else { return unknown };
        let Some(area) = n.area else { return unknown };
        let at = (n.raw.0 as f64 + (x - area[0]) / n.scale, n.raw.1 as f64 + (y - area[1]) / n.scale);
        match self.thing(&frame, at).await {
            // Something else is there: words, or a drawing or picture, which is for clicking by place.
            Some((name, false)) if name.is_empty() => unknown,
            Some((name, false)) => (format!(", on \"{}\", which is no control", clip(&name, 60)), (x, y)),
            Some(_) => match near {
                Some(n) if self.stays(&n).await => match n.area {
                    Some(b) => (told(&n), (b[0] + b[2] / 2.0, b[1] + b[3] / 2.0)),
                    None => unknown,
                },
                _ => (", where no control was seen: look whether it did anything".into(), (x, y)),
            },
            None => unknown,
        }
    }

    /// What the window last looked at has above its page. None where there is no page, or its place isn't known.
    pub async fn above_page(&self) -> Option<[f64; 4]> {
        let (page, was) = (self.page.lock().unwrap().at.clone()?, self.stood.lock().unwrap().0.clone()?);
        let n = self.last.lock().unwrap().iter().find(|n| n.area.is_some()).cloned()?;
        let raw = self.extents(page).await?;
        let [x, y, w, h] = ["x", "y", "w", "h"].map(|k| was[k].as_f64().unwrap_or(0.0));
        let high = n.area?[1] + (raw.1 - n.raw.1) as f64 * n.scale - y;
        (high > 0.0 && high < h).then_some([x, y, w, high])
    }

    /// Whether a control is still where it was seen.
    async fn stays(&self, n: &Node) -> bool {
        self.extents(n.at.clone()).await == Some(n.raw)
    }

    /// The innermost thing at a place of a window: its name, and whether it has other things in it, so that the place is between them.
    async fn thing(&self, frame: &Ref, (x, y): (f64, f64)) -> Option<(String, bool)> {
        let mut at = frame.clone();
        for _ in 0..40 {
            let kids: Vec<Ref> = self.call(&at, ACC, "GetChildren", &()).await.ok()?;
            let boxes = self.each(&kids, |k| self.extents(k.clone())).await;
            let here = |b: &(i32, i32, i32, i32)| x >= b.0 as f64 && x < (b.0 + b.2) as f64 && y >= b.1 as f64 && y < (b.1 + b.3) as f64;
            let inner = kids.iter().zip(boxes).filter_map(|(k, b)| b.filter(here).map(|b| (b.2 as i64 * b.3 as i64, k))).min_by_key(|k| k.0);
            let Some((_, next)) = inner else { return Some((if kids.is_empty() { self.name(&at).await } else { String::new() }, !kids.is_empty())) };
            at = next.clone();
        }
        None
    }

    /// A control of the last description where it is now: the page may have moved under it since. None if it is gone or out of view,
    /// or its window is not where it stood. `quiet`: for how long nothing has moved on the screen, if anybody looks at it.
    /// `idle`: how long ago the last act was over, whose effect on the page may be told of only later.
    pub async fn now(&self, mut n: Node, windows: &[Value], quiet: Duration, idle: Duration) -> Option<Node> {
        let (was, view) = self.stood.lock().unwrap().clone();
        if let Some(was) = was {
            let w = windows.iter().find(|w| ["id", "x", "y", "w", "h"].iter().all(|k| w[*k] == was[*k]))?;
            // Another window may have come over it, or gone.
            n.behind = w["id"].as_u64().filter(|_| w["focused"] != true);
        }
        let Some(area) = n.area else { return Some(n) };
        if self.state(&n.at).await >> SHOWING & 1 == 0 {
            return None;
        }
        let raw = match self.extents(n.at.clone()).await? {
            // Just where it was seen, and nothing has been done that could be moving it.
            b if b == n.raw && idle > SCROLLED => b,
            _ => self.still(&n.at, AT_REST.saturating_sub(quiet)).await?,
        };
        if raw.2 <= 0 {
            return None;
        }
        let now = moved(area, n.raw, raw, n.scale);
        (n.area, n.raw) = (Some(now), raw);
        // Partly out of the page, a click there would land on what is around it.
        n.web &= view.is_none_or(|v| within(v, now));
        Some(n)
    }

    /// What lies on top in the window last looked at, for saying that something is covered by it, with what it has to press.
    pub fn over(&self) -> String {
        let name = self.over.lock().unwrap().clone().unwrap_or_default();
        let has: Vec<String> = self.last.lock().unwrap().iter().filter(|n| !n.under && !n.rim && n.role == "button" && !n.name.is_empty()).take(5).map(|n| n.name.clone()).collect();
        format!("{}{}", if name.is_empty() { "a dialog".into() } else { format!("\"{name}\"") }, if has.is_empty() { String::new() } else { format!(" (it has: {})", has.join(" | ")) })
    }

    /// The page in the window last looked at goes on below what is in view.
    pub fn longer(&self) -> bool {
        self.page.lock().unwrap().screens.is_some_and(|(long, above)| long - above > 1.05)
    }

    /// How long the page is still too new for mouse and keyboard: Firefox drops what comes in the first 100 ms and three frames of one.
    pub fn unripe(&self) -> Duration {
        let app = self.page.lock().unwrap().at.as_ref().map(|p| p.0.clone());
        let firefox = app.is_some_and(|a| self.kits.lock().unwrap().get(&a).is_some_and(|k| k == "Gecko"));
        let since = self.since.lock().unwrap().filter(|_| firefox);
        since.map_or(Duration::ZERO, |t| Duration::from_millis(200).saturating_sub(t.elapsed()))
    }

    /// The page in the window last looked at was still loading.
    pub fn loading(&self) -> bool {
        let page = self.page.lock().unwrap();
        // Chromium has nothing at all of one that is still being sent, not even its address.
        page.busy || page.url.is_empty() && page.browser()
    }

    /// What has come into the window that wasn't there `before` and may be chosen by this name, each with how well it fits: the best first, and of those alike the one nearest to `by`.
    pub fn choice(&self, name: &str, before: &HashSet<Ref>, by: &Node) -> Vec<(f32, Node)> {
        let (l, words) = (self.last.lock().unwrap(), self.words.lock().unwrap());
        let new = l.iter().filter(|n| !["textbox", "combobox", "link"].contains(&n.role)).chain(words.iter()).filter(|n| !n.rim && n.area.is_some() && !before.contains(&n.at));
        let mut fit: Vec<(f32, Node)> = new.map(|n| (matching::score(name, &n.name, n.role), n.clone())).filter(|s| s.0 >= 60.0).collect();
        let far = |n: &Node| n.area.zip(by.area).map_or(0.0, |(a, b)| (a[0] - b[0]).abs() + (a[1] - b[1]).abs());
        fit.sort_by(|a, b| b.0.total_cmp(&a.0).then(far(&a.1).total_cmp(&far(&b.1))));
        fit
    }

    /// The names of what has come into the window that wasn't there `before`.
    pub fn fresh(&self, before: &HashSet<Ref>) -> Vec<String> {
        self.last.lock().unwrap().iter().chain(self.words.lock().unwrap().iter()).filter(|n| !n.rim && !n.name.is_empty() && !before.contains(&n.at)).map(|n| clip(&n.name, 40)).collect()
    }

    /// What had the keyboard in the window last looked at.
    pub fn keyboard(&self) -> Option<Ref> {
        self.last.lock().unwrap().iter().find(|n| n.has(FOCUSED)).map(|n| n.at.clone())
    }

    /// The entry that an open list is at.
    pub fn at_entry(&self, name: &str) -> bool {
        self.last.lock().unwrap().iter().any(|n| n.has(FOCUSED) && matching::norm(&n.name) == matching::norm(name))
    }

    /// Whether the entry `name` is chosen. None where it isn't in the window last looked at, or doesn't say.
    pub fn taken(&self, name: &str, before: &HashSet<Ref>) -> Option<bool> {
        let l = self.last.lock().unwrap();
        l.iter().find(|n| n.name == name && !before.contains(&n.at) && (n.has(SELECTABLE) || n.has(CHECKABLE))).map(|n| n.has(SELECTED) || n.has(CHECKED))
    }

    /// All that is in a list which the browser has opened outside the page, as Firefox does.
    pub async fn unfolded(&self, before: &HashSet<Ref>) -> Vec<String> {
        let one = self.last.lock().unwrap().iter().find(|n| n.rim && n.role == "menuitem" && !before.contains(&n.at)).map(|n| n.at.clone());
        let Some(one) = one else { return vec![] };
        match self.above(&one).await {
            Some(list) => self.options(&list, 2000).await.1,
            None => vec![],
        }
    }

    /// The same control in the window as it was last looked at.
    pub fn same(&self, n: &Node) -> Option<Node> {
        self.last.lock().unwrap().iter().find(|m| m.at == n.at).cloned()
    }

    /// There is a field for a date or a time in the window.
    pub fn dated(&self) -> bool {
        self.last.lock().unwrap().iter().any(|n| !n.parts.is_empty())
    }

    /// All that is in the window last looked at. `open`: but for the entries of lists and menus.
    pub fn there(&self, open: bool) -> HashSet<Ref> {
        self.last.lock().unwrap().iter().filter(|n| !open || !matches!(n.role, "listitem" | "menuitem")).chain(self.words.lock().unwrap().iter()).map(|n| n.at.clone()).collect()
    }

    /// Whether a drop-down that is shut takes the letters of what is to be chosen: those that the browser itself makes, and Qt's.
    pub fn by_letters(&self, n: &Node) -> bool {
        n.web || self.kits.lock().unwrap().get(&n.at.0).is_some_and(|k| k == "Qt")
    }

    /// What there is to choose from in a drop-down that says so while it is shut, and what is chosen.
    pub async fn choices(&self, n: &Node) -> (String, Vec<String>) {
        self.options(&n.at, 2000).await
    }

    /// How many times a page was moved to bring something into view: places on it from before are others since.
    pub fn scrolls(&self) -> u32 {
        self.scrolled.load(Ordering::Relaxed)
    }

    /// Whether it isn't where it was found any more.
    pub async fn shifted(&self, n: &Node) -> bool {
        n.area.is_some() && self.extents(n.at.clone()).await.is_some_and(|b| b != n.raw)
    }

    /// The control that stands where this one did, in a page that has made its content anew and says the very same in the same places: the numbers
    /// stay as they were told. If anything stands elsewhere, it could be the one of the next row.
    pub async fn redrawn(&self, n: &Node, windows: &[Value]) -> Option<Node> {
        let all = |of: &Mutex<Vec<Node>>| of.lock().unwrap().iter().filter(|n| !n.rim).cloned().collect::<Vec<Node>>();
        let (was, words) = (all(&self.last), all(&self.words));
        // What was only moved still has a size.
        if !was.iter().any(|w| w.at == n.at) || self.extents(n.at.clone()).await.is_some_and(|b| b.2 > 0 && b.3 > 0) {
            return None;
        }
        let same = |was: &[Node], now: &[Node]| was.len() == now.len() && was.iter().zip(now).all(|(a, b)| (a.role, a.raw, &a.name, &a.value, a.under) == (b.role, b.raw, &b.name, &b.value, b.under));
        // It may be read while only half of it is there.
        let end = Instant::now() + Duration::from_millis(250);
        loop {
            self.look(windows, None).await.ok()?;
            if same(&was, &all(&self.last)) && same(&words, &all(&self.words)) {
                break;
            }
            if Instant::now() > end {
                return None;
            }
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
        let (mut ids, mut last) = (self.ids.lock().unwrap(), self.last.lock().unwrap());
        for (a, b) in was.iter().zip(last.iter_mut().filter(|n| !n.rim)).filter(|(a, b)| a.at != b.at) {
            ids.0.remove(&a.at);
            ids.0.insert(b.at.clone(), a.id);
            b.id = a.id;
        }
        last.iter().find(|m| m.id == n.id).cloned()
    }

    /// Whether the control that went by this number is no more.
    pub async fn gone(&self, on: &str) -> bool {
        let Some(at) = self.numbered_ref(on) else { return false };
        !self.alive(&at).await
    }

    fn numbered_ref(&self, on: &str) -> Option<Ref> {
        numbered(on).and_then(|id| self.ids.lock().unwrap().0.iter().find(|i| *i.1 == id).map(|i| i.0.clone()))
    }

    /// Its box once it has stayed where it is for `quiet`; not waited for longer than a second and a half.
    async fn still(&self, at: &Ref, quiet: Duration) -> Option<(i32, i32, i32, i32)> {
        let end = Instant::now() + Duration::from_millis(1500);
        let (mut was, mut since) = (self.extents(at.clone()).await?, Instant::now());
        while since.elapsed() < quiet && Instant::now() < end {
            tokio::time::sleep(Duration::from_millis(20)).await;
            let now = self.extents(at.clone()).await?;
            if now != was {
                (was, since) = (now, Instant::now());
            }
        }
        Some(was)
    }

    /// The same among the plain words, which can only be pressed where they are. `sure`: only what is called so or begins so, not a sentence with these words in it.
    pub fn find_words(&self, on: &str, sure: bool) -> Option<Node> {
        let l = self.words.lock().unwrap();
        let (q, long) = (matching::norm(on), on.chars().count() + 20);
        l.iter().filter(|n| n.area.is_some() && (!sure || n.name.chars().count() <= long || matching::norm(&n.name).starts_with(&q)))
            .map(|n| (matching::score(on, &n.name, n.role) - if n.under { 30.0 } else { 0.0 }, n)).filter(|s| s.0 >= if s.1.under { 30.0 } else { 60.0 }).max_by(|a, b| a.0.total_cmp(&b.0)).map(|s| s.1.clone())
    }

    /// What takes the keyboard now, if that is a place to write.
    pub fn focused_field(&self) -> Option<Node> {
        self.last.lock().unwrap().iter().find(|n| n.has(FOCUSED) && (["textbox", "terminal"].contains(&n.role) || n.rim && n.role == "combobox")).cloned()
    }

    pub fn first_field(&self) -> Option<Node> {
        let l = self.last.lock().unwrap();
        l.iter().find(|n| n.has(FOCUSED) && ["textbox", "terminal"].contains(&n.role)).or(l.iter().find(|n| n.role == "textbox" && !n.rim)).cloned()
    }

    /// The places to write in the window.
    pub fn fields(&self) -> Vec<Node> {
        self.last.lock().unwrap().iter().filter(|n| matches!(n.role, "textbox" | "terminal") && !n.rim).cloned().collect()
    }

    /// The controls that go by just this name.
    pub fn called(&self, name: &str, role: &str) -> Vec<Node> {
        self.last.lock().unwrap().iter().filter(|n| n.name == name && n.role == role && !n.rim).cloned().collect()
    }

    /// The window's text field, when it has just one: whatever name was used for it, that is the one meant.
    pub fn only_field(&self) -> Option<Node> {
        let l = self.last.lock().unwrap();
        let mut f = l.iter().filter(|n| matches!(n.role, "textbox" | "terminal") && !n.rim);
        f.next().filter(|_| f.next().is_none()).cloned()
    }

    /// What the last window says about `q`, all of its words in one line first; everything without a `q`.
    pub fn read(&self, q: &str) -> String {
        let l = self.text.lock().unwrap();
        let q = matching::norm(q);
        let words: Vec<&str> = q.split(' ').filter(|w| !w.is_empty()).collect();
        let hits = |t: &str| words.iter().filter(|w| t.contains(*w)).count();
        // A control's number isn't something it says.
        let count: Vec<usize> = l.iter().map(|t| hits(&matching::norm(t.split_once(' ').map_or(t, |x| x.1)))).collect();
        // Lines with every word when there are any, else those with some.
        if words.is_empty() || count.iter().any(|n| *n > 0) && l.iter().map(|t| t.chars().count() + 1).sum::<usize>() <= matching::WHOLE {
            return l.join("\n");
        }
        let least = if count.contains(&words.len()) { words.len() } else { 1 };
        let found = l.iter().zip(count).filter(|(_, n)| *n >= least).map(|(t, _)| t);
        found.take(120).map(String::as_str).collect::<Vec<_>>().join("\n")
    }

    /// The keyboard is in a field that doesn't say what is in it, as in editors that draw their text themselves.
    pub fn silent(&self) -> bool {
        self.last.lock().unwrap().iter().any(|n| n.role == "textbox" && n.has(FOCUSED) && n.value.is_empty())
    }

    pub fn names(&self) -> Vec<String> {
        self.last.lock().unwrap().iter().filter(|n| !n.name.is_empty() && n.name.len() < 40 && !n.rim).map(|n| n.name.clone()).collect()
    }

    /// Whether this is the window last looked at, and no page was in it.
    pub fn plain(&self, window: &Value) -> bool {
        !self.paged() && self.stood.lock().unwrap().0.as_ref().is_some_and(|w| w["id"] == window["id"] && w["title"] == window["title"])
    }

    /// Whether the window last looked at holds a page, a browser's or an app's.
    pub fn paged(&self) -> bool {
        self.page.lock().unwrap().at.is_some()
    }

    /// Everything that can be worked in the page, also what has to be scrolled to, as programs get it.
    pub async fn every(&self) -> Option<Vec<Value>> {
        let page = self.page.lock().unwrap().at.clone()?;
        let mut all = self.matches(&page, &[], &CONTROLS).await.ok()?;
        all.truncate(2000);
        let found = self
            .each(&all, |at| async move {
                let (what, states, name) = tokio::join!(self.call::<_, u32>(at, ACC, "GetRole", &()), self.state(at), self.name(at));
                let what = what.unwrap_or(0);
                let r = role(what, states >> EDITABLE & 1 == 1);
                let name = if name.is_empty() { self.text_of(at, "Description").await } else { name };
                let to = if r == "link" { self.call::<_, String>(at, "org.a11y.atspi.Hyperlink", "GetURI", &(0i32,)).await.unwrap_or_default() } else { String::new() };
                let value = if r == "textbox" && what != 40 { self.held(at).await } else { String::new() };
                (r, clip(&name, 200), states, clip(&value, 200), to)
            })
            .await;
        let mut ids = self.ids.lock().unwrap();
        let out = all.iter().zip(found).filter(|(_, f)| !f.0.is_empty() && (!f.1.is_empty() || f.0 == "textbox"));
        Some(out.map(|(at, (role, name, states, value, to))| {
            let mut v = json!({"id": format!("d{}", number(&mut ids, at)), "role": role, "name": name, "value": value.trim(), "state": state(states).join(", ")});
            if !to.is_empty() {
                v["to"] = to.into();
            }
            v
        }).collect())
    }

    /// Brings what is somewhere else on the page into view. True if there is such a thing.
    pub async fn reach(&self, on: &str) -> bool {
        let known = self.numbered_ref(on);
        let Some(page) = self.page.lock().unwrap().at.clone() else { return false };
        let mut found = known;
        for roles in [&CONTROLS[..], &WORDS[..]] {
            if found.is_some() || numbered(on).is_some() {
                break;
            }
            let mut all = self.matches(&page, &[], roles).await.unwrap_or_default();
            all.truncate(3000);
            let names = self.each(&all, |at| self.name(at)).await;
            let best = all.into_iter().zip(names).map(|(at, n)| (matching::score(on, &n, ""), at)).filter(|b| b.0 >= 60.0).max_by(|a, b| a.0.total_cmp(&b.0));
            found = best.map(|b| b.1);
        }
        let Some(at) = found else { return false };
        const ANYWHERE: u32 = 6;
        if !self.call::<_, bool>(&at, "org.a11y.atspi.Component", "ScrollTo", &(ANYWHERE,)).await.unwrap_or(false) {
            return false;
        }
        self.scrolled.fetch_add(1, Ordering::Relaxed);
        let end = Instant::now() + Duration::from_millis(600);
        while self.state(&at).await >> SHOWING & 1 == 0 {
            if Instant::now() > end {
                return false;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        self.still(&at, SCROLLED).await;
        true
    }

    /// Scrolls the page, or the part of it that scrolls, by so many screens: something in its middle is asked to stand that much higher.
    /// None where there is no page to scroll so, else how far it went.
    pub async fn turn(&self, by: f64) -> Option<f64> {
        let page = self.page.lock().unwrap().at.clone()?;
        let view = self.extents(page.clone()).await.filter(|v| v.3 > 0)?;
        let all = self.matches(&page, &[SHOWING], &[43, LINK, 116, 73, 83, SECTION, 32]).await.ok()?;
        let boxes = self.each(&all[..all.len().min(400)], |at| self.extents(at.clone())).await;
        let mid = (view.0 + view.2 / 2, view.1 + view.3 / 2);
        let far = |b: &(i32, i32, i32, i32)| (b.0 + b.2 / 2 - mid.0).abs() + (b.1 + b.3 / 2 - mid.1).abs();
        let mut near: Vec<_> = all.iter().zip(boxes).filter_map(|(at, b)| Some((at, b.filter(|b| b.3 > 0 && b.3 < view.3 / 2)?))).collect();
        near.sort_by_key(|x| far(&x.1));
        // The nearest may be on a bar or a panel that stays where it is, so some that are well apart from each other.
        let mut some: Vec<(&Ref, Extents)> = vec![];
        for (at, b) in near {
            if some.len() < 4 && some.iter().all(|(_, s)| (s.0 - b.0).abs() > view.2 / 8 || (s.1 - b.1).abs() > view.3 / 8) {
                some.push((at, b));
            }
        }
        // All that is in view may stay where it is, also where the page goes on: then what it begins and ends with takes it along.
        let ends = self.ends(&page).await.unwrap_or_default();
        let more = self.screens(&page, [0.0, view.1 as f64, 0.0, view.3 as f64]).await.is_some_and(|(long, above)| if by > 0.0 { long - above > 1.05 } else { above > 0.05 });
        let boxes = if more { self.each(&ends, |at| self.extents(at.clone())).await } else { vec![] };
        some.extend(ends.iter().zip(boxes).filter_map(|(at, b)| Some((at, b.filter(|b| b.3 > 0)?))));
        const WINDOW: u32 = 1;
        let k = self.told_in(&page).await;
        let sent = |n: i32| (n as f64 * k).round() as i32;
        let mut asked = false;
        for (n, (at, b)) in some.iter().enumerate() {
            let to = b.1 - (by * view.3 as f64).round() as i32;
            if !self.call::<_, bool>(at, "org.a11y.atspi.Component", "ScrollToPoint", &(WINDOW, sent(b.0), sent(to))).await.unwrap_or(false) {
                continue;
            }
            asked = true;
            let end = Instant::now() + Duration::from_millis(if n == 0 { 300 } else { 150 });
            loop {
                // Any of them: one that sticks can scroll the page and stay.
                let now = join_all(some.iter().map(|(at, _)| self.extents((*at).clone()))).await;
                let most = some.iter().zip(now).filter_map(|((at, b), now)| Some((*at, b.1, now?.1))).max_by_key(|m| (m.1 - m.2).abs());
                if let Some((moved, was, mut is)) = most.filter(|m| (m.1 - m.2).abs() > view.3 / 100) {
                    // Where it was sent is where it stops; short of that it may still be on its way.
                    if moved != *at || (is - to).abs() > 2 {
                        is = self.still(moved, SCROLLED).await?.1;
                    }
                    return Some((was - is) as f64 / view.3 as f64);
                }
                if Instant::now() > end {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(8)).await;
            }
        }
        asked.then_some(0.0)
    }

    /// What the page holds, to tell whether more has come: its words, and how many buttons and links there are, which Firefox doesn't count as words.
    pub async fn stock(&self) -> (Option<Vec<String>>, usize) {
        let page = self.page.lock().unwrap().at.clone();
        let some = async { match &page { Some(p) => self.matches(p, &[], &[43, LINK]).await.map_or(0, |all| all.len()), None => 0 } };
        tokio::join!(self.whole(), some)
    }

    /// All the text of the page, in its order, also what is out of view.
    pub async fn whole(&self) -> Option<Vec<String>> {
        let page = self.page.lock().unwrap().at.clone()?;
        // Chromium has every run of words as a thing of its own; Firefox only the text of the block they are in.
        let runs = self.kit(&page).await == "Chromium";
        let mut all = self.matches(&page, &[], if runs { &[61, 116] } else { &WORDS }).await.ok()?;
        all.truncate(6000);
        let read = self
            .each(&all, |at| async move {
                if runs {
                    let (name, up) = tokio::join!(self.name(at), self.above(at));
                    return (name, up);
                }
                let t = self.call::<_, String>(at, "org.a11y.atspi.Text", "GetText", &(0i32, -1i32)).await.unwrap_or_default();
                (t.replace('\u{fffc}', " "), None)
            })
            .await;
        let mut out: Vec<String> = vec![];
        let mut was = None;
        for (t, up) in read {
            let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
            if t.is_empty() {
                continue;
            }
            // Runs that are in the same thing are one line.
            if up.is_some() && up == was && let Some(l) = out.last_mut() {
                *l += &format!(" {t}");
            } else if out.last() != Some(&t) {
                out.push(t);
            }
            was = up;
        }
        Some(out)
    }

    /// Puts the tab at the front of its window.
    pub async fn show_tab(&self, tab: &Ref) -> bool {
        self.call::<_, bool>(tab, "org.a11y.atspi.Action", "DoAction", &(0i32,)).await.unwrap_or(false)
    }

    /// Where something is in its window now.
    pub async fn place(&self, at: &Ref) -> Option<[f64; 4]> {
        let b = self.extents(at.clone()).await?;
        let k = f64::from_bits(self.dense.load(Ordering::Relaxed)).max(1.0);
        (b.2 > 0 && b.3 > 0).then(|| [b.0, b.1, b.2, b.3].map(|v| v as f64 / k))
    }

    /// Where the address stands in the window last looked at.
    pub fn bar(&self) -> Option<(Ref, [f64; 4])> {
        self.page.lock().unwrap().bar.clone()
    }

    /// What a field holds now. Asked for all of it: Firefox gives nothing at all when asked for more than there is.
    pub async fn held(&self, at: &Ref) -> String {
        self.told(at).await.unwrap_or_default()
    }

    /// The same; None if there was no answer.
    pub async fn told(&self, at: &Ref) -> Option<String> {
        self.call::<_, String>(at, "org.a11y.atspi.Text", "GetText", &(0i32, -1i32)).await.ok()
    }

    /// The address of the page last looked at.
    pub fn url(&self) -> String {
        self.page.lock().unwrap().url.clone()
    }

    /// Whether it is still there.
    pub async fn alive(&self, at: &Ref) -> bool {
        // Firefox goes on answering for what is no more, and only says so by its state.
        const DEFUNCT: u32 = 6;
        let (role, above, state) = tokio::join!(self.call::<_, u32>(at, ACC, "GetRole", &()), self.above(at), self.state(at));
        role.is_ok_and(|r| r != 0) && above.is_some() && state >> DEFUNCT & 1 == 0
    }

    /// The tabs of all windows of a browser, front windows or not: (tab, title, the title of its window).
    pub async fn all_tabs(&self, pid: u32) -> Vec<(Ref, String, String)> {
        let end = Instant::now() + Duration::from_millis(800);
        loop {
            let all = self.tabs_told(pid).await;
            // One that nobody has asked anything yet needs a moment to say it.
            if !all.is_empty() || Instant::now() > end || !self.rouse_all(pid).await {
                return all;
            }
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
    }

    /// Whether the program is one that only tells what it shows after being asked, which is done here.
    pub async fn rouse_all(&self, pid: u32) -> bool {
        let mut any = false;
        for (app, _) in self.apps().await.unwrap_or_default().into_iter().filter(|a| a.1 == pid) {
            any |= self.kit(&app).await == "Chromium" && self.call::<_, HashMap<String, String>>(&app, ACC, "GetAttributes", &()).await.is_ok();
        }
        any
    }

    async fn tabs_told(&self, pid: u32) -> Vec<(Ref, String, String)> {
        let mut out = vec![];
        for (app, _) in self.apps().await.unwrap_or_default().into_iter().filter(|a| a.1 == pid) {
            for frame in self.call::<_, Vec<Ref>>(&app, ACC, "GetChildren", &()).await.unwrap_or_default() {
                let (title, all, page) = tokio::join!(self.name(&frame), self.matches(&frame, &[], &[TAB]), self.matches(&frame, &[SHOWING], &[PAGE]));
                let inside = match page.unwrap_or_default().first() { Some(p) => self.matches(p, &[], &[TAB]).await.unwrap_or_default(), None => vec![] };
                let tabs: Vec<Ref> = all.unwrap_or_default().into_iter().filter(|t| !inside.contains(t)).collect();
                let names = self.each(&tabs, |t| self.name(t)).await;
                out.extend(tabs.into_iter().zip(names).map(|(t, n)| (t, titled(&n), title.clone())));
            }
        }
        out
    }

    /// Whether it comes to be in a state, waiting a moment for it.
    pub async fn gets(&self, at: &Ref, state: u32) -> bool {
        let end = Instant::now() + Duration::from_millis(400);
        while self.state(at).await >> state & 1 == 0 {
            if Instant::now() > end {
                return false;
            }
            tokio::time::sleep(Duration::from_millis(8)).await;
        }
        true
    }

    /// Presses a control through its own action, with no pointer involved. False where it has none for that: GTK also lists what its menus and keys do,
    /// "buffer.delete-line" first of all in a text, "listitem.scroll-to" for a file. Such names have a dot, "click" and "press" don't.
    pub async fn press(&self, n: &Node) -> Result<bool> {
        if matches!(n.role, "textbox" | "terminal") {
            return Ok(false);
        }
        let all: Vec<(String, String, String)> = self.call(&n.at, "org.a11y.atspi.Action", "GetActions", &()).await.unwrap_or_default();
        let Some(i) = all.iter().position(|a| !a.0.contains('.')) else { return Ok(false) };
        Ok(self.call::<_, bool>(&n.at, "org.a11y.atspi.Action", "DoAction", &(i as i32,)).await.unwrap_or(false))
    }

    /// Whether the app itself says that this button is what a click on its middle meets. GTK 4 answers a button's own action a quarter of a second later, a
    /// click at once; and it knows better than its boxes what lies over what.
    pub async fn meets(&self, n: &Node) -> bool {
        let known = self.kits.lock().unwrap().get(&n.at.0).is_some_and(|k| k == "GTK");
        let frame = self.page.lock().unwrap().frame.clone().filter(|f| f.0 == n.at.0);
        let Some(frame) = frame.filter(|_| known && n.behind.is_none() && n.role == "button") else { return false };
        let middle = (n.raw.0 + n.raw.2 / 2, n.raw.1 + n.raw.3 / 2, 1u32);
        let Ok(hit) = self.call::<_, Ref>(&frame, "org.a11y.atspi.Component", "GetAccessibleAtPoint", &middle).await else { return false };
        hit == n.at || self.property::<Ref>(&hit, ACC, "Parent").await.is_some_and(|p| p == n.at)
    }

    /// What a click on the middle of this meets in the page.
    async fn hit(&self, n: &Node) -> Option<(Ref, Ref)> {
        const WINDOW: u32 = 1;
        let page = self.page.lock().unwrap().at.clone().filter(|p| p.0 == n.at.0 && !n.rim && n.behind.is_none() && n.raw.2 > 0)?;
        let k = self.told_in(&page).await;
        let sent = |n: i32| (n as f64 * k).round() as i32;
        let middle = (sent(n.raw.0 + n.raw.2 / 2), sent(n.raw.1 + n.raw.3 / 2), WINDOW);
        let hit = self.call::<_, Ref>(&page, "org.a11y.atspi.Component", "GetAccessibleAtPoint", &middle).await.ok()?;
        Some((hit, page))
    }

    /// This and all that it is in, up to the page.
    async fn round(&self, at: Ref, page: &Ref) -> Vec<Ref> {
        let mut all = vec![at];
        while all.len() < 24 && all.last() != Some(page) && let Some(up) = self.above(all.last().unwrap()).await {
            all.push(up);
        }
        all
    }

    /// Asks what a click on the middle of this meets, for the first time: Chrome guesses then, and only knows when it is asked again a moment later.
    /// Gives what this is in, for that.
    pub async fn first_ask(&self, n: &Node) -> Vec<Ref> {
        let Some((_, page)) = self.hit(n).await else { return vec![] };
        let (mine, _) = tokio::join!(self.round(n.at.clone(), &page), tokio::time::sleep(Duration::from_millis(30)));
        mine
    }

    /// Whether a click on the middle of this would meet another part of the page: a bar that stays at the top while the page goes by underneath, say.
    /// `mine`: what it is in. Gives the name of what lies there, which may be empty.
    pub async fn beneath(&self, n: &Node, mine: &[Ref]) -> Option<String> {
        let (hit, page) = self.hit(n).await.filter(|_| !mine.is_empty())?;
        let met = self.round(hit, &page).await;
        // What it is in or stands right beside belongs to it, as the drawing of a tick box does.
        if met.last() != Some(&page) || met.contains(&n.at) || mine.contains(&met[0]) || mine.get(1).is_some_and(|up| *up != page && met.contains(up)) {
            return None;
        }
        for at in met.iter().take_while(|at| **at != page && !mine.contains(at)) {
            let name = self.name(at).await;
            if !name.trim().is_empty() {
                return Some(clip(name.trim(), 60));
            }
        }
        Some(String::new())
    }

    /// Whether the browser itself says that a click there meets this.
    pub async fn open_to(&self, n: &Node) -> bool {
        self.first_ask(n).await;
        let Some((hit, page)) = self.hit(n).await else { return false };
        let met = self.round(hit, &page).await;
        met.last() == Some(&page) && met.contains(&n.at)
    }

    /// Scrolls so that this stands in the middle of the page, and gives where it is then.
    pub async fn centre(&self, n: &Node) -> Option<Node> {
        const WINDOW: u32 = 1;
        let page = self.page.lock().unwrap().at.clone()?;
        let view = self.extents(page.clone()).await?;
        let k = self.told_in(&page).await;
        let sent = |n: i32| (n as f64 * k).round() as i32;
        let to = (WINDOW, sent(n.raw.0), sent(view.1 + (view.3 - n.raw.3) / 2));
        self.call::<_, bool>(&n.at, "org.a11y.atspi.Component", "ScrollToPoint", &to).await.ok().filter(|gone| *gone)?;
        self.scrolled.fetch_add(1, Ordering::Relaxed);
        let raw = self.still(&n.at, SCROLLED).await?;
        Some(Node { area: n.area.map(|a| moved(a, n.raw, raw, n.scale)), raw, ..n.clone() })
    }

    /// Firefox tells places in the window's own count, but takes one that it is asked about, or is to scroll to, in pixels of the screen.
    async fn told_in(&self, page: &Ref) -> f64 {
        if self.kit(page).await == "Chromium" { 1.0 } else { f64::from_bits(self.dense.load(Ordering::Relaxed)) }
    }

    /// Whether it has the keyboard this moment, whatever the last look said.
    pub async fn keyed(&self, n: &Node) -> bool {
        self.state(&n.at).await >> FOCUSED & 1 == 1
    }

    pub async fn focus(&self, n: &Node) -> bool {
        self.call::<_, bool>(&n.at, "org.a11y.atspi.Component", "GrabFocus", &()).await.unwrap_or(false)
    }

    /// All that a field or a terminal says is in it. None where it doesn't say.
    pub async fn contents(&self, n: &Node) -> Option<String> {
        self.call(&n.at, "org.a11y.atspi.Text", "GetText", &(0i32, -1i32)).await.ok()
    }

    /// Inserts at the caret in one call, whatever the characters. Not where something is selected: that would stay beside it instead of being replaced.
    pub async fn insert(&self, n: &Node, text: &str) -> bool {
        if self.call::<_, i32>(&n.at, "org.a11y.atspi.Text", "GetNSelections", &()).await.unwrap_or(0) > 0 {
            return false;
        }
        let caret: i32 = self.property(&n.at, "org.a11y.atspi.Text", "CaretOffset").await.unwrap_or(-1);
        caret >= 0 && self.call::<_, bool>(&n.at, "org.a11y.atspi.EditableText", "InsertText", &(caret, text, text.len() as i32)).await.unwrap_or(false)
    }

    pub async fn set_text(&self, n: &Node, text: &str) -> bool {
        self.call::<_, bool>(&n.at, "org.a11y.atspi.EditableText", "SetTextContents", &(text,)).await.unwrap_or(false)
    }
}

/// The number a thing goes by from now on.
fn number(ids: &mut (HashMap<Ref, u32>, u32), at: &Ref) -> u32 {
    if let Some(n) = ids.0.get(at) {
        return *n;
    }
    ids.1 += 1;
    ids.0.insert(at.clone(), ids.1);
    ids.1
}

/// What can be filled in.
const FIELDS: [&str; 8] = ["textbox", "terminal", "combobox", "spinner", "slider", "date", "time", "datetime"];

/// `d12`
pub fn numbered(on: &str) -> Option<u32> {
    on.strip_prefix('d')?.parse().ok()
}

/// Where a box of ours is now that the app tells `now` for what it told `was` for.
fn moved(area: [f64; 4], was: (i32, i32, i32, i32), now: (i32, i32, i32, i32), scale: f64) -> [f64; 4] {
    let [x, y, w, h] = area;
    let by = |a: i32, b: i32| (b - a) as f64 / scale;
    [x + by(was.0, now.0), y + by(was.1, now.1), w + by(was.2, now.2), h + by(was.3, now.3)]
}

/// Whether the middle of a box is in the view.
fn within(view: [f64; 4], a: [f64; 4]) -> bool {
    (view[0]..view[0] + view[2]).contains(&(a[0] + a[2] / 2.0)) && (view[1]..view[1] + view[3]).contains(&(a[1] + a[3] / 2.0))
}

fn state(states: u64) -> Vec<&'static str> {
    let has = |s: u32| states >> s & 1 == 1;
    let mut st: Vec<_> = [(CHECKED, "checked"), (PARTLY, "partly checked"), (SELECTED, "selected"), (EXPANDED, "open"), (PRESSED, "on"), (REQUIRED, "required"), (WRONG, "not valid"), (FOCUSED, "focused")].iter().filter(|s| has(s.0)).map(|s| s.1).collect();
    if has(EXPANDABLE) && !has(EXPANDED) {
        st.push("closed");
    }
    if !has(SENSITIVE) {
        st.push(if has(READ_ONLY) { "read only" } else { "disabled" });
    }
    st
}

/// Where each thing comes in the window as it is written: what is in something right after it. What only was asked for later, because something
/// in it was seen, comes where its first part does.
fn in_order(items: &[Item], frame: &Ref) -> HashMap<Ref, usize> {
    let at: HashMap<&Ref, usize> = items.iter().enumerate().map(|(n, i)| (&i.0, n)).collect();
    let mut first: Vec<usize> = (0..items.len()).collect();
    for n in 0..items.len() {
        let (mut p, mut steps) = (at.get(&items[n].2).copied(), 0);
        while let Some(q) = p.filter(|q| first[*q] > n && steps < 64) {
            first[q] = n;
            p = at.get(&items[q].2).copied();
            steps += 1;
        }
    }
    let mut below: HashMap<&Ref, Vec<usize>> = HashMap::new();
    for (n, i) in items.iter().enumerate().filter(|(_, i)| i.0 != i.2) {
        below.entry(&i.2).or_default().push(n);
    }
    below.values_mut().for_each(|k| k.sort_by_key(|n| first[*n]));
    let mut out = HashMap::new();
    let mut todo: Vec<usize> = at.get(frame).copied().into_iter().collect();
    while let Some(n) = todo.pop() {
        if out.insert(items[n].0.clone(), out.len()).is_some() {
            continue;
        }
        todo.extend(below.get(&items[n].0).into_iter().flatten().rev());
    }
    out
}

/// A tab's title without what Chrome says after it about its memory.
fn titled(name: &str) -> String {
    let name = name.split(" - Memory usage - ").next().unwrap_or(name);
    name.trim().to_string()
}

/// Whether a page can be seen in the window, with something in it.
fn paged(items: &[Item]) -> bool {
    items.iter().any(|i| i.7 == PAGE && bits(&i.9) >> SHOWING & 1 == 1 && items.iter().any(|c| c.2 == i.0))
}

fn bits(v: &[u32]) -> u64 {
    v.first().copied().unwrap_or(0) as u64 | (v.get(1).copied().unwrap_or(0) as u64) << 32
}

fn clip(s: &str, n: usize) -> String {
    // Letters of icon fonts, which say nothing.
    let s = s.replace(|c| ('\u{e000}'..='\u{f8ff}').contains(&c), " ");
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() > n { s.chars().take(n - 1).chain(['…']).collect() } else { s }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cells_by_their_letters() {
        for (name, at) in [("A1", (0, 0)), ("C14", (2, 13)), ("Z9", (25, 8)), ("AA1", (26, 0)), ("XFD1048576", (16383, 1048575))] {
            assert_eq!(cell(name), Some(at));
            assert_eq!(format!("{}{}", letters(at.0), at.1 + 1), name);
        }
        assert!(["", "A", "12", "Sheet1", "a1"].iter().all(|n| cell(n).is_none()));
    }

    #[test]
    fn dates_and_times_in_any_language() {
        let told = |all: &[(&str, &str)]| {
            let mut parts: Vec<_> = all.iter().filter_map(|(n, v)| Some(((), Part::of("spinner", n, v)?, v.to_string()))).collect();
            told_apart(&mut parts);
            moment(&parts.into_iter().map(|p| (p.1, p.2)).collect::<Vec<_>>())
        };
        assert_eq!(told(&[("Horas", "2 (1 to 12)"), ("Minutos", "35 (0 to 59)"), ("a. m./p. m.", "2 (1 to 2)")]), Some(("time", "14:35".into())));
        assert_eq!(told(&[("día", "4 (1 to 31)"), ("mes", "3 (1 to 12)"), ("año", "2027 (1 to 275760)"), ("Horas", "9 (1 to 12)"), ("Minutos", "5 (0 to 59)"), ("a. m./p. m.", "1 (1 to 2)")]), Some(("datetime", "2027-03-04T09:05".into())));
        assert_eq!(told(&[("Tag", "4 (1 to 31)"), ("Monat", "3 (1 to 12)"), ("Jahr", "2027 (1 to 275760)")]), Some(("date", "2027-03-04".into())));
        assert_eq!(told(&[("Stunden", "14 (0 to 23)"), ("Minuten", "30 (0 to 59)"), ("Sekunden", "45 (0 to 59)")]), Some(("time", "14:30:45".into())));
    }

    #[test]
    fn a_box_moves_as_the_app_says_in_our_pixels() {
        // On a screen at 125 %, where a browser counts in the screen's own pixels.
        let now = moved([100.0, 200.0, 80.0, 24.0], (125, 250, 100, 30), (125, 200, 100, 30), 1.25);
        assert_eq!(now, [100.0, 160.0, 80.0, 24.0]);
        assert!(within([0.0, 100.0, 800.0, 600.0], now) && !within([0.0, 100.0, 800.0, 600.0], moved(now, (0, 0, 1, 1), (0, -200, 1, 1), 1.0)));
        assert_eq!((numbered("d12"), numbered("download"), numbered("12")), (Some(12), None, None));
    }
}
