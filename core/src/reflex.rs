//! Reflexes: a small program the model writes once, run locally on every screen frame, so it can play games and track
//! moving things in milliseconds while the model only coaches.
use crate::desk::Desk;
use anyhow::{Result, anyhow, bail};
use rquickjs::{CatchResultExt, Context, Ctx, Function, Object, Runtime};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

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
    if h.len() != 6 {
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
}

const PRELUDE: &str = "globalThis.console={log:(...a)=>io.log(a.map(x=>typeof x==='string'?x:JSON.stringify(x)).join(' '))};";

/// The longest the program may go without giving the screen another look.
const THINK: Duration = Duration::from_secs(3);
/// Key and mouse events still on their way out; a program that makes more than this has run wild.
const QUEUE: usize = 400;
/// The least time between two presses of the mouse: about two in a frame, which a page can still keep up with.
const PRESS: Duration = Duration::from_millis(8);
/// How many clicks may be on their way to the shell before one is waited for.
const AHEAD: usize = 4;

/// Runs `code` (which must define `frame(s, io)`) until it stops itself, time runs out, or `cancel` moves on from `epoch`.
pub async fn run(desk: Arc<Desk>, code: String, area: Option<[i32; 4]>, seconds: f32, (cancel, epoch): (Arc<AtomicU64>, u64)) -> Result<Report> {
    let frames = desk.frames().await?;
    let (tx, mut rx) = mpsc::unbounded_channel::<(Io, u64)>();
    let waiting = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (lat_tx, mut lat_rx) = mpsc::unbounded_channel::<f32>();
    let d2 = desk.clone();
    let (c3, left) = (cancel.clone(), waiting.clone());
    let pump = tokio::spawn(async move {
        let mut down: Vec<u32> = vec![];
        let mut held = false;
        // A program that moves the pointer wants it to be there; one that only clicks can leave it to the user.
        let mut stays = false;
        let mut clicked = false;
        let mut going = std::collections::VecDeque::new();
        let mut n = 0u32;
        let mut pressed = tokio::time::Instant::now() - PRESS;
        while let Some((io, ts)) = rx.recv().await {
            left.fetch_sub(1, Ordering::Relaxed);
            // Stopped: what was still to come is dropped, and only what is held down is let go.
            if c3.load(Ordering::Relaxed) != epoch {
                break;
            }
            n += 1;
            if !matches!(io, Io::Click(..)) {
                for tap in going.drain(..) {
                    let _ = tap.await;
                }
            }
            let _ = match io {
                Io::Key(k, d) => {
                    down.retain(|x| *x != k);
                    if d {
                        down.push(k)
                    }
                    d2.sym(k, d).await
                }
                Io::Move(x, y) => {
                    stays = true;
                    d2.move_to(x, y).await
                }
                Io::Click(x, y) => {
                    tokio::time::sleep_until(pressed + PRESS).await;
                    pressed = tokio::time::Instant::now();
                    if stays {
                        let there = d2.move_to(x, y).await.and(d2.button("left", true).await);
                        there.and(d2.button("left", false).await)
                    } else {
                        // The shell answers about once a frame, so a few go out ahead of its answers, in their order.
                        let ahead = clicked && d2.taps();
                        clicked = true;
                        let (d3, mut one) = (&d2, None);
                        let mut tap = Box::pin(async move { d3.click(x, y, "left", 1).await });
                        if ahead {
                            one = tokio::select! { biased; r = &mut tap => Some(r), _ = std::future::ready(()) => None };
                        }
                        match one {
                            Some(r) => r,
                            None if ahead => {
                                going.push_back(tap);
                                if going.len() > AHEAD { going.pop_front().unwrap().await } else { Ok(()) }
                            }
                            None => tap.await,
                        }
                    }
                }
                Io::Button(d) => {
                    if d {
                        tokio::time::sleep_until(pressed + PRESS).await;
                        pressed = tokio::time::Instant::now();
                    }
                    held = d;
                    d2.button("left", d).await
                }
            };
            let _ = lat_tx.send((now_us().saturating_sub(ts)) as f32 / 1000.0);
        }
        for tap in going {
            let _ = tap.await;
        }
        // Never leave a key or button stuck.
        for k in down {
            let _ = d2.sym(k, false).await;
        }
        if held {
            let _ = d2.button("left", false).await;
        }
        d2.let_go().await;
        let _ = d2.flush().await;
        n
    });
    let ((w, h), k) = (desk.size(), desk.dense());
    // Everything the program sees and gives counts from the corner of the screen, as everywhere else.
    let a = area.map(|a| Area { x: a[0], y: a[1], w: a[2], h: a[3] }).unwrap_or(Area { x: 0, y: 0, w: w as i32, h: h as i32 });
    let mut seq = frames.seq.clone();
    let rt = tokio::runtime::Handle::current();
    let mut rep = tokio::task::spawn_blocking(move || -> Result<Report> {
        let start = Instant::now();
        let shot = Rc::new(RefCell::new(Shot::default()));
        let (ts, stop, log) = (Rc::new(RefCell::new(0u64)), Rc::new(RefCell::new(None::<String>)), Rc::new(RefCell::new(Vec::<String>::new())));
        let js = Runtime::new()?;
        js.set_memory_limit(64 << 20);
        js.set_max_stack_size(512 << 10);
        // Room to build tables or think a move over, and still over at once when the user says stop.
        let budget = Rc::new(RefCell::new(Instant::now() + THINK));
        let b2 = budget.clone();
        let (c2, e2) = (cancel.clone(), epoch);
        js.set_interrupt_handler(Some(Box::new(move || Instant::now() > *b2.borrow() || c2.load(Ordering::Relaxed) != e2)));
        let cx = Context::full(&js)?;
        let mut costs = vec![];
        let mut n = 0u32;
        let reason = cx.with(|ctx| -> Result<String> {
            let g = ctx.globals();
            let (s, io) = (Object::new(ctx.clone())?, Object::new(ctx.clone())?);
            s.set("x", a.x)?;
            s.set("y", a.y)?;
            s.set("w", a.w)?;
            s.set("h", a.h)?;
            let sh = shot.clone();
            s.set("px", Function::new(ctx.clone(), move |x: f64, y: f64| sh.borrow().at((x * k) as i32, (y * k) as i32).map(|c| format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])))?)?;
            // The part to be searched, in the pixels of the frame, never beyond the play area.
            let sub = move |r: Option<Vec<f64>>| {
                let whole = [a.x, a.y, a.x + a.w, a.y + a.h].map(f64::from);
                let q = match r.as_deref() {
                    Some([x, y, w, h]) => [x.max(whole[0]), y.max(whole[1]), (x + w).min(whole[2]), (y + h).min(whole[3])],
                    _ => whole,
                }
                .map(|v| (v * k).round() as i32);
                Area { x: q[0], y: q[1], w: q[2] - q[0], h: q[3] - q[1] }
            };
            let shift = move |b: Blob, q: Area| ((b.0 + q.x) as f64 / k, (b.1 + q.y) as f64 / k, b.2 as f64 / k, b.3 as f64 / k, b.4);
            let search = move |sh: &Shot, c: &str, tol: Option<i32>, r: Option<Vec<f64>>, min: Option<i32>| -> Vec<Seen> {
                let Some(c) = colour(c) else { return vec![] };
                let q = sub(r);
                blobs(sh, q, |p, _| near(p, c, tol.unwrap_or(24)), min.unwrap_or(12)).into_iter().map(|b| shift(b, q)).collect()
            };
            let sh = shot.clone();
            s.set(
                "find",
                Function::new(ctx.clone(), one(move |ctx, c, o| {
                    let (t, r, m) = opts(&o);
                    search(&sh.borrow(), &c, t, r, m).first().map(|b| obj(&ctx, *b)).transpose()
                }))?,
            )?;
            let sh = shot.clone();
            s.set(
                "all",
                Function::new(ctx.clone(), many(move |ctx, c, o| {
                    let (t, r, m) = opts(&o);
                    search(&sh.borrow(), &c, t, r, m).into_iter().map(|b| obj(&ctx, b)).collect()
                }))?,
            )?;
            let sh = shot.clone();
            s.set(
                "moved",
                Function::new(ctx.clone(), diff(move |ctx, o| {
                    let (t, r, m) = opts(&o);
                    let sh = sh.borrow();
                    if sh.prev.len() != sh.px.len() {
                        return Ok(vec![]);
                    }
                    let (q, t) = (sub(r), t.unwrap_or(24));
                    let prev = &sh.prev;
                    blobs(&sh, q, |p, i| !near(p, [prev[i + 2], prev[i + 1], prev[i]], t), m.unwrap_or(12)).into_iter().map(|b| obj(&ctx, shift(b, q))).collect()
                }))?,
            )?;
            let behind = waiting.clone();
            // Beyond the limit an event is dropped, and the program sees it as an error.
            let tx = Rc::new(move |e: (Io, u64)| -> rquickjs::Result<()> {
                if waiting.fetch_add(1, Ordering::Relaxed) >= QUEUE {
                    waiting.fetch_sub(1, Ordering::Relaxed);
                    return Err(rquickjs::Error::new_from_js("event", "event: too many at once"));
                }
                let _ = tx.send(e);
                Ok(())
            });
            let key = |c: &str| crate::keys::parse(c).map(|k| k.sym).map_err(|_| rquickjs::Error::new_from_js("key name", "key"));
            for (name, downs) in [("down", &[true][..]), ("up", &[false][..]), ("tap", &[true, false][..])] {
                let (tx, ts) = (tx.clone(), ts.clone());
                io.set(
                    name,
                    Function::new(ctx.clone(), move |k: String| -> rquickjs::Result<()> {
                        let k = key(&k)?;
                        for d in downs {
                            tx((Io::Key(k, *d), *ts.borrow()))?;
                        }
                        Ok(())
                    })?,
                )?;
            }
            let (t2, ts2) = (tx.clone(), ts.clone());
            io.set("move", Function::new(ctx.clone(), move |x: f64, y: f64| t2((Io::Move(x, y), *ts2.borrow())))?)?;
            let (t2, ts2) = (tx.clone(), ts.clone());
            let last = std::cell::Cell::new((f64::NAN, f64::NAN));
            io.set(
                "click",
                Function::new(ctx.clone(), move |ctx: Ctx<'_>, x: f64, y: f64| -> rquickjs::Result<()> {
                    if !(a.x as f64..=(a.x + a.w) as f64).contains(&x) || !(a.y as f64..=(a.y + a.h) as f64).contains(&y) {
                        return Err(rquickjs::Exception::throw_message(&ctx, &format!("{x},{y} is outside the play area, which is x {} to {}, y {} to {} on the screen", a.x, a.x + a.w, a.y, a.y + a.h)));
                    }
                    let t = *ts2.borrow();
                    // Clicking one spot as fast as it goes: enough of them are on their way.
                    if last.replace((x, y)) == (x, y) && behind.load(Ordering::Relaxed) > 6 {
                        return Ok(());
                    }
                    t2((Io::Click(x, y), t))
                })?,
            )?;
            for (name, d) in [("press", true), ("release", false)] {
                let (t2, ts2) = (tx.clone(), ts.clone());
                io.set(name, Function::new(ctx.clone(), move || t2((Io::Button(d), *ts2.borrow())))?)?;
            }
            let st = stop.clone();
            io.set("stop", Function::new(ctx.clone(), move |r: rquickjs::prelude::Opt<String>| *st.borrow_mut() = Some(r.0.unwrap_or_else(|| "finished".into())))?)?;
            let lg = log.clone();
            io.set(
                "log",
                Function::new(ctx.clone(), move |m: rquickjs::Coerced<String>| {
                    let mut l = lg.borrow_mut();
                    if l.len() < 30 {
                        l.push(m.0.chars().take(200).collect());
                    }
                })?,
            )?;
            g.set("s", s.clone())?;
            g.set("io", io.clone())?;
            let err = |e: rquickjs::CaughtError<'_>| anyhow!("{e}");
            ctx.eval::<(), _>(PRELUDE).catch(&ctx).map_err(err)?;
            ctx.eval::<(), _>(code.as_bytes()).catch(&ctx).map_err(err)?;
            let f: Function = g.get("frame").map_err(|_| anyhow!("the code must define function frame(s, io)"))?;
            seq.mark_changed();
            loop {
                // Wait for the next frame, but still call the script every 50 ms on a still screen so timers work.
                let r = rt.block_on(tokio::time::timeout(Duration::from_millis(50), seq.changed()));
                if matches!(r, Ok(Err(_))) {
                    bail!("screen capture stopped");
                }
                if cancel.load(Ordering::Relaxed) != epoch {
                    return Ok("stopped by the user".into());
                }
                let el = start.elapsed().as_secs_f32();
                if el > seconds {
                    return Ok("time is up".into());
                }
                {
                    let mut sh = shot.borrow_mut();
                    let sh = &mut *sh;
                    std::mem::swap(&mut sh.px, &mut sh.prev);
                    let (w, h, t) = frames.latest(&mut sh.px);
                    (sh.w, sh.h) = (w, h);
                    *ts.borrow_mut() = if r.is_ok() { t } else { now_us() };
                }
                let t = Instant::now();
                *budget.borrow_mut() = t + THINK;
                s.set("t", el as f64 * 1000.0)?;
                f.call::<_, ()>((s.clone(), io.clone())).catch(&ctx).map_err(err)?;
                costs.push(t.elapsed().as_secs_f32() * 1000.0);
                n += 1;
                if let Some(r) = stop.borrow_mut().take() {
                    return Ok(r);
                }
            }
        })?;
        costs.sort_by(f32::total_cmp);
        Ok(Report { reason, frames: n, seconds: start.elapsed().as_secs_f32(), script_ms_p50: pct(&costs, 0.5), script_ms_p95: pct(&costs, 0.95), log: log.take(), area: [a.x, a.y, a.w, a.h], ..Default::default() })
    })
    .await?;
    let inputs = pump.await.unwrap_or(0);
    let mut lat = vec![];
    while let Ok(l) = lat_rx.try_recv() {
        lat.push(l);
    }
    lat.sort_by(f32::total_cmp);
    if let Ok(r) = &mut rep {
        (r.inputs, r.react_ms_p50, r.react_ms_p95) = (inputs, pct(&lat, 0.5), pct(&lat, 0.95));
    }
    rep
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
