//! What changed on the screen, from its frames: whether a click did anything, and when things have come to rest. Works for
//! every app, also one that tells nothing about itself.
use crate::desk::Frames;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::watch;

/// Every so many pixels across and down one is looked at.
const STEP: usize = 6;

/// The screen, thinned out to a few thousand points.
#[derive(Clone, Default)]
pub struct Glance {
    w: usize,
    /// Screen pixels, as windows count them, between two points.
    gap: f64,
    at: Vec<[u8; 3]>,
}

impl Glance {
    pub fn take(f: &Frames, dense: f64, px: &mut Vec<u8>) -> Glance {
        let (w, ..) = f.rows(STEP, px);
        Self::thin(px, 1, w, dense)
    }

    /// Of a whole frame.
    pub fn of(px: &[u8], w: usize, dense: f64) -> Glance {
        Self::thin(px, STEP, w, dense)
    }

    fn thin(px: &[u8], every: usize, w: usize, dense: f64) -> Glance {
        let at = px.chunks_exact(w.max(1) * 4).step_by(every).flat_map(|r| r.as_chunks::<4>().0.iter().step_by(STEP).map(|p| [p[0], p[1], p[2]])).collect();
        Glance { w: w.div_ceil(STEP), gap: STEP as f64 / dense, at }
    }

    /// The points that differ, but for those in `except` (x, y, w, h).
    fn differ<'a>(&'a self, old: &'a Glance, except: &'a [[f64; 4]]) -> impl Iterator<Item = (f64, f64)> + 'a {
        self.differ_by(8, old, except)
    }

    fn differ_by<'a>(&'a self, by: u8, old: &'a Glance, except: &'a [[f64; 4]]) -> impl Iterator<Item = (f64, f64)> + 'a {
        let same = self.at.len() == old.at.len();
        let all = self.at.iter().zip(&old.at).enumerate().filter(move |(_, (a, b))| same && (0..3).any(|c| a[c].abs_diff(b[c]) > by));
        all.map(|(i, _)| ((i % self.w) as f64 * self.gap, (i / self.w) as f64 * self.gap)).filter(|(x, y)| !except.iter().any(|r| *x >= r[0] && *x < r[0] + r[2] && *y >= r[1] && *y < r[1] + r[3]))
    }

    /// The same without what only is a thin upright line: a scroll bar that fades away, a caret that blinks.
    fn stirred(&self, by: u8, old: &Glance, except: &[[f64; 4]], busy: &Squares) -> f64 {
        if self.at.len() != old.at.len() {
            return 1.0;
        }
        let (n, left, right) = self.differ_by(by, old, except).filter(|p| !busy.has(*p)).fold((0, f64::MAX, f64::MIN), |b, p| (b.0 + 1, b.1.min(p.0), b.2.max(p.0)));
        if right - left < 12.0 { 0.0 } else { n as f64 / self.at.len().max(1) as f64 }
    }

    /// How much of the screen is different, from 0 to 1.
    pub fn moved(&self, old: &Glance, except: &[[f64; 4]]) -> f64 {
        if self.at.len() != old.at.len() {
            return 1.0;
        }
        self.differ(old, except).count() as f64 / self.at.len().max(1) as f64
    }

    /// Whether what is different has mostly gone, with nothing in its place: an old page is away and the new one not there yet.
    fn emptied(&self, old: &Glance, except: &[[f64; 4]]) -> bool {
        let drawn = |g: &Glance, i: usize| g.at.get(i + 1).is_some_and(|b| (0..3).any(|c| g.at[i][c].abs_diff(b[c]) > 8));
        let at = self.differ(old, except).map(|(x, y)| (y / self.gap).round() as usize * self.w + (x / self.gap).round() as usize);
        let (now, was) = at.fold((0, 0), |n, i| (n.0 + drawn(self, i) as usize, n.1 + drawn(old, i) as usize));
        now * 4 < was
    }

    /// Whether anything is different within `r` of a place.
    pub fn moved_at(&self, old: &Glance, (x, y): (f64, f64), r: f64, except: &[[f64; 4]]) -> bool {
        self.at.len() != old.at.len() || self.differ(old, except).any(|p| (p.0 - x).abs() <= r && (p.1 - y).abs() <= r)
    }
}

/// How little of the screen may be different for it to count as the same: a cursor that blinks or a clock that ticks is not movement.
const SAME: f64 = 0.0004;
/// From here on it is a new view. Something smaller may only be the button that was pressed.
pub const NEW: f64 = 0.02;

/// Screen pixels to the side of a square.
const SIDE: usize = 32;

/// The screen as one number for each square of it. Unlike a glance it tells every change, however small.
#[derive(Clone, Default)]
pub struct Tiles {
    across: usize,
    at: Vec<u64>,
}

impl Tiles {
    /// Of the newest frame, which one that is, and when it was drawn.
    pub fn take(f: &Frames) -> (Tiles, u64, Instant) {
        f.each_row(Tiles::default, |t, y, row| t.add(y, row))
    }

    /// Of a whole frame.
    pub fn of(px: &[u8], w: usize) -> Tiles {
        let mut t = Tiles::default();
        px.chunks_exact(w.max(1) * 4).enumerate().for_each(|(y, row)| t.add(y, row));
        t
    }

    fn add(&mut self, y: usize, row: &[u8]) {
        self.across = row.len().div_ceil(SIDE * 4);
        if y.is_multiple_of(SIDE) {
            self.at.resize(self.at.len() + self.across, 0);
        }
        let from = self.at.len() - self.across;
        for (sum, part) in self.at[from..].iter_mut().zip(row.chunks(SIDE * 4)) {
            // Each pair of pixels times an odd number of its own: any single change shows, and two that cancel out are not to be expected.
            let line = part.as_chunks::<8>().0.iter().zip(1u64..).fold(0u64, |s, (p, n)| s.wrapping_add(u64::from_le_bytes(*p).wrapping_mul(n.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)));
            *sum = (*sum ^ line).wrapping_mul(0xD6E8_FEB8_6659_FD93).rotate_left(29);
        }
    }

    /// The squares that aren't the same in both; all of them if they are of different screens.
    fn differ<'a>(&'a self, old: &'a Tiles) -> impl Iterator<Item = usize> + 'a {
        let other = self.at.len() != old.at.len();
        (0..self.at.len()).filter(move |&i| other || self.at[i] != old.at[i])
    }
}

/// Some of the squares.
#[derive(Clone, Default)]
pub struct Squares {
    across: usize,
    /// The side of one, as windows count it.
    side: f64,
    at: Vec<bool>,
}

impl Squares {
    fn has(&self, (x, y): (f64, f64)) -> bool {
        self.across > 0 && self.at.get((y / self.side) as usize * self.across + (x / self.side) as usize).copied().unwrap_or(false)
    }

    /// How much of the screen they are, from 0 to 1.
    pub fn share(&self) -> f64 {
        self.at.iter().filter(|b| **b).count() as f64 / self.at.len().max(1) as f64
    }
}

/// So often a square has to have changed, this far apart and within this time, for it to be one that moves by itself: a film, a sign that turns, a
/// caret. What an action brings, a fade say, is over sooner.
const OFTEN: usize = 4;
const APART: Duration = Duration::from_millis(200);
const LATELY: Duration = Duration::from_millis(2500);

/// Goes with the screen from frame to frame: since when each part of it has been at rest, and which parts never are.
#[derive(Default)]
pub struct Stir {
    now: Arc<Tiles>,
    seq: u64,
    /// The side of a square, as windows count it.
    side: f64,
    moves: Vec<Moves>,
}

/// When a square last changed, and some of the times it did before, the newest first.
#[derive(Clone, Default)]
struct Moves {
    last: Option<Instant>,
    some: [Option<Instant>; OFTEN],
}

impl Moves {
    fn add(&mut self, at: Instant) {
        self.last = Some(at);
        if self.some[0].is_none_or(|t| at.saturating_duration_since(t) >= APART) {
            self.some.rotate_right(1);
            self.some[0] = Some(at);
        }
    }

    /// It moves by itself.
    fn restless(&self, at: Instant) -> bool {
        self.some[OFTEN - 1].is_some_and(|t| at.saturating_duration_since(t) <= LATELY)
    }
}

impl Stir {
    /// Takes in the newest frame, if it hasn't yet.
    pub fn see(&mut self, f: &Frames, dense: f64) {
        if f.newest() != self.seq || self.moves.is_empty() {
            // By when it was drawn: where nobody has looked for a while, what changed long ago would seem to have moved just now.
            let (now, seq, at) = Tiles::take(f);
            self.seq = seq;
            self.add(now, dense, at);
        }
    }

    fn add(&mut self, now: Tiles, dense: f64, at: Instant) {
        if now.at.len() != self.now.at.len() {
            // Another screen: nothing of it was seen moving.
            self.moves = vec![Default::default(); now.at.len()];
        } else {
            let all: Vec<usize> = now.differ(&self.now).collect();
            // A scroll bar that comes or fades away: one column, and long.
            let in_column = |c: usize| all.iter().filter(|i| *i % now.across == c).count();
            let bar = |c: usize| in_column(c) > 4 && (c == 0 || in_column(c - 1) == 0) && in_column(c + 1) == 0;
            let bars: Vec<bool> = (0..now.across).map(bar).collect();
            for i in all.into_iter().filter(|i| !bars[i % now.across]) {
                self.moves[i].add(at);
            }
        }
        self.side = SIDE as f64 / dense;
        self.now = Arc::new(now);
    }

    pub fn now(&self) -> Arc<Tiles> {
        self.now.clone()
    }

    /// Something is about to be done: what changed until now without going on by itself came from what was done before, over and over at the same place maybe.
    fn acts(&mut self) {
        let at = Instant::now();
        self.moves.iter_mut().filter(|m| !m.restless(at)).for_each(|m| m.some = Default::default());
    }

    /// The squares that move by themselves.
    pub fn busy(&self) -> Squares {
        let at = Instant::now();
        Squares { across: self.now.across, side: self.side, at: self.moves.iter().map(|m| m.restless(at)).collect() }
    }

    fn within(&self, i: usize, rects: &[[f64; 4]]) -> bool {
        let (x, y) = ((i % self.now.across) as f64 * self.side, (i / self.now.across) as f64 * self.side);
        rects.iter().any(|r| x + self.side > r[0] && x < r[0] + r[2] && y + self.side > r[1] && y < r[1] + r[3])
    }

    /// When anything last changed but for `ours` and what moves by itself. None: not since this began.
    pub fn last(&self, ours: &[[f64; 4]]) -> Option<Instant> {
        let at = Instant::now();
        self.moves.iter().enumerate().filter(|(i, m)| m.last.is_some() && !m.restless(at) && !self.within(*i, ours)).filter_map(|(_, m)| m.last).max()
    }

    /// How much of the screen is no longer as it was `then`, but for `ours`: of what moved by itself then (`busy`) and still does, and of the rest.
    pub fn since(&self, then: &Tiles, busy: &Squares, ours: &[[f64; 4]]) -> (f64, f64) {
        let now = Instant::now();
        let (mut alone, mut rest) = (0, 0);
        for i in self.now.differ(then).filter(|i| !self.within(*i, ours)) {
            let all_along = busy.at.get(i) == Some(&true) && self.moves[i].restless(now);
            *(if all_along { &mut alone } else { &mut rest }) += 1;
        }
        let part = |n: i32| n as f64 / self.now.at.len().max(1) as f64;
        (part(alone), part(rest))
    }
}

/// What the screen has done since an action.
#[derive(Clone, Copy)]
pub struct Moved {
    /// How much of it moved by itself before that already, and so tells nothing.
    pub busy: f64,
    /// Something small has begun to move and doesn't stop, as signs do that say to wait.
    pub waits: bool,
    /// How much of it is different now.
    pub far: f64,
    /// What was there has gone, and what takes its place is still to come.
    pub bare: bool,
    /// When it last moved.
    pub since: Instant,
    /// The same with what moves by itself: a wait is over only after a sign that says to wait, though a look isn't held up by one.
    pub any: Instant,
    /// The same as `since` with what the eye hardly sees: the end of a fade, after which the rest may come.
    pub faint: Instant,
}

impl Moved {
    /// How long it has to be at rest for what was waited for to be there.
    pub fn quiet(&self) -> Duration {
        Duration::from_millis(if self.far > NEW && !self.bare { 180 } else { 600 })
    }
}

/// So long a sign that says to wait is waited for.
pub const LOADS: Duration = Duration::from_millis(1200);

/// Follows the screen from an action on, so that by the time somebody asks it is known since when it has been at rest.
pub struct Watch {
    now: watch::Receiver<Moved>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Watch {
    /// `before`: the screen before the action. The capture may be ended meanwhile; a watch doesn't hold on to it.
    pub fn start(f: &Arc<Frames>, dense: f64, before: Glance, stir: Arc<Mutex<Stir>>, except: impl Fn() -> Vec<[f64; 4]> + Send + 'static) -> Watch {
        let began = Instant::now();
        let already = {
            let mut s = stir.lock().unwrap();
            s.see(f, dense);
            s.acts();
            s.busy()
        };
        let (tx, now) = watch::channel(Moved { busy: already.share(), waits: false, far: 0.0, bare: false, since: began, any: began, faint: began });
        let (f, mut seq) = (Arc::downgrade(f), f.seq.clone());
        let task = tokio::spawn(async move {
            let (mut px, mut last, mut close, mut had) = (vec![], before.clone(), before.clone(), before.clone());
            // Looking costs a little of the processor, and what comes much later isn't from this action.
            while began.elapsed() < Duration::from_secs(30) {
                seq.mark_unchanged();
                {
                    let Some(f) = f.upgrade() else { return };
                    let ours = except();
                    let (busy, small) = {
                        let mut s = stir.lock().unwrap();
                        s.see(&f, dense);
                        (s.busy(), s.last(&ours))
                    };
                    let now = Glance::take(&f, dense, &mut px);
                    let mut m = *tx.borrow();
                    if now.stirred(8, &last, &ours, &busy) > SAME {
                        m.since = Instant::now();
                        last = now.clone();
                    }
                    if now.stirred(8, &had, &ours, &Squares::default()) > SAME {
                        m.any = Instant::now();
                        had = now.clone();
                    }
                    if now.stirred(1, &close, &ours, &busy) > SAME {
                        m.faint = Instant::now();
                        close = now.clone();
                    }
                    // A letter more at the end of a line is less than a glance sees.
                    m.faint = m.faint.max(m.since).max(small.unwrap_or(m.since));
                    if m.since.max(m.faint) > tx.borrow().since.max(tx.borrow().faint) {
                        crate::mark(&format!("moved {:.4}", now.stirred(8, &before, &ours, &already)));
                    }
                    m.far = now.stirred(8, &before, &ours, &already);
                    m.bare = m.far > NEW && now.emptied(&before, &ours);
                    m.waits = (0.0001..0.015).contains(&(busy.share() - already.share()));
                    tx.send_replace(m);
                }
                // The clock is looked at now and then too: our own windows move without the rest of the screen.
                match tokio::time::timeout(Duration::from_millis(60), seq.changed()).await {
                    Ok(Err(_)) => return,
                    // Not more often than the eye would.
                    Ok(Ok(())) => tokio::time::sleep(Duration::from_millis(28)).await,
                    Err(_) => {}
                }
            }
        });
        Watch { now, task }
    }

    pub fn now(&self) -> Moved {
        *self.now.borrow()
    }

    /// Whether it still follows: the capture may have ended.
    pub fn lives(&self) -> bool {
        !self.task.is_finished()
    }

    /// Returns once what was done, and was over at `done`, has come to something that is at rest. Only the caller knows how long that is worth waiting for.
    pub async fn rest(&self, done: Instant) {
        loop {
            let m = self.now();
            if m.far > SAME && m.any.max(done).elapsed() >= m.quiet() || !self.lives() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(12)).await;
        }
    }

    /// The same for who only wants to see what came of it, if anything: where nothing has moved for this long, nothing will. False if it doesn't come to rest.
    pub async fn calm(&self, done: Instant, max: Duration) -> bool {
        let end = Instant::now() + max;
        loop {
            let m = self.now();
            // Most of it moves all the time: whatever came of it is somewhere in there, and nobody can tell when it is over.
            let blind = m.busy > 0.3;
            let (from, quiet) = match m.far > SAME {
                _ if blind => (done, 200),
                false => (done, 450),
                // What moved before the action was over may have been the way to it, such as scrolling there.
                true if m.faint < done => (done, 300),
                true => (m.faint, if m.far > NEW { 150 } else { 300 }),
            };
            let waits = m.waits && done.elapsed() < LOADS;
            if from.elapsed() >= Duration::from_millis(quiet) && !waits {
                return true;
            }
            if !self.lives() || Instant::now() > end && !waits {
                return false;
            }
            tokio::time::sleep(Duration::from_millis(8)).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_moves_by_itself_is_told_apart_from_what_was_done() {
        let (w, h) = (320, 160);
        let screen = |film: u8, text: u8| {
            let mut px = vec![200u8; w * h * 4];
            // A film in one square, and in another far from it a single pixel that is a little different.
            (0..20).for_each(|y| px[(y * w + 8) * 4..][..40].fill(film));
            px[(100 * w + 200) * 4] = text;
            Tiles::of(&px, w)
        };
        let ago = |ms: u64| Instant::now() - Duration::from_millis(ms);
        let mut s = Stir::default();
        s.add(screen(0, 200), 1.0, ago(1000));
        // Forty pictures a second for a quarter of a second are a fade, not a film.
        (1..10).for_each(|i| s.add(screen(i, 200), 1.0, ago(1000 - i as u64 * 25)));
        assert!(s.busy().share() == 0.0 && s.last(&[]).is_some());
        (10..40).for_each(|i| s.add(screen(i, 200), 1.0, ago(1000 - i as u64 * 25)));
        let (then, busy) = (s.now(), s.busy());
        assert_eq!((busy.share(), s.last(&[])), (1.0 / 50.0, None));
        s.add(screen(90, 200), 1.0, ago(10));
        assert_eq!(s.since(&then, &busy, &[]), (1.0 / 50.0, 0.0));
        s.add(screen(91, 201), 1.0, ago(0));
        assert_eq!(s.since(&then, &busy, &[]), (1.0 / 50.0, 1.0 / 50.0));
        assert_eq!(s.since(&then, &busy, &[[190.0, 90.0, 20.0, 20.0]]).1, 0.0);
        // A scroll bar that fades away is no change; a letter is.
        let bar = |c: u8| { let (w, mut px) = (320, vec![200u8; 320 * 320 * 4]); (0..320).for_each(|y| px[(y * w + 316) * 4] = c); Tiles::of(&px, w) };
        let mut s = Stir::default();
        s.add(bar(10), 1.0, ago(50));
        s.add(bar(90), 1.0, ago(40));
        assert!(s.last(&[]).is_none());
        // The same done over and over isn't a film either, each a little after the last.
        let mut s = Stir::default();
        (0..8).for_each(|i| { s.acts(); s.add(screen(i, 200), 1.0, ago(2000 - i as u64 * 250)) });
        assert_eq!(s.busy().share(), 0.0);
    }

    #[test]
    fn sees_what_changed_and_where() {
        let (w, h) = (300, 200);
        let was = vec![200u8; w * h * 4];
        let mut is = was.clone();
        for y in 100..130 {
            for x in 150..190 {
                is[(y * w + x) * 4 + 1] = 20;
            }
        }
        // At 200% that patch is at 75..95, 50..65 for the windows.
        let (a, b) = (Glance::of(&was, w, 2.0), Glance::of(&is, w, 2.0));
        assert_eq!(b.moved(&b.clone(), &[]), 0.0);
        assert!((0.01..0.04).contains(&b.moved(&a, &[])));
        assert!(b.moved_at(&a, (85.0, 57.0), 10.0, &[]) && !b.moved_at(&a, (30.0, 57.0), 20.0, &[]));
        assert!(!b.moved_at(&a, (85.0, 57.0), 10.0, &[[70.0, 45.0, 30.0, 25.0]]));
        // What was drawn and is gone, not what comes or changes.
        let mut other = was.clone();
        (100..130).for_each(|y| (150..190).step_by(12).for_each(|x| other[(y * w + x) * 4..][..24].fill(90)));
        let c = Glance::of(&other, w, 2.0);
        assert!(a.emptied(&b, &[]) && !b.emptied(&a, &[]) && !c.emptied(&b, &[]) && !a.emptied(&a, &[]));
        // A patch counts as movement; a scroll bar at the edge doesn't, unless something else moves too.
        let mut bar = was.clone();
        for y in 20..180 {
            for x in 290..296 {
                bar[(y * w + x) * 4 + 1] = 20;
            }
        }
        let c = Glance::of(&bar, w, 2.0);
        let none = Squares::default();
        assert!(c.moved(&a, &[]) > SAME && c.stirred(8, &a, &[], &none) == 0.0);
        assert!(b.stirred(8, &a, &[], &none) > SAME && b.stirred(8, &c, &[], &none) > SAME);
    }
}
