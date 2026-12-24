//! Desktop apps through the accessibility bus (AT-SPI): the active window as text, and actions on its controls.
use crate::matching;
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
const EDITABLE: u32 = 7;
const EXPANDED: u32 = 10;
const FOCUSABLE: u32 = 11;
pub const FOCUSED: u32 = 12;
const PRESSED: u32 = 20;
pub const SELECTED: u32 = 23;
const SENSITIVE: u32 = 24;
const SHOWING: u32 = 25;
/// Roles.
const TAB: u32 = 37;
const CELL: u32 = 56;
const PAGE: u32 = 95;
const SECTION: u32 = 85;
const LINK: u32 = 88;
/// What can be worked in a page, and where its words are.
const CONTROLS: [u32; 20] = [7, 8, 11, 32, 33, TAB, 35, 40, 43, 44, 45, 51, 52, 59, 62, 79, LINK, 91, 129, 130];
const WORDS: [u32; 7] = [29, 61, 73, 81, 83, SECTION, 116];
/// How long a box has to stay where it is to count as at rest: as it is found, and after a scroll. While a page scrolls
/// smoothly, Chromium tells where things are only every 150 ms or so.
const AT_REST: Duration = Duration::from_millis(100);
const SCROLLED: Duration = Duration::from_millis(220);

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
    /// Its box as the app told it, and how many of the app's pixels there were to one of ours: to find it again once it has moved.
    raw: (i32, i32, i32, i32),
    scale: f64,
}

impl Node {
    pub fn has(&self, s: u32) -> bool {
        self.states >> s & 1 == 1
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
    /// Plain words in it and where they are: much that can be pressed doesn't say so.
    words: Mutex<Vec<Node>>,
    /// All the text of the window last looked at.
    text: Mutex<Vec<String>>,
    /// What apps on the bus are built with.
    kits: Mutex<HashMap<String, String>>,
    /// Their windows that said nothing about a page, and when they were last asked to.
    roused: Mutex<HashMap<Ref, Instant>>,
    /// The page in the window last looked at.
    page: Mutex<Page>,
    /// Where that window stood then, and the part of it the page showed in.
    stood: Mutex<(Option<Value>, Option<[f64; 4]>)>,
}

pub struct Window {
    pub app: String,
    pub title: String,
    pub text: Vec<String>,
    /// There is a page in it that says next to nothing: pictures, a game, a drawing.
    pub mute: bool,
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
        56 => "cell",
        60 => "terminal",
        61 | 73 if editable => "textbox",
        62 => "toggle",
        88 => "link",
        91 => "treeitem",
        130 => "switch",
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
        Ok(Desktop { own: Default::default(), dense: AtomicU64::new(1f64.to_bits()), pids: Default::default(), bus, ids: Default::default(), last: Default::default(), words: Default::default(), text: Default::default(), kits: Default::default(), roused: Default::default(), page: Default::default(), stood: Default::default() })
    }

    async fn call<B, R>(&self, at: &Ref, iface: &str, method: &str, body: &B) -> Result<R>
    where
        B: serde::Serialize + zbus::DynamicType,
        R: serde::de::DeserializeOwned + zbus::zvariant::Type,
    {
        let m = tokio::time::timeout(Duration::from_millis(400), self.bus.call_method(Some(at.0.as_str()), &at.1, Some(iface), method, body))
            .await
            .map_err(|_| anyhow!("an app did not answer"))??;
        Ok(m.body().deserialize::<R>()?)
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
        let body = ("org.a11y.atspi.Application", "ToolkitName");
        let r = self.bus.call_method(Some(app.0.as_str()), &app.1, Some("org.freedesktop.DBus.Properties"), "Get", &body);
        let Ok(Ok(m)) = tokio::time::timeout(Duration::from_millis(400), r).await else { return String::new() };
        let kit = m.body().deserialize::<zbus::OwnedVariant>().ok().and_then(|v| String::try_from(v).ok()).unwrap_or_default();
        self.kits.lock().unwrap().insert(app.0.clone(), kit.clone());
        kit
    }

    async fn state(&self, at: &Ref) -> u64 {
        self.call::<_, Vec<u32>>(at, ACC, "GetState", &()).await.map(|v| bits(&v)).unwrap_or(0)
    }

    async fn number(&self, at: &Ref, what: &str) -> Option<f64> {
        let body = ("org.a11y.atspi.Value", what);
        let r = self.bus.call_method(Some(at.0.as_str()), &at.1, Some("org.freedesktop.DBus.Properties"), "Get", &body);
        let m = tokio::time::timeout(Duration::from_millis(300), r).await.ok()?.ok()?;
        f64::try_from(m.body().deserialize::<zbus::OwnedVariant>().ok()?).ok()
    }

    /// Puts a slider or number field at `v`.
    pub async fn set_number(&self, n: &Node, v: f64) -> bool {
        let body = ("org.a11y.atspi.Value", "CurrentValue", zbus::Variant::from(v));
        let r = self.bus.call_method(Some(n.at.0.as_str()), &n.at.1, Some("org.freedesktop.DBus.Properties"), "Set", &body);
        tokio::time::timeout(Duration::from_millis(400), r).await.is_ok_and(|r| r.is_ok()) && self.number(&n.at, "CurrentValue").await.is_some_and(|x| (x - v).abs() < 1e-6 * v.abs().max(1.0))
    }

    /// Whether a number field gets to `v` shortly.
    pub async fn comes_to(&self, n: &Node, v: f64) -> bool {
        let end = Instant::now() + Duration::from_millis(500);
        loop {
            if self.number(&n.at, "CurrentValue").await == Some(v) {
                return true;
            }
            if Instant::now() > end {
                return false;
            }
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
    }

    /// The three fields of a date that `n` is one of, as they stand on the screen, each with what it is: 0 the year, 1 the month, 2 the day. Told by how far
    /// they go, whatever language they are named in.
    pub fn date_parts(&self, n: &Node) -> Option<Vec<(Node, usize)>> {
        let l = self.last.lock().unwrap();
        let what = |n: &Node| {
            let hi: f64 = n.value.rsplit_once(" to ")?.1.trim_end_matches(')').parse().ok()?;
            (n.role == "spinner").then_some(if hi == 12.0 { 1 } else if (28.0..32.0).contains(&hi) { 2 } else if hi >= 9999.0 { 0 } else { return None })
        };
        let at = l.iter().position(|x| x.id == n.id)?;
        (at.saturating_sub(2)..=at).filter_map(|i| l.get(i..i + 3)).find_map(|p| {
            let kinds: Vec<usize> = p.iter().filter_map(what).collect();
            (kinds.len() == 3 && (0..3).all(|k| kinds.contains(&k))).then(|| p.iter().cloned().zip(kinds).collect())
        })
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
        let body = (ACC, what);
        let r = self.bus.call_method(Some(at.0.as_str()), &at.1, Some("org.freedesktop.DBus.Properties"), "Get", &body);
        match tokio::time::timeout(Duration::from_millis(300), r).await {
            Ok(Ok(m)) => m.body().deserialize::<zbus::OwnedVariant>().ok().and_then(|v| String::try_from(v).ok()).unwrap_or_default(),
            _ => String::new(),
        }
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
        let call = self.bus.call_method(Some(root.0.as_str()), &root.1, Some("org.a11y.atspi.Collection"), "GetMatches", &ask);
        // A page of many thousand things takes its time.
        let m = tokio::time::timeout(Duration::from_millis(1500), call).await.map_err(|_| anyhow!("an app did not answer"))??;
        Ok(m.body().deserialize()?)
    }

    /// Asks the same about many things, not so many at once that the last would have to wait too long for its answer.
    async fn each<'a, T, F: Future<Output = T>>(&self, all: &'a [Ref], ask: impl Fn(&'a Ref) -> F) -> Vec<T> {
        let mut out = Vec::with_capacity(all.len());
        for some in all.chunks(250) {
            out.extend(join_all(some.iter().map(&ask)).await);
        }
        out
    }

    /// All that can be seen in a browser's window, or in that of an app built like one. Going down a long page level by level takes far longer.
    async fn in_view(&self, app: &Ref, frame: &Ref) -> Option<Vec<Item>> {
        // Chromium answers for its texts wherever there are any; Firefox has to be asked where.
        let kit = self.kit(app).await;
        if !["Chromium", "Gecko"].contains(&kit.as_str()) {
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
        let r = self.bus.call_method(Some(at.0.as_str()), &at.1, Some("org.freedesktop.DBus.Properties"), "Get", &(ACC, "Parent"));
        let m = tokio::time::timeout(Duration::from_millis(400), r).await.ok()?.ok()?;
        Ref::try_from(m.body().deserialize::<zbus::OwnedVariant>().ok()?).ok().filter(|p| !p.1.as_str().ends_with("/null"))
    }

    /// Everything in a window. Toolkits give all they know in one call, but some (GTK 4) know only what was asked about
    /// before, so what is missing is fetched level by level, with all calls of a level in flight at once.
    async fn items(&self, app: &Ref, frame: &Ref) -> Vec<Item> {
        if let Some(all) = self.in_view(app, frame).await {
            return all;
        }
        let cache: Ref = (app.0.clone(), OwnedObjectPath::try_from("/org/a11y/atspi/cache").unwrap());
        let known: Vec<Item> = self.call(&cache, "org.a11y.atspi.Cache", "GetItems", &()).await.unwrap_or_default();
        let mut below: HashMap<&Ref, Vec<&Item>> = HashMap::new();
        for i in known.iter().filter(|i| i.0 != i.2) {
            below.entry(&i.2).or_default().push(i);
        }
        let known: HashMap<&Ref, &Item> = known.iter().map(|i| (&i.0, i)).collect();
        let mut out: Vec<Item> = vec![];
        let mut level = vec![(frame.clone(), frame.clone())];
        while !level.is_empty() && out.len() < 4000 {
            let (known, below) = (&known, &below);
            let got = join_all(level.iter().map(|(at, parent)| async move {
                let item = match known.get(at) {
                    Some(i) => (*i).clone(),
                    None => self.item(at, app, parent, true).await,
                };
                let kids: Vec<Ref> = if bits(&item.9) >> SHOWING & 1 == 0 && at != frame {
                    vec![]
                } else {
                    match below.get(at) {
                        Some(k) if item.4 >= 0 && k.len() >= item.4 as usize => k.iter().map(|i| i.0.clone()).collect(),
                        None if item.4 == 0 => vec![],
                        _ => self.call(at, ACC, "GetChildren", &()).await.unwrap_or_default(),
                    }
                };
                (item, kids)
            }))
            .await;
            level = got.iter().flat_map(|(i, k)| k.iter().take(400).map(|c| (c.clone(), i.0.clone()))).collect();
            out.extend(got.into_iter().map(|g| g.0));
        }
        out
    }

    /// Firefox has plain words only as the text of the block they are in, which it doesn't name.
    async fn spell(&self, items: &mut [Item]) {
        let named: HashSet<&Ref> = items.iter().filter(|i| !i.6.is_empty()).map(|i| &i.2).collect();
        let bare = |i: &Item| i.6.is_empty() && matches!(i.7, SECTION | 73) && bits(&i.9) >> SHOWING & 1 == 1 && bits(&i.9) >> EDITABLE & 1 == 0 && i.5.iter().any(|f| f.ends_with(".Text")) && !named.contains(&i.0);
        let which: Vec<usize> = items.iter().enumerate().filter(|(_, i)| bare(i)).map(|(n, _)| n).take(300).collect();
        let texts = join_all(which.iter().map(|&n| self.call::<_, String>(&items[n].0, "org.a11y.atspi.Text", "GetText", &(0i32, -1i32)))).await;
        for (n, t) in which.into_iter().zip(texts) {
            // Where something else stands in the text there is a mark for it.
            let t = t.unwrap_or_default().replace('\u{fffc}', " ");
            if !t.trim().is_empty() {
                items[n].6 = t.trim().chars().take(400).collect();
                items[n].7 = 116;
            }
        }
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

    /// How many screens a page is long and how many are above: what is in it says where it begins and ends.
    async fn screens(&self, page: &Ref, view: [f64; 4]) -> Option<(f64, f64)> {
        let kids: Vec<Ref> = self.call(page, ACC, "GetChildren", &()).await.ok()?;
        let some: Vec<Ref> = kids.iter().take(2).chain(kids.iter().skip(2).rev().take(3)).cloned().collect();
        let all: Vec<_> = self.each(&some, |k| self.extents(k.clone())).await.into_iter().flatten().filter(|b| b.3 > 0).collect();
        let (top, end) = (all.first()?.1 as f64, all.iter().map(|b| b.1 + b.3).max()? as f64);
        let long = (end - top) / view[3];
        (long > 1.2).then(|| (long, ((view[1] - top) / view[3]).clamp(0.0, long - 1.0)))
    }

    async fn extents(&self, at: Ref) -> Option<(i32, i32, i32, i32)> {
        self.call::<_, (i32, i32, i32, i32)>(&at, "org.a11y.atspi.Component", "GetExtents", &(1u32,)).await.ok()
    }

    /// The window in use as text, or the one called `which`.
    pub async fn look(&self, windows: &[Value], which: Option<&str>) -> Result<Window> {
        let active = self.the(windows, which).await;
        if active.is_err() {
            // Or a name would still find a control in the window that was there before.
            self.last.lock().unwrap().clear();
            self.words.lock().unwrap().clear();
        }
        let (app, frame, app_name, title) = active?;
        let mut items = self.items(&app, &frame).await;
        if !paged(&items) && self.rouse(&app, &frame).await {
            let end = Instant::now() + Duration::from_millis(1200);
            while !paged(&items) && Instant::now() < end {
                tokio::time::sleep(Duration::from_millis(25)).await;
                items = self.items(&app, &frame).await;
            }
        }
        if self.kit(&app).await != "Chromium" {
            self.spell(&mut items).await;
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
        let labelled_parent = |i: &Item| {
            let mut p = &i.2;
            for _ in 0..4 {
                let Some(q) = by.get(p) else { return false };
                if !["", "text"].contains(&role(q.7, false)) {
                    return i.6.is_empty() || q.6.is_empty() || q.6.contains(&i.6);
                }
                p = &q.2;
            }
            false
        };
        let label_below = |i: &Item| items.iter().filter(|c| c.2 == i.0 || by.get(&c.2).is_some_and(|p| p.2 == i.0)).find(|c| !c.6.is_empty()).map(|c| c.6.clone()).unwrap_or_default();
        let mut picked: Vec<(&Item, &'static str)> = items
            .iter()
            .filter_map(|i| {
                let s = bits(&i.9);
                let mut r = role(i.7, s >> EDITABLE & 1 == 1);
                // Part of a page that is made editable, as many chats have it, and not the paragraphs within.
                if r.is_empty() && s >> EDITABLE & 1 == 1 && s >> FOCUSABLE & 1 == 1 {
                    r = "textbox";
                }
                (s >> SHOWING & 1 == 1 && !r.is_empty() && inside(&i.0) && !(r == "text" && (i.6.is_empty() || labelled_parent(i)))).then_some((i, r))
            })
            .collect();
        let left = picked.len().saturating_sub(400);
        picked.truncate(400);
        let above = |i: &Item, what: u32| std::iter::successors(by.get(&i.2), |p| by.get(&p.2)).take(40).find(|p| p.7 == what).map(|p| p.0.clone());
        // A cell with something to press in it is only that.
        let filled: HashSet<Ref> = picked.iter().filter(|p| !matches!(p.1, "cell" | "text")).filter_map(|p| above(p.0, CELL)).collect();
        let picked: Vec<_> = picked.into_iter().filter(|p| p.1 != "cell" || !filled.contains(&p.0.0)).collect();
        let mute = items.iter().any(|i| i.7 == PAGE && bits(&i.9) >> SHOWING & 1 == 1) && picked.iter().filter(|p| above(p.0, PAGE).is_some()).count() < 4;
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
        let (boxes, whole, (url, (tabs, tab), screens)) = tokio::join!(join_all(picked.iter().map(|(i, _)| self.extents(i.0.clone()))), self.extents(frame.clone()), about);
        let mut page_now = Page { at: at.clone(), url, tabs, tab, strip, frame: Some(frame.clone()), bar: None, screens };
        let off = mine.map(|w| {
            let [x, y, wide, high] = ["x", "y", "w", "h"].map(|k| w[k].as_f64().unwrap_or(0.0));
            // Some count from the edge of their shadow, which GNOME leaves out.
            let shadow = |at: i32, size: i32, seen: f64| if at > 0 { at as f64 } else if (2.0..=120.0).contains(&(size as f64 - seen)) { ((size as f64 - seen) / 2.0).floor() } else { 0.0 };
            let f = whole.unwrap_or_default();
            (x - shadow(f.0, f.2, wide), y - shadow(f.1, f.3, high))
        });
        // Chromium counts what is in a page in the screen's own pixels, so on a scaled screen the page ends below its window.
        let dense = f64::from_bits(self.dense.load(Ordering::Relaxed));
        let own = dense > 1.0 && matches!((whole, seen), (Some(f), Some(p)) if p.1 + p.3 > f.1 + f.3 + 4);
        let values = join_all(picked.iter().map(|(i, r)| async move {
            match *r {
                "textbox" | "terminal" if i.7 != 40 && i.5.iter().any(|f| f.ends_with(".Text")) => {
                    let t = self.call::<_, String>(&i.0, "org.a11y.atspi.Text", "GetText", &(0i32, 2000i32)).await.unwrap_or_default();
                    let t = t.trim();
                    if *r == "terminal" { t.lines().rev().take(12).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n") } else { t.chars().take(200).collect() }
                }
                "slider" | "spinner" => {
                    let (v, lo, hi) = tokio::join!(self.number(&i.0, "CurrentValue"), self.number(&i.0, "MinimumValue"), self.number(&i.0, "MaximumValue"));
                    match (v, lo, hi) {
                        (Some(v), Some(lo), Some(hi)) if hi > lo && hi < 1e9 => format!("{v} ({lo} to {hi})"),
                        (Some(v), ..) => v.to_string(),
                        _ => String::new(),
                    }
                }
                _ => String::new(),
            }
        }))
        .await;
        let (mut nodes, mut text) = (vec![], vec![]);
        let mut ids = self.ids.lock().unwrap();
        let mut rows: Vec<(i32, i32, String)> = vec![];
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
        let (mut rim, mut nameless, browser) = (vec![], vec![], page_now.browser());
        for (((i, r), b), v) in picked.into_iter().zip(boxes).zip(values) {
            let b = b.unwrap_or((0, 0, 0, 0));
            let around = browser && above(i, PAGE).is_none();
            if r == "text" {
                let t = clip(&i.6, 140);
                if !t.is_empty() {
                    rows.push((b.1, b.0, format!("- {t}")));
                    words.push(Node { id: 0, at: i.0.clone(), name: t, role: r, value: String::new(), states: bits(&i.9) | 1 << SENSITIVE, area: place(i, b), password: false, behind, web: false, rim: around, raw: b, scale: scale(i) });
                }
                continue;
            }
            // A button with just a picture has its name in its tooltip.
            let name = [i.6.clone(), label_below(i), i.8.clone()].into_iter().map(|n| clip(&n, 200)).find(|n| !n.is_empty()).unwrap_or_default();
            // What can be pressed is told of also without one, and where it is.
            let bare = name.is_empty() && !["textbox", "terminal", "slider"].contains(&r);
            if bare && (around || b.2 < 3 || b.3 < 3 || !["button", "link", "checkbox", "radio", "toggle", "switch", "combobox", "menuitem", "tab"].contains(&r)) {
                continue;
            }
            let id = number(&mut ids, &i.0);
            let n = Node {
                id,
                at: i.0.clone(),
                name,
                role: r,
                value: v,
                states: bits(&i.9),
                area: place(i, b),
                password: i.7 == 40,
                behind,
                web: web(i, place(i, b)),
                rim: around,
                raw: b,
                scale: scale(i),
            };
            let (st, val) = (state(n.states), if n.password { "" } else { &n.value });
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
                nameless.push(format!("d{id} {r}{at}{}", if st.is_empty() { String::new() } else { format!(" ({})", st.join(", ")) }));
                nodes.push(n);
                continue;
            }
            rows.push((
                b.1,
                b.0,
                format!(
                    "d{id} {r} \"{}\"{}{}",
                    clip(&n.name, 90),
                    if val.is_empty() { String::new() } else { format!(" = \"{val}\"") },
                    if st.is_empty() { String::new() } else { format!(" ({})", st.join(", ")) }
                ),
            ));
            nodes.push(n);
        }
        rows.sort_by_key(|r| (r.0 / 12, r.1));
        text.extend(rows.into_iter().map(|r| r.2));
        text.dedup();
        if !nameless.is_empty() {
            let more = nameless.len().saturating_sub(12);
            nameless.truncate(12);
            text.push(format!("(without a name: {}{})", nameless.join("; "), if more > 0 { format!("; and {more} more") } else { String::new() }));
        }
        if left > 0 {
            text.push(format!("(and {left} more things than can be told; `read` finds nothing of them, scroll to them or take a picture)"));
        }
        if !rim.is_empty() {
            text.push(format!("(the browser's own: {})", clip(&rim.join(" | "), 300)));
        }
        self.page.lock().unwrap().clone_from(&page_now);
        *self.stood.lock().unwrap() = (mine.cloned(), view);
        // The window goes by the page in it, with the browser's name after it.
        let title = page_now.tabs.get(page_now.tab).map(|t| t.1.clone()).filter(|t| !t.is_empty()).unwrap_or(title);
        *self.last.lock().unwrap() = nodes;
        *self.words.lock().unwrap() = words;
        self.text.lock().unwrap().clone_from(&text);
        Ok(Window { app: app_name, title, text, mute, page: page_now })
    }

    /// Finds a control by `d12` or by name in the last description.
    pub fn find(&self, on: &str) -> Option<Node> {
        let l = self.last.lock().unwrap();
        if let Some(id) = numbered(on) {
            return l.iter().find(|n| n.id == id).cloned();
        }
        l.iter()
            .map(|n| (matching::score(on, &n.name, n.role) - if n.has(SENSITIVE) { 0.0 } else { 20.0 } - if n.rim { 15.0 } else { 0.0 }, n))
            .filter(|s| s.0 >= 45.0)
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|s| s.1.clone())
    }

    /// A control of the last description where it is now: the page may have moved under it since. None if it is gone or out of view,
    /// or its window is not where it stood.
    pub async fn now(&self, mut n: Node, windows: &[Value]) -> Option<Node> {
        let (was, view) = self.stood.lock().unwrap().clone();
        if was.is_some_and(|was| !windows.iter().any(|w| ["id", "x", "y", "w", "h"].iter().all(|k| w[*k] == was[*k]))) {
            return None;
        }
        let Some(area) = n.area else { return Some(n) };
        if self.state(&n.at).await >> SHOWING & 1 == 0 {
            return None;
        }
        let raw = self.still(&n.at, AT_REST).await.filter(|b| b.2 > 0)?;
        let now = moved(area, n.raw, raw, n.scale);
        (n.area, n.raw) = (Some(now), raw);
        // Partly out of the page, a click there would land on what is around it.
        n.web &= view.is_none_or(|v| within(v, now));
        Some(n)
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

    /// The same among the plain words, which can only be pressed where they are.
    pub fn find_words(&self, on: &str) -> Option<Node> {
        let l = self.words.lock().unwrap();
        l.iter().filter(|n| n.area.is_some()).map(|n| (matching::score(on, &n.name, n.role), n)).filter(|s| s.0 >= 60.0).max_by(|a, b| a.0.total_cmp(&b.0)).map(|s| s.1.clone())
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

    pub fn names(&self) -> Vec<String> {
        self.last.lock().unwrap().iter().filter(|n| !n.name.is_empty() && n.name.len() < 40 && !n.rim).map(|n| n.name.clone()).collect()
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
                let value = if r == "textbox" && what != 40 { self.call::<_, String>(at, "org.a11y.atspi.Text", "GetText", &(0i32, 200i32)).await.unwrap_or_default() } else { String::new() };
                (r, clip(&name, 200), states, value, to)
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
        const WINDOW: u32 = 1;
        let mut asked = false;
        for (n, (at, b)) in some.iter().enumerate() {
            let to = b.1 - (by * view.3 as f64).round() as i32;
            if !self.call::<_, bool>(at, "org.a11y.atspi.Component", "ScrollToPoint", &(WINDOW, b.0, to)).await.unwrap_or(false) {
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

    /// The address of the page last looked at.
    pub fn url(&self) -> String {
        self.page.lock().unwrap().url.clone()
    }

    /// Whether it is still there.
    pub async fn alive(&self, at: &Ref) -> bool {
        self.call::<_, u32>(at, ACC, "GetRole", &()).await.is_ok_and(|r| r != 0) && self.above(at).await.is_some()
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

    pub async fn focus(&self, n: &Node) -> bool {
        self.call::<_, bool>(&n.at, "org.a11y.atspi.Component", "GrabFocus", &()).await.unwrap_or(false)
    }

    /// Inserts at the caret in one call, whatever the characters.
    pub async fn insert(&self, n: &Node, text: &str) -> bool {
        let prop = self.bus.call_method(Some(n.at.0.as_str()), &n.at.1, Some("org.freedesktop.DBus.Properties"), "Get", &("org.a11y.atspi.Text", "CaretOffset"));
        let caret = match tokio::time::timeout(Duration::from_millis(300), prop).await {
            Ok(Ok(m)) => m.body().deserialize::<zbus::OwnedVariant>().ok().and_then(|v| i32::try_from(v).ok()).unwrap_or(-1),
            _ => -1,
        };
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
    let mut st: Vec<_> = [(CHECKED, "checked"), (SELECTED, "selected"), (EXPANDED, "open"), (PRESSED, "on"), (FOCUSED, "focused")].iter().filter(|s| states >> s.0 & 1 == 1).map(|s| s.1).collect();
    if states >> SENSITIVE & 1 == 0 {
        st.push("disabled")
    }
    st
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
    fn a_box_moves_as_the_app_says_in_our_pixels() {
        // On a screen at 125 %, where a browser counts in the screen's own pixels.
        let now = moved([100.0, 200.0, 80.0, 24.0], (125, 250, 100, 30), (125, 200, 100, 30), 1.25);
        assert_eq!(now, [100.0, 160.0, 80.0, 24.0]);
        assert!(within([0.0, 100.0, 800.0, 600.0], now) && !within([0.0, 100.0, 800.0, 600.0], moved(now, (0, 0, 1, 1), (0, -200, 1, 1), 1.0)));
        assert_eq!((numbered("d12"), numbered("download"), numbered("12")), (Some(12), None, None));
    }
}
