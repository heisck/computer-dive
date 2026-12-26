//! Reflexes: a small program the model writes once, run locally on every screen frame, so it can play games and track
//! moving things in milliseconds while the model only coaches.
use crate::desk::Desk;
use crate::looks::{Px, Thing};
use anyhow::{Result, anyhow, bail};
use rquickjs::{CatchResultExt, Context, Ctx, Function, Object, Runtime};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot};

#[derive(Default)]
struct Shot {
    w: usize,
    h: usize,
    px: Vec<u8>,
    prev: Vec<u8>,
}

impl Shot {
    fn at(&self, x: i32, y: i32) -> Option<[u8; 3]> {
        if x < 0 || y < 0 || x as usize >= self.w || y as usize >= self.h {
            return None;
        }
        let i = (y as usize * self.w + x as usize) * 4;
        Some([self.px[i + 2], self.px[i + 1], self.px[i]])
    }

    fn whole(&self) -> Px<'_> {
        Px { px: &self.px, w: self.w, h: self.h }
    }
}

#[derive(Clone, Copy)]
struct Area {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

pub fn colour(s: &str) -> Option<[u8; 3]> {
    let h = s.trim().trim_start_matches('#');
    if h.len() == 3 {
        let v: Vec<u8> = h.chars().filter_map(|c| c.to_digit(16)).map(|d| (d * 17) as u8).collect();
        return v.try_into().ok();
    }
    if h.len() != 6 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let n = u32::from_str_radix(h, 16).ok()?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}

fn near(p: &[u8], c: [u8; 3], tol: i32) -> bool {
    (p[2] as i32 - c[0] as i32).abs() <= tol && (p[1] as i32 - c[1] as i32).abs() <= tol && (p[0] as i32 - c[2] as i32).abs() <= tol
}

type Blob = (i32, i32, i32, i32, i32);

/// Connected groups of matching pixels as (x, y, w, h, count), biggest first. Works on runs, one pass, no recursion.
fn blobs(s: &Shot, a: Area, hit: impl Fn(&[u8], usize) -> bool, min: i32) -> Vec<Blob> {
    let mut boxes: Vec<[i32; 5]> = vec![];
    let mut link: Vec<usize> = vec![];
    fn root(l: &mut [usize], mut i: usize) -> usize {
        while l[i] != i {
            l[i] = l[l[i]];
            i = l[i];
        }
        i
    }
    let mut above: Vec<(i32, i32, usize)> = vec![];
    for y in a.y.max(0)..(a.y + a.h).min(s.h as i32) {
        let mut row = vec![];
        let (x0, x1) = (a.x.max(0), (a.x + a.w).min(s.w as i32));
        let mut x = x0;
        let base = y as usize * s.w * 4;
        while x < x1 {
            let i = base + x as usize * 4;
            if !hit(&s.px[i..i + 4], i) {
                x += 1;
                continue;
            }
            let st = x;
            while x < x1 && hit(&s.px[base + x as usize * 4..base + x as usize * 4 + 4], base + x as usize * 4) {
                x += 1;
            }
            let mut id = usize::MAX;
            for &(p, q, l) in &above {
                // One pixel of slack joins shapes split by anti-aliasing.
                if p <= x + 1 && q >= st - 1 {
                    let r = root(&mut link, l);
                    if id == usize::MAX {
                        id = r;
                    } else if id != r {
                        let b = boxes[r];
                        let t = &mut boxes[id];
                        *t = [t[0].min(b[0]), t[1].min(b[1]), t[2].max(b[2]), t[3].max(b[3]), t[4] + b[4]];
                        link[r] = id;
                    }
                }
            }
            if id == usize::MAX {
                id = boxes.len();
                boxes.push([st, y, x, y + 1, 0]);
                link.push(id);
            }
            let t = &mut boxes[id];
            *t = [t[0].min(st), t[1].min(y), t[2].max(x), y + 1, t[4] + x - st];
            row.push((st, x, id));
        }
        above = row;
    }
    let mut out: Vec<Blob> = (0..boxes.len()).filter(|&i| link[i] == i && boxes[i][4] >= min).map(|i| boxes[i]).map(|b| (b[0] - a.x, b[1] - a.y, b[2] - b[0], b[3] - b[1], b[4])).collect();
    out.sort_by_key(|b| -b.4);
    out.truncate(64);
    out
}

/// The same on the screen, as the program gets it.
type Seen = (f64, f64, f64, f64, i32);

fn obj<'js>(ctx: &Ctx<'js>, b: Seen) -> rquickjs::Result<Object<'js>> {
    let o = Object::new(ctx.clone())?;
    o.set("x", b.0)?;
    o.set("y", b.1)?;
    o.set("w", b.2)?;
    o.set("h", b.3)?;
    o.set("cx", b.0 + b.2 / 2.0)?;
    o.set("cy", b.1 + b.3 / 2.0)?;
    o.set("n", b.4)?;
    Ok(o)
}

// These only pin down closure lifetimes, which Rust can't infer for borrowed JS values.
type Opts<'js> = rquickjs::prelude::Opt<Object<'js>>;
fn one<'js, F: Fn(Ctx<'js>, String, Opts<'js>) -> rquickjs::Result<Option<Object<'js>>>>(f: F) -> F {
    f
}
fn many<'js, F: Fn(Ctx<'js>, String, Opts<'js>) -> rquickjs::Result<Vec<Object<'js>>>>(f: F) -> F {
    f
}
fn diff<'js, F: Fn(Ctx<'js>, Opts<'js>) -> rquickjs::Result<Vec<Object<'js>>>>(f: F) -> F {
    f
}

enum Io {
    Key(u32, bool),
    Move(f64, f64),
    Button(bool),
    Click(f64, f64),
    /// Whatever is held down is let go: another program takes over.
    Free,
}

/// A program to be run, or to take the place of the one that runs.
pub struct Order {
    pub code: String,
    pub seconds: f32,
    /// When to report, if it is to play on after that; else it reports when it has ended.
    pub tell: Option<f32>,
    /// Ends it as long as somebody waits for its report.
    pub quit: Arc<AtomicBool>,
    pub done: oneshot::Sender<(Result<Report>, Option<Strip>)>,
}

/// The last seconds of a play in small pictures side by side, and what the program did then.
pub struct Strip {
    pub told: String,
    pub rgb: Vec<u8>,
    pub w: usize,
    pub h: usize,
}

/// Pictures for a strip are taken this often, and so many are kept.
const EACH: Duration = Duration::from_millis(100);
const KEPT: usize = 50;
/// How long before the last movement those are from that are shown, in ms.
const BACK: [f64; 6] = [3500.0, 2200.0, 1300.0, 700.0, 300.0, 0.0];
/// So long clicks and keys may change nothing, or nothing move that did, in ms, before it is told: the game is probably over.
const IN_VAIN: f64 = 5000.0;
const VAIN: &str = "for 5 s nothing has changed, whatever it pressed";

/// What is needed to tell how it went without another look.
#[derive(Default)]
struct Past {
    taken: Option<Instant>,
    /// Pixels of the frame to one of a small picture, and its size.
    step: usize,
    size: (usize, usize),
    /// Only what was new: after the end of a game nothing more comes, and the seconds before it stay.
    pics: VecDeque<(f64, Vec<u8>)>,
    did: VecDeque<(f64, String, u32)>,
    /// Clicks and keys since anything was new: when the first was, and how many.
    vain: Option<(f64, u32)>,
    /// How often something was new since the program took over or was told of, and when last.
    new: (u32, f64),
}

impl Past {
    fn see(&mut self, s: &Shot, a: Area, k: f64, at: f64) {
        if self.taken.is_some_and(|t| t.elapsed() < EACH) {
            return;
        }
        self.taken = Some(Instant::now());
        let c = |v: i32, most: usize| ((v as f64 * k).round().max(0.0) as usize).min(most);
        let (x0, y0, x1, y1) = (c(a.x, s.w), c(a.y, s.h), c(a.x + a.w, s.w), c(a.y + a.h, s.h));
        let step = (x1 - x0).div_ceil(400).max((y1 - y0).div_ceil(260)).max(1);
        let (w, h) = ((x1 - x0) / step, (y1 - y0) / step);
        let half = step / 2;
        let mut rgb = Vec::with_capacity(w * h * 3);
        for y in 0..h {
            for x in 0..w {
                // Four of the pixels it stands for: all of them would take a good part of the frame's time, and one alone misses what is thin.
                let at = |dx: usize, dy: usize| ((y0 + y * step + dy) * s.w + x0 + x * step + dx) * 4;
                let four = [at(0, 0), at(half, 0), at(0, half), at(half, half)];
                rgb.extend([2, 1, 0].map(|c| (four.iter().map(|i| s.px[i + c] as u16).sum::<u16>() / 4) as u8));
            }
        }
        let same = (step, (w, h)) == (self.step, self.size) && self.pics.back().is_some_and(|p| p.1.as_chunks::<3>().0.iter().zip(rgb.as_chunks::<3>().0).filter(|(a, b)| (0..3).any(|c| a[c].abs_diff(b[c]) > 24)).count() < 6);
        if (w, h) != self.size {
            self.pics.clear();
        }
        (self.step, self.size) = (step, (w, h));
        if !same {
            (self.vain, self.new) = (None, (self.new.0 + 1, at));
            self.pics.push_back((at, rgb));
            if self.pics.len() > KEPT {
                self.pics.pop_front();
            }
        }
    }

    /// Whether it clicks and presses keys and nothing comes of it: the game is over, or waits for something else. One that only waits does nothing.
    fn in_vain(&self, at: f64) -> bool {
        self.vain.is_some_and(|(first, n)| n >= 5 && at - first > IN_VAIN)
    }

    /// Whether something moved and nothing does any more.
    fn stands(&self, at: f64) -> bool {
        self.new.0 > 2 && at - self.new.1 > IN_VAIN
    }

    fn act(&mut self, at: f64, what: String) {
        if !what.starts_with("move") {
            self.vain = Some(self.vain.map_or((at, 1), |v| (v.0, v.1 + 1)));
        }
        // Moving on, or the same again, is one thing.
        let kind = |w: &str| w.split(' ').next().unwrap_or_default().to_string();
        match self.did.back_mut().filter(|d| d.1 == what || what.starts_with("move") && kind(&d.1) == "move") {
            Some(d) => *d = (at, what, d.2 + 1),
            None => self.did.push_back((at, what, 1)),
        }
        if self.did.len() > 24 {
            self.did.pop_front();
        }
    }

    fn strip(&self) -> Option<Strip> {
        let end = self.pics.back()?.0;
        let mut which: Vec<usize> = BACK.iter().map(|b| self.pics.iter().rposition(|p| p.0 <= end - b).unwrap_or(0)).collect();
        which.dedup();
        let ((w, h), across) = (self.size, which.len().min(3));
        let down = which.len().div_ceil(3);
        // A line between them.
        let (cw, ch) = (w + 4, h + 4);
        let mut rgb = vec![255u8; cw * across * ch * down * 3];
        for (n, i) in which.iter().enumerate() {
            for (y, row) in self.pics[*i].1.chunks_exact(w * 3).enumerate() {
                let at = ((n / 3 * ch + y) * cw * across + n % 3 * cw) * 3;
                rgb[at..at + w * 3].copy_from_slice(row);
            }
        }
        let s = |ms: f64| format!("{:.2}", ms / 1000.0);
        let did: Vec<String> = self.did.iter().map(|(t, d, n)| format!("{} {d}{}", s(*t), if *n > 1 { format!(" (the last of {n})") } else { String::new() })).collect();
        let told = format!(
            "how the play went, up to the last thing that moved, left to right, then the row below, at {} s of it; places are not to be read off these. What the program did last: {}",
            which.iter().map(|i| s(self.pics[*i].0)).collect::<Vec<_>>().join(", "),
            if did.is_empty() { "nothing".into() } else { did.join("; ") }
        );
        Some(Strip { told, rgb, w: cw * across, h: ch * down })
    }
}

#[derive(Default, Debug, serde::Serialize)]
pub struct Report {
    pub reason: String,
    pub frames: u32,
    pub seconds: f32,
    pub script_ms_p50: f32,
    pub script_ms_p95: f32,
    /// From the frame being captured to our input leaving, on frames where the script acted.
    pub react_ms_p50: f32,
    pub react_ms_p95: f32,
    pub inputs: u32,
    /// x, y, w, h on screen.
    pub area: [i32; 4],
    pub log: Vec<String>,
    /// What it kept from frame to frame.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mem: Option<serde_json::Value>,
}

const PRELUDE: &str = "{const f=io.log;io.log=(...a)=>f(a.map(x=>typeof x==='string'?x:JSON.stringify(x)??String(x)).join(' '));globalThis.console={log:io.log}}";

/// The longest the program may go without giving the screen another look.
const THINK: Duration = Duration::from_secs(3);
/// Key and mouse events still on their way out; a program that makes more than this has run wild.
const QUEUE: usize = 400;
/// The least time between two presses of the mouse: about two in a frame, which a page can still keep up with.
const PRESS: Duration = Duration::from_millis(8);
/// Clicks closer together than this have the pointer stay among them.
const RAPID: Duration = Duration::from_millis(60);

type Followed = (Thing, Option<(usize, usize)>);

/// What a program sees and works with. It outlives the program: the next one goes on with it.
struct Table {
    area: Area,
    /// Pixels of the frame to one of the screen's.
    k: f64,
    shot: RefCell<Shot>,
    /// When the frame was captured, and the time of the play in ms.
    ts: Cell<u64>,
    at: Cell<f64>,
    stop: RefCell<Option<String>>,
    log: RefCell<VecDeque<String>>,
    past: RefCell<Past>,
    /// Things to be found by their looks, and where each last was.
    things: RefCell<Vec<Followed>>,
    tx: mpsc::UnboundedSender<(Io, u64)>,
    /// Events on their way out.
    waiting: Arc<AtomicUsize>,
}

type Js<T> = rquickjs::Result<T>;

impl Table {
    /// Beyond the limit an event is dropped, and the program sees it as an error.
    fn send(&self, io: Io, what: String) -> Js<()> {
        if self.waiting.fetch_add(1, Ordering::Relaxed) >= QUEUE {
            self.waiting.fetch_sub(1, Ordering::Relaxed);
            return Err(rquickjs::Error::new_from_js("event", "event: too many at once"));
        }
        self.past.borrow_mut().act(self.at.get(), what);
        let _ = self.tx.send((io, self.ts.get()));
        Ok(())
    }

    /// The part to be searched, in the pixels of the frame, never beyond the play area.
    fn sub(&self, r: Option<Vec<f64>>) -> Area {
        let a = self.area;
        let whole = [a.x, a.y, a.x + a.w, a.y + a.h].map(f64::from);
        let q = match r.as_deref() {
            Some([x, y, w, h]) => [x.max(whole[0]), y.max(whole[1]), (x + w).min(whole[2]), (y + h).min(whole[3])],
            _ => whole,
        }
        .map(|v| (v * self.k).round() as i32);
        Area { x: q[0], y: q[1], w: q[2] - q[0], h: q[3] - q[1] }
    }

    fn shift(&self, b: Blob, q: Area) -> Seen {
        ((b.0 + q.x) as f64 / self.k, (b.1 + q.y) as f64 / self.k, b.2 as f64 / self.k, b.3 as f64 / self.k, b.4)
    }

    /// What is there of a colour, or of a thing that was cut out. `one`: the first will do.
    fn search(&self, what: &str, (tol, r, min): (Option<i32>, Option<Vec<f64>>, Option<i32>), one: bool) -> Vec<Seen> {
        let sh = &*self.shot.borrow();
        let Some(n) = what.strip_prefix(THING).and_then(|n| n.parse::<usize>().ok()) else {
            let Some(c) = colour(what) else { return vec![] };
            let q = self.sub(r);
            return blobs(sh, q, |p, _| near(p, c, tol.unwrap_or(24)), min.unwrap_or(12)).into_iter().map(|b| self.shift(b, q)).collect();
        };
        let mut things = self.things.borrow_mut();
        let Some((t, last)) = things.get_mut(n) else { return vec![] };
        let anywhere = r.is_none();
        let q = self.sub(r);
        let [x, y, w, h] = [q.x, q.y, q.w, q.h].map(|v| v.max(0) as usize);
        let least = min.unwrap_or(65);
        // Mostly it has only gone a little way, and that is looked over in a fraction of the time.
        let close = last.filter(|_| one && anywhere).map(|(lx, ly)| {
            let r = t.w.max(t.h) + 60;
            let (l, u) = (lx.saturating_sub(r).max(x), ly.saturating_sub(r).max(y));
            t.all(sh.whole(), [l, u, (lx + t.w + r).min(x + w).saturating_sub(l), (ly + t.h + r).min(y + h).saturating_sub(u)], least)
        });
        let got = close.filter(|g| !g.is_empty()).unwrap_or_else(|| t.all(sh.whole(), [x, y, w, h], least));
        if anywhere {
            *last = got.first().map(|g| (g.0, g.1));
        }
        got.into_iter().map(|g| (g.0 as f64 / self.k, g.1 as f64 / self.k, t.w as f64 / self.k, t.h as f64 / self.k, g.2)).collect()
    }

    fn moved(&self, (tol, r, min): (Option<i32>, Option<Vec<f64>>, Option<i32>)) -> Vec<Seen> {
        let sh = &*self.shot.borrow();
        if sh.prev.len() != sh.px.len() {
            return vec![];
        }
        let (q, t, prev) = (self.sub(r), tol.unwrap_or(24), &sh.prev);
        blobs(sh, q, |p, i| !near(p, [prev[i + 2], prev[i + 1], prev[i]], t), min.unwrap_or(12)).into_iter().map(|b| self.shift(b, q)).collect()
    }

    fn cut(&self, r: Vec<f64>) -> Option<String> {
        let q = self.sub(Some(r));
        let sh = self.shot.borrow();
        let t = Thing::cut(sh.whole(), [q.x, q.y, q.w, q.h].map(|v| v.max(0) as usize))?;
        let mut all = self.things.borrow_mut();
        all.push((t, Some((q.x as usize, q.y as usize))));
        Some(format!("{THING}{}", all.len() - 1))
    }
}

const THING: &str = "thing ";

/// Makes a program ready to be called with every frame. `mem`: what the one before it kept.
fn program<'js>(ctx: &Ctx<'js>, t: &Rc<Table>, code: &str, mem: &str) -> Result<()> {
    let g = ctx.globals();
    let (s, io, a, k) = (Object::new(ctx.clone())?, Object::new(ctx.clone())?, t.area, t.k);
    for (n, v) in [("x", a.x), ("y", a.y), ("w", a.w), ("h", a.h)] {
        s.set(n, v)?;
    }
    let m = t.clone();
    s.set("px", Function::new(ctx.clone(), move |x: f64, y: f64| m.shot.borrow().at((x * k) as i32, (y * k) as i32).map(|c| format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])))?)?;
    let m = t.clone();
    s.set("find", Function::new(ctx.clone(), one(move |ctx, c, o| m.search(&c, opts(&o), true).first().map(|b| obj(&ctx, *b)).transpose()))?)?;
    let m = t.clone();
    s.set("all", Function::new(ctx.clone(), many(move |ctx, c, o| m.search(&c, opts(&o), false).into_iter().map(|b| obj(&ctx, b)).collect()))?)?;
    let m = t.clone();
    s.set("moved", Function::new(ctx.clone(), diff(move |ctx, o| m.moved(opts(&o)).into_iter().map(|b| obj(&ctx, b)).collect()))?)?;
    let m = t.clone();
    let cut = move |ctx: Ctx<'_>, r: Vec<f64>| m.cut(r).ok_or_else(|| rquickjs::Exception::throw_message(&ctx, "s.cut takes [x, y, w, h] of something that stands out from the ground around it, at least 4 pixels wide and high"));
    s.set("cut", Function::new(ctx.clone(), cut)?)?;
    let key = |c: &str| crate::keys::parse(c).map(|k| k.sym).map_err(|_| rquickjs::Error::new_from_js("key name", "key"));
    for (name, downs) in [("down", &[true][..]), ("up", &[false][..]), ("tap", &[true, false][..])] {
        let m = t.clone();
        let press = move |k: String| -> Js<()> {
            let sym = key(&k)?;
            downs.iter().enumerate().try_for_each(|(i, d)| if i == 0 { m.send(Io::Key(sym, *d), format!("{name} {k}")) } else { m.waiting.fetch_add(1, Ordering::Relaxed); let _ = m.tx.send((Io::Key(sym, *d), m.ts.get())); Ok(()) })
        };
        io.set(name, Function::new(ctx.clone(), press)?)?;
    }
    let m = t.clone();
    let go = move |ctx: Ctx<'_>, x: f64, y: f64| -> Js<()> {
        if !x.is_finite() || !y.is_finite() {
            return Err(rquickjs::Exception::throw_message(&ctx, &format!("{x},{y} is no place to move to")));
        }
        m.send(Io::Move(x, y), format!("move {x:.0},{y:.0}"))
    };
    io.set("move", Function::new(ctx.clone(), go)?)?;
    let (m, last) = (t.clone(), Cell::new((f64::NAN, f64::NAN)));
    let click = move |ctx: Ctx<'_>, x: f64, y: f64| -> Js<()> {
        if !(a.x as f64..=(a.x + a.w) as f64).contains(&x) || !(a.y as f64..=(a.y + a.h) as f64).contains(&y) {
            return Err(rquickjs::Exception::throw_message(&ctx, &format!("{x},{y} is outside the play area, which is x {} to {}, y {} to {} on the screen", a.x, a.x + a.w, a.y, a.y + a.h)));
        }
        // Clicking one spot as fast as it goes: enough of them are on their way.
        if last.replace((x, y)) == (x, y) && m.waiting.load(Ordering::Relaxed) > 6 {
            return Ok(());
        }
        m.send(Io::Click(x, y), format!("click {x:.0},{y:.0}"))
    };
    io.set("click", Function::new(ctx.clone(), click)?)?;
    for (name, d) in [("press", true), ("release", false)] {
        let m = t.clone();
        io.set(name, Function::new(ctx.clone(), move || m.send(Io::Button(d), name.into()))?)?;
    }
    let m = t.clone();
    io.set("stop", Function::new(ctx.clone(), move |r: rquickjs::prelude::Opt<String>| *m.stop.borrow_mut() = Some(r.0.unwrap_or_else(|| "finished".into())))?)?;
    let m = t.clone();
    let log = move |l: rquickjs::Coerced<String>| {
        let mut all = m.log.borrow_mut();
        // How it began and how it ended tell the most.
        if all.len() >= 30 {
            all.remove(8);
        }
        all.push_back(l.0.chars().take(200).collect());
    };
    io.set("log", Function::new(ctx.clone(), log)?)?;
    g.set("s", s)?;
    g.set("io", io)?;
    let err = |e: rquickjs::CaughtError<'_>| anyhow!("{e}");
    ctx.eval::<(), _>(PRELUDE).catch(ctx).map_err(err)?;
    g.set("__mem", ctx.json_parse(mem)?)?;
    ctx.eval::<(), _>(code.as_bytes()).catch(ctx).map_err(err)?;
    g.get::<_, Function>("frame").map(drop).map_err(|_| anyhow!("the code must define function frame(s, io)"))
}

/// What the program in use has kept, as JSON.
fn memory(ctx: &Ctx) -> String {
    ctx.eval::<Option<String>, _>("JSON.stringify(globalThis.mem ?? {})").ok().flatten().unwrap_or_else(|| "{}".into())
}

enum Next {
    Over(String),
    Other(Order),
}

/// Runs the programs that come in `orders`, each in the place of the one before it, from one frame to the next, until one stops itself, its time runs
/// out, `cancel` moves on from `epoch`, or `quit` is set. Gives back how it ended, as a report and in pictures, if nobody was waiting to hear it.
pub async fn run(desk: Arc<Desk>, area: Option<[i32; 4]>, (cancel, epoch): (Arc<AtomicU64>, u64), quit: Arc<AtomicBool>, orders: std::sync::mpsc::Receiver<Order>) -> (Option<String>, Option<Strip>) {
    let Ok(mut order) = orders.recv() else { return (None, None) };
    let frames = match desk.frames().await {
        Ok(f) => f,
        Err(e) => {
            let _ = order.done.send((Err(e), None));
            return (None, None);
        }
    };
    let (tx, rx) = mpsc::unbounded_channel::<(Io, u64)>();
    let (waiting, felt) = (Arc::new(AtomicUsize::new(0)), Arc::new(Mutex::new(vec![])));
    let (c3, q3) = (cancel.clone(), quit.clone());
    let pump = tokio::spawn(pump(desk.clone(), rx, waiting.clone(), felt.clone(), move || c3.load(Ordering::Relaxed) != epoch || q3.load(Ordering::Relaxed)));
    let ((w, h), k) = (desk.size(), desk.dense());
    // Everything the program sees and gives counts from the corner of the screen, as everywhere else.
    let a = area.map(|a| Area { x: a[0], y: a[1], w: a[2], h: a[3] }).unwrap_or(Area { x: 0, y: 0, w: w as i32, h: h as i32 });
    let mut seq = frames.seq.clone();
    let rt = tokio::runtime::Handle::current();
    let played = tokio::task::spawn_blocking(move || {
        let start = Instant::now();
        let t = Rc::new(Table { area: a, k, shot: Default::default(), ts: Cell::new(0), at: Cell::new(0.0), stop: Default::default(), log: Default::default(), past: Default::default(), things: Default::default(), tx, waiting });
        // Room to build tables or think a move over, and still over at once when the user says stop.
        let budget = Rc::new(Cell::new(Instant::now() + THINK));
        let js = {
            let js = Runtime::new()?;
            js.set_memory_limit(64 << 20);
            js.set_max_stack_size(512 << 10);
            let (b2, c2, q2) = (budget.clone(), cancel.clone(), quit.clone());
            js.set_interrupt_handler(Some(Box::new(move || Instant::now() > b2.get() || c2.load(Ordering::Relaxed) != epoch || q2.load(Ordering::Relaxed))));
            js
        };
        let ready = |code: &str, mem: &str| -> Result<Context> {
            budget.set(Instant::now() + THINK);
            let cx = Context::full(&js)?;
            cx.with(|ctx| program(&ctx, &t, code, mem))?;
            Ok(cx)
        };
        // A picture to begin with: what is worked out before the first frame may need one, too.
        {
            let sh = &mut *t.shot.borrow_mut();
            (sh.w, sh.h, _) = frames.latest(&mut sh.px);
        }
        let mut cx = match ready(&order.code, "{}") {
            Ok(cx) => cx,
            Err(e) => {
                let _ = order.done.send((Err(e), None));
                return Ok((None, None));
            }
        };
        let mut done = Some(order.done);
        seq.mark_changed();
        loop {
            let (since, mut costs) = (Instant::now(), vec![]);
            let report = |reason: String, costs: &mut Vec<f32>, mem: &str| {
                let mut lat = std::mem::take(&mut *felt.lock().unwrap());
                let mut c = std::mem::take(costs);
                lat.sort_by(f32::total_cmp);
                c.sort_by(f32::total_cmp);
                Report {
                    reason, frames: c.len() as u32, seconds: since.elapsed().as_secs_f32(), script_ms_p50: pct(&c, 0.5), script_ms_p95: pct(&c, 0.95), react_ms_p50: pct(&lat, 0.5), react_ms_p95: pct(&lat, 0.95),
                    inputs: lat.len() as u32, area: [a.x, a.y, a.w, a.h], log: t.log.take().into(), mem: serde_json::from_str(mem).ok().filter(|m| mem.len() < 3000 && *m != serde_json::json!({})),
                }
            };
            let next = cx.with(|ctx| -> Result<Next> {
                let g = ctx.globals();
                let (s, io, f): (Object, Object, Function) = (g.get("s")?, g.get("io")?, g.get("frame")?);
                loop {
                    // Wait for the next frame, but still call the script every 50 ms on a still screen so timers work.
                    let r = rt.block_on(tokio::time::timeout(Duration::from_millis(50), seq.changed()));
                    if matches!(r, Ok(Err(_))) {
                        bail!("screen capture stopped");
                    }
                    if cancel.load(Ordering::Relaxed) != epoch {
                        return Ok(Next::Over("stopped by the user".into()));
                    }
                    if quit.load(Ordering::Relaxed) || done.is_some() && order.quit.load(Ordering::Relaxed) {
                        return Ok(Next::Over("ended".into()));
                    }
                    if since.elapsed().as_secs_f32() > order.seconds {
                        return Ok(Next::Over("time is up".into()));
                    }
                    let (vain, stands) = (t.past.borrow().in_vain(t.at.get()), t.past.borrow().stands(t.at.get()));
                    if (vain || stands || order.tell.is_some_and(|n| since.elapsed().as_secs_f32() > n)) && let Some(d) = done.take() {
                        let how = if vain || t.past.borrow().vain.is_some_and(|v| v.1 >= 5) { VAIN } else if stands { "for 5 s nothing has moved any more" } else { "" };
                        let how = [how, "it plays on"].into_iter().filter(|h| !h.is_empty()).collect::<Vec<_>>().join("; ");
                        let _ = d.send((Ok(report(how, &mut costs, &memory(&ctx))), t.past.borrow().strip()));
                        let past = &mut *t.past.borrow_mut();
                        (past.vain, past.new) = (None, (0, 0.0));
                    } else if vain {
                        return Ok(Next::Over(VAIN.into()));
                    }
                    if let Ok(o) = orders.try_recv() {
                        return Ok(Next::Other(o));
                    }
                    {
                        let mut sh = t.shot.borrow_mut();
                        let sh = &mut *sh;
                        std::mem::swap(&mut sh.px, &mut sh.prev);
                        let ts;
                        (sh.w, sh.h, ts) = frames.latest(&mut sh.px);
                        t.ts.set(if r.is_ok() { ts } else { now_us() });
                        t.at.set(start.elapsed().as_secs_f64() * 1000.0);
                        t.past.borrow_mut().see(sh, a, k, t.at.get());
                    }
                    let began = Instant::now();
                    budget.set(began + THINK);
                    s.set("t", t.at.get())?;
                    f.call::<_, ()>((s.clone(), io.clone())).catch(&ctx).map_err(|e| anyhow!("{e}"))?;
                    costs.push(began.elapsed().as_secs_f32() * 1000.0);
                    if let Some(r) = t.stop.borrow_mut().take() {
                        return Ok(Next::Over(r));
                    }
                }
            });
            budget.set(Instant::now() + THINK);
            let mem = cx.with(|ctx| memory(&ctx));
            match next {
                Ok(Next::Other(new)) => match ready(&new.code, &mem) {
                    Ok(other) => {
                        t.waiting.fetch_add(1, Ordering::Relaxed);
                        let _ = t.tx.send((Io::Free, now_us()));
                        t.log.borrow_mut().clear();
                        t.past.borrow_mut().new = (0, 0.0);
                        (cx, done) = (other, Some(new.done));
                        order = Order { done: oneshot::channel().0, ..new };
                    }
                    // The one before is better than none.
                    Err(e) => {
                        let _ = new.done.send((Err(anyhow!("{e}; the one before it plays on")), None));
                    }
                },
                end => {
                    let how = end.map(|n| if let Next::Over(r) = n { r } else { String::new() });
                    let strip = t.past.borrow().strip();
                    // What is still on its way out belongs to it.
                    let until = Instant::now() + Duration::from_millis(500);
                    while t.waiting.load(Ordering::Relaxed) > 0 && !quit.load(Ordering::Relaxed) && cancel.load(Ordering::Relaxed) == epoch && Instant::now() < until {
                        std::thread::sleep(Duration::from_millis(2));
                    }
                    let r = how.map(|h| report(h, &mut costs, &mem));
                    return Ok::<_, anyhow::Error>(match done {
                        Some(d) => {
                            let _ = d.send((r, strip));
                            (None, None)
                        }
                        None => (Some(r.and_then(|r| Ok(serde_json::to_string(&r)?)).unwrap_or_else(|e| e.to_string())), strip),
                    });
                }
            }
        }
    })
    .await;
    let _ = pump.await;
    played.ok().and_then(Result::ok).unwrap_or_default()
}

/// Carries out what the program does, in order.
async fn pump(d: Arc<Desk>, mut rx: mpsc::UnboundedReceiver<(Io, u64)>, left: Arc<AtomicUsize>, felt: Arc<Mutex<Vec<f32>>>, over: impl Fn() -> bool) {
    let mut down: Vec<u32> = vec![];
    let mut held = false;
    // A program that moves the pointer wants it to be there; one that only clicks, and not all the time, can leave it to the user.
    let mut stays = false;
    let mut clicked = false;
    let mut pressed = tokio::time::Instant::now() - PRESS;
    while let Some((io, ts)) = rx.recv().await {
        // Stopped: what was still to come is dropped, and only what is held down is let go.
        if over() {
            break;
        }
        let _ = match io {
            Io::Key(k, press) => {
                down.retain(|x| *x != k);
                if press {
                    down.push(k)
                }
                d.sym(k, press).await
            }
            Io::Move(x, y) => {
                stays = true;
                d.move_to(x, y).await
            }
            Io::Click(x, y) => {
                // Coming and going between clicks takes a page longer than the clicks themselves.
                stays |= clicked && pressed.elapsed() < RAPID;
                clicked = true;
                tokio::time::sleep_until(pressed + PRESS).await;
                pressed = tokio::time::Instant::now();
                if stays {
                    let _ = d.move_to(x, y).await;
                }
                d.click(x, y, "left", 1).await
            }
            Io::Button(press) => {
                if press {
                    tokio::time::sleep_until(pressed + PRESS).await;
                    pressed = tokio::time::Instant::now();
                }
                held = press;
                d.button("left", press).await
            }
            Io::Free => {
                free(&d, &mut down, &mut held).await;
                left.fetch_sub(1, Ordering::Relaxed);
                continue;
            }
        };
        left.fetch_sub(1, Ordering::Relaxed);
        felt.lock().unwrap().push(now_us().saturating_sub(ts) as f32 / 1000.0);
    }
    free(&d, &mut down, &mut held).await;
    d.let_go().await;
    let _ = d.flush().await;
}

/// Never leaves a key or button stuck.
async fn free(d: &Desk, down: &mut Vec<u32>, held: &mut bool) {
    for k in down.drain(..) {
        let _ = d.sym(k, false).await;
    }
    if std::mem::take(held) {
        let _ = d.button("left", false).await;
    }
}

fn opts(o: &rquickjs::prelude::Opt<Object<'_>>) -> (Option<i32>, Option<Vec<f64>>, Option<i32>) {
    let Some(o) = &o.0 else { return (None, None, None) };
    (o.get("tol").ok(), o.get("in").ok(), o.get("min").ok())
}

fn pct(v: &[f32], p: f32) -> f32 {
    if v.is_empty() { 0.0 } else { (v[((v.len() - 1) as f32 * p) as usize] * 100.0).round() / 100.0 }
}

pub fn now_us() -> u64 {
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: t is a valid timespec. Same clock as Python's time.monotonic_ns().
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut t) };
    t.tv_sec as u64 * 1_000_000 + t.tv_nsec as u64 / 1000
}

#[cfg(test)]
mod tests {
    use super::*;
    fn shot(w: usize, h: usize, boxes: &[(usize, usize, usize, usize, [u8; 3])]) -> Shot {
        let mut px = vec![0u8; w * h * 4];
        for &(x, y, bw, bh, c) in boxes {
            for j in y..y + bh {
                for i in x..x + bw {
                    let k = (j * w + i) * 4;
                    px[k..k + 3].copy_from_slice(&[c[2], c[1], c[0]]);
                }
            }
        }
        Shot { w, h, px, prev: vec![] }
    }
    #[test]
    fn finds_separate_and_joined_shapes() {
        let red = [255, 0, 0];
        // Two separate boxes and a U shape that only joins on its last row.
        let s = shot(200, 100, &[(10, 10, 20, 20, red), (60, 10, 5, 5, red), (100, 10, 5, 30, red), (120, 10, 5, 30, red), (100, 40, 25, 5, red)]);
        let a = Area { x: 0, y: 0, w: 200, h: 100 };
        let b = blobs(&s, a, |p, _| near(p, red, 10), 5);
        assert_eq!(b.len(), 3);
        assert_eq!(b[0], (100, 10, 25, 35, 425));
        assert_eq!(b[1], (10, 10, 20, 20, 400));
        let part = blobs(&s, Area { x: 50, y: 0, w: 40, h: 50 }, |p, _| near(p, red, 10), 5);
        assert_eq!(part, vec![(10, 10, 5, 5, 25)]);
    }
    #[test]
    fn colours() {
        assert_eq!(colour("#f00"), Some([255, 0, 0]));
        assert_eq!(colour("0080ff"), Some([0, 128, 255]));
        assert_eq!(colour("red"), None);
    }
}
