//! Desktop apps through the accessibility bus (AT-SPI): the active window as text, and actions on its controls.
use crate::matching;
use anyhow::{Context, Result, anyhow, bail};
use futures_util::future::join_all;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::Duration;
use zbus::Connection;
use zbus::zvariant::OwnedObjectPath;

type Ref = (String, OwnedObjectPath);
type Item = (Ref, Ref, Ref, i32, i32, Vec<String>, String, u32, String, Vec<u32>);

const ACC: &str = "org.a11y.atspi.Accessible";
const ACTIVE: u32 = 1;
const CHECKED: u32 = 4;
const EDITABLE: u32 = 7;
const EXPANDED: u32 = 10;
const FOCUSABLE: u32 = 11;
pub const FOCUSED: u32 = 12;
const PRESSED: u32 = 20;
const SELECTED: u32 = 23;
const SENSITIVE: u32 = 24;
const SHOWING: u32 = 25;
/// Roles.
const CELL: u32 = 56;
const PAGE: u32 = 95;
const SECTION: u32 = 85;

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
}

impl Node {
    pub fn has(&self, s: u32) -> bool {
        self.states >> s & 1 == 1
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
}

pub struct Window {
    pub app: String,
    pub title: String,
    pub text: Vec<String>,
    /// There is a page in it that says next to nothing: pictures, a game, a drawing.
    pub mute: bool,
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
        let bus = zbus::connection::Builder::address(addr.as_str())?.build().await?;
        // Electron and Chromium apps only describe themselves once something says it is reading.
        let status = ("org.a11y.Status", "IsEnabled", zbus::zvariant::Value::from(true));
        let _ = session.call_method(Some("org.a11y.Bus"), "/org/a11y/bus", Some("org.freedesktop.DBus.Properties"), "Set", &status).await;
        Ok(Desktop { own: Default::default(), dense: AtomicU64::new(1f64.to_bits()), pids: Default::default(), bus, ids: Default::default(), last: Default::default(), words: Default::default(), text: Default::default() })
    }

    async fn call<B, R>(&self, at: &Ref, iface: &str, method: &str, body: &B) -> Result<R>
    where
        B: serde::Serialize + zbus::zvariant::DynamicType,
        R: serde::de::DeserializeOwned + zbus::zvariant::Type,
    {
        let m = tokio::time::timeout(Duration::from_millis(400), self.bus.call_method(Some(at.0.as_str()), &at.1, Some(iface), method, body))
            .await
            .map_err(|_| anyhow!("an app did not answer"))??;
        Ok(m.body().deserialize::<R>()?)
    }

    async fn state(&self, at: &Ref) -> u64 {
        self.call::<_, Vec<u32>>(at, ACC, "GetState", &()).await.map(|v| bits(&v)).unwrap_or(0)
    }

    async fn number(&self, at: &Ref, what: &str) -> Option<f64> {
        let body = ("org.a11y.atspi.Value", what);
        let r = self.bus.call_method(Some(at.0.as_str()), &at.1, Some("org.freedesktop.DBus.Properties"), "Get", &body);
        let m = tokio::time::timeout(Duration::from_millis(300), r).await.ok()?.ok()?;
        f64::try_from(m.body().deserialize::<zbus::zvariant::OwnedValue>().ok()?).ok()
    }

    /// Puts a slider or number field at `v`.
    pub async fn set_number(&self, n: &Node, v: f64) -> bool {
        let body = ("org.a11y.atspi.Value", "CurrentValue", zbus::zvariant::Value::from(v));
        let r = self.bus.call_method(Some(n.at.0.as_str()), &n.at.1, Some("org.freedesktop.DBus.Properties"), "Set", &body);
        tokio::time::timeout(Duration::from_millis(400), r).await.is_ok_and(|r| r.is_ok()) && self.number(&n.at, "CurrentValue").await.is_some_and(|x| (x - v).abs() < 1e-6 * v.abs().max(1.0))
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
            Ok(Ok(m)) => m.body().deserialize::<zbus::zvariant::OwnedValue>().ok().and_then(|v| String::try_from(v).ok()).unwrap_or_default(),
            _ => String::new(),
        }
    }

    /// Everything in a window. Toolkits give all they know in one call, but some (GTK 4) know only what was asked about
    /// before, so what is missing is fetched level by level, with all calls of a level in flight at once.
    async fn items(&self, app: &Ref, frame: &Ref) -> Vec<Item> {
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
                    None => {
                        let (role, st, name, ifs) = tokio::join!(
                            self.call::<_, u32>(at, ACC, "GetRole", &()),
                            self.call::<_, Vec<u32>>(at, ACC, "GetState", &()),
                            self.name(at),
                            self.call::<_, Vec<String>>(at, ACC, "GetInterfaces", &()),
                        );
                        let role = role.unwrap_or(0);
                        let what = if name.is_empty() && !["", "text"].contains(&self::role(role, false)) { self.text_of(at, "Description").await } else { String::new() };
                        (at.clone(), app.clone(), parent.clone(), 0, -1, ifs.unwrap_or_default(), name, role, what, st.unwrap_or_default())
                    }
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
        let named: std::collections::HashSet<&Ref> = items.iter().filter(|i| !i.6.is_empty()).map(|i| &i.2).collect();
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

    /// The window in use as text, or the one called `which`.
    pub async fn look(&self, windows: &[Value], which: Option<&str>) -> Result<Window> {
        let front = windows.iter().find(|w| w["focused"] == true);
        let active = match which {
            Some(w) => self.window(w).await,
            // Electron apps don't say that their window is the active one.
            None => match (self.active(front.and_then(|w| w["pid"].as_u64()).unwrap_or(0) as u32).await, front.and_then(|w| w["title"].as_str())) {
                (Err(_), Some(t)) if !t.is_empty() => self.window(t).await.ok().filter(|w| w.3 == t).ok_or_else(|| anyhow!("the window in use can't be read")),
                // Chrome goes on calling its window active after another came to the front.
                (Ok(r), Some(t)) if !t.is_empty() && r.3 != t => Ok(self.window(t).await.ok().filter(|w| w.3 == t).unwrap_or(r)),
                (r, _) => r,
            },
        };
        if active.is_err() {
            // Or a name would still find a control in the window that was there before.
            self.last.lock().unwrap().clear();
            self.words.lock().unwrap().clear();
        }
        let (app, frame, app_name, title) = active?;
        let mut items = self.items(&app, &frame).await;
        self.spell(&mut items).await;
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
        let picked: Vec<(&Item, &'static str)> = items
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
            .take(400)
            .collect();
        let above = |i: &Item, what: u32| std::iter::successors(by.get(&i.2), |p| by.get(&p.2)).take(40).find(|p| p.7 == what).map(|p| p.0.clone());
        // A cell with something to press in it is only that.
        let filled: std::collections::HashSet<Ref> = picked.iter().filter(|p| !matches!(p.1, "cell" | "text")).filter_map(|p| above(p.0, CELL)).collect();
        let picked: Vec<_> = picked.into_iter().filter(|p| p.1 != "cell" || !filled.contains(&p.0.0)).collect();
        let mute = items.iter().any(|i| i.7 == PAGE && bits(&i.9) >> SHOWING & 1 == 1) && picked.iter().filter(|p| above(p.0, PAGE).is_some()).count() < 4;
        let mine = match which {
            Some(_) => windows.iter().find(|w| w["title"] == title.as_str()),
            None => windows.iter().find(|w| w["focused"] == true),
        };
        let behind = mine.filter(|w| w["focused"] != true).and_then(|w| w["id"].as_u64());
        let page = items.iter().find(|i| i.7 == PAGE && bits(&i.9) >> SHOWING & 1 == 1).map(|i| (*i).clone());
        let extents = |r: Ref| async move { self.call::<_, (i32, i32, i32, i32)>(&r, "org.a11y.atspi.Component", "GetExtents", &(1u32,)).await.ok() };
        let around = async { (extents(frame.clone()).await, match &page { Some(p) => extents(p.0.clone()).await, None => None }) };
        let (boxes, (whole, seen)) = tokio::join!(join_all(picked.iter().map(|(i, _)| extents(i.0.clone()))), around);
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
        let place = |i: &Item, b: (i32, i32, i32, i32)| {
            let k = if own && above(i, PAGE).is_some() { dense } else { 1.0 };
            off.filter(|_| b.2 > 0).map(|o| [b.0 as f64 / k + o.0, b.1 as f64 / k + o.1, b.2 as f64 / k, b.3 as f64 / k])
        };
        // The page's own box is counted as what is in it.
        let view = page.as_ref().zip(seen).and_then(|(_, b)| {
            let k = if own { dense } else { 1.0 };
            off.map(|o| [b.0 as f64 / k + o.0, b.1 as f64 / k + o.1, b.2 as f64 / k, b.3 as f64 / k])
        });
        let web = |i: &Item, a: Option<[f64; 4]>| {
            above(i, PAGE).is_some() && matches!((view, a), (Some(v), Some(a)) if (v[0]..v[0] + v[2]).contains(&(a[0] + a[2] / 2.0)) && (v[1]..v[1] + v[3]).contains(&(a[1] + a[3] / 2.0)))
        };
        for (((i, r), b), v) in picked.into_iter().zip(boxes).zip(values) {
            let b = b.unwrap_or((0, 0, 0, 0));
            if r == "text" {
                let t = clip(&i.6, 140);
                if !t.is_empty() {
                    rows.push((b.1, b.0, format!("- {t}")));
                    words.push(Node { id: 0, at: i.0.clone(), name: t, role: r, value: String::new(), states: bits(&i.9) | 1 << SENSITIVE, area: place(i, b), password: false, behind, web: false });
                }
                continue;
            }
            // A button with just a picture has its name in its tooltip.
            let name = [i.6.clone(), label_below(i), i.8.clone()].into_iter().map(|n| clip(&n, 200)).find(|n| !n.is_empty()).unwrap_or_default();
            if name.is_empty() && !["textbox", "terminal", "slider"].contains(&r) {
                continue;
            }
            let id = match ids.0.get(&i.0) {
                Some(n) => *n,
                None => {
                    ids.1 += 1;
                    let n = ids.1;
                    ids.0.insert(i.0.clone(), n);
                    n
                }
            };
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
            };
            let mut st = vec![];
            for (bit, w) in [(CHECKED, "checked"), (SELECTED, "selected"), (EXPANDED, "open"), (PRESSED, "on"), (FOCUSED, "focused")] {
                if n.has(bit) {
                    st.push(w)
                }
            }
            if !n.has(SENSITIVE) {
                st.push("disabled")
            }
            let val = if n.password { "" } else { &n.value };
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
        *self.last.lock().unwrap() = nodes;
        *self.words.lock().unwrap() = words;
        self.text.lock().unwrap().clone_from(&text);
        Ok(Window { app: app_name, title, text, mute })
    }

    /// Finds a control by `d12` or by name in the last description.
    pub fn find(&self, on: &str) -> Option<Node> {
        let l = self.last.lock().unwrap();
        if let Some(id) = on.strip_prefix('d').and_then(|n| n.parse::<u32>().ok()) {
            return l.iter().find(|n| n.id == id).cloned();
        }
        l.iter()
            .map(|n| (matching::score(on, &n.name, n.role) - if n.has(SENSITIVE) { 0.0 } else { 20.0 }, n))
            .filter(|s| s.0 >= 45.0)
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|s| s.1.clone())
    }

    /// The same among the plain words, which can only be pressed where they are.
    pub fn find_words(&self, on: &str) -> Option<Node> {
        let l = self.words.lock().unwrap();
        l.iter().filter(|n| n.area.is_some()).map(|n| (matching::score(on, &n.name, n.role), n)).filter(|s| s.0 >= 60.0).max_by(|a, b| a.0.total_cmp(&b.0)).map(|s| s.1.clone())
    }

    /// What takes the keyboard now, if that is a place to write.
    pub fn focused_field(&self) -> Option<Node> {
        self.last.lock().unwrap().iter().find(|n| n.has(FOCUSED) && ["textbox", "terminal"].contains(&n.role)).cloned()
    }

    pub fn first_field(&self) -> Option<Node> {
        let l = self.last.lock().unwrap();
        l.iter().find(|n| n.has(FOCUSED) && ["textbox", "terminal"].contains(&n.role)).or(l.iter().find(|n| n.role == "textbox")).cloned()
    }

    /// The window's text field, when it has just one: whatever name was used for it, that is the one meant.
    pub fn only_field(&self) -> Option<Node> {
        let l = self.last.lock().unwrap();
        let mut f = l.iter().filter(|n| matches!(n.role, "textbox" | "terminal"));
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
        let least = if count.contains(&words.len()) { words.len() } else { 1 };
        let found = l.iter().zip(count).filter(|(_, n)| *n >= least).map(|(t, _)| t);
        found.take(120).map(String::as_str).collect::<Vec<_>>().join("\n")
    }

    pub fn names(&self) -> Vec<String> {
        self.last.lock().unwrap().iter().filter(|n| n.name.len() < 40).map(|n| n.name.clone()).collect()
    }

    /// Presses a control through its own action, with no pointer involved.
    pub async fn press(&self, n: &Node) -> Result<bool> {
        let r: Result<bool> = self.call(&n.at, "org.a11y.atspi.Action", "DoAction", &(0i32,)).await;
        Ok(r.unwrap_or(false))
    }

    pub async fn focus(&self, n: &Node) -> bool {
        self.call::<_, bool>(&n.at, "org.a11y.atspi.Component", "GrabFocus", &()).await.unwrap_or(false)
    }

    /// Inserts at the caret in one call, whatever the characters.
    pub async fn insert(&self, n: &Node, text: &str) -> bool {
        let prop = self.bus.call_method(Some(n.at.0.as_str()), &n.at.1, Some("org.freedesktop.DBus.Properties"), "Get", &("org.a11y.atspi.Text", "CaretOffset"));
        let caret = match tokio::time::timeout(Duration::from_millis(300), prop).await {
            Ok(Ok(m)) => m.body().deserialize::<zbus::zvariant::OwnedValue>().ok().and_then(|v| i32::try_from(v).ok()).unwrap_or(-1),
            _ => -1,
        };
        caret >= 0 && self.call::<_, bool>(&n.at, "org.a11y.atspi.EditableText", "InsertText", &(caret, text, text.len() as i32)).await.unwrap_or(false)
    }

    pub async fn set_text(&self, n: &Node, text: &str) -> bool {
        self.call::<_, bool>(&n.at, "org.a11y.atspi.EditableText", "SetTextContents", &(text,)).await.unwrap_or(false)
    }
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
