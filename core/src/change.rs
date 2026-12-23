//! What changed on the screen, from its frames: whether a click did anything, and when things have come to rest. Works for
//! every app, also one that tells nothing about itself.
use crate::desk::Frames;
use std::sync::Arc;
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
    fn stirred(&self, by: u8, old: &Glance, except: &[[f64; 4]]) -> f64 {
        if self.at.len() != old.at.len() {
            return 1.0;
        }
        let (n, left, right) = self.differ_by(by, old, except).fold((0, f64::MAX, f64::MIN), |b, p| (b.0 + 1, b.1.min(p.0), b.2.max(p.0)));
        if right - left < 12.0 { 0.0 } else { n as f64 / self.at.len().max(1) as f64 }
    }

    /// How much of the screen is different, from 0 to 1.
    pub fn moved(&self, old: &Glance, except: &[[f64; 4]]) -> f64 {
        if self.at.len() != old.at.len() {
            return 1.0;
        }
        self.differ(old, except).count() as f64 / self.at.len().max(1) as f64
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

/// What the screen has done since an action.
#[derive(Clone, Copy)]
pub struct Moved {
    /// How much of it is different now.
    pub far: f64,
    /// When it last moved.
    pub since: Instant,
    /// The same with what the eye hardly sees: the end of a fade, after which the rest may come.
    pub faint: Instant,
}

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
    pub fn start(f: &Arc<Frames>, dense: f64, before: Glance, except: impl Fn() -> Vec<[f64; 4]> + Send + 'static) -> Watch {
        let began = Instant::now();
        let (tx, now) = watch::channel(Moved { far: 0.0, since: began, faint: began });
        let (f, mut seq) = (Arc::downgrade(f), f.seq.clone());
        let task = tokio::spawn(async move {
            let (mut px, mut last, mut close) = (vec![], before.clone(), before.clone());
            // Looking costs a little of the processor, and what comes much later isn't from this action.
            while began.elapsed() < Duration::from_secs(30) {
                seq.mark_unchanged();
                {
                    let Some(f) = f.upgrade() else { return };
                    let (now, ours) = (Glance::take(&f, dense, &mut px), except());
                    let mut m = *tx.borrow();
                    if now.stirred(8, &last, &ours) > SAME {
                        m.since = Instant::now();
                        last = now.clone();
                    }
                    if now.stirred(1, &close, &ours) > SAME {
                        m.faint = Instant::now();
                        close = now.clone();
                    }
                    m.far = now.stirred(8, &before, &ours);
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
            let quiet = if m.far > NEW { 180 } else { 600 };
            if m.far > SAME && m.since.max(done).elapsed() >= Duration::from_millis(quiet) || !self.lives() {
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
            let (from, quiet) = match m.far > SAME {
                false => (done, 450),
                // What moved before the action was over may have been the way to it, such as scrolling there.
                true if m.faint < done => (done, 300),
                true => (m.faint, if m.far > NEW { 150 } else { 300 }),
            };
            if from.elapsed() >= Duration::from_millis(quiet) {
                return true;
            }
            if !self.lives() || Instant::now() > end {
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
        // A patch counts as movement; a scroll bar at the edge doesn't, unless something else moves too.
        let mut bar = was.clone();
        for y in 20..180 {
            for x in 290..296 {
                bar[(y * w + x) * 4 + 1] = 20;
            }
        }
        let c = Glance::of(&bar, w, 2.0);
        assert!(c.moved(&a, &[]) > SAME && c.stirred(8, &a, &[]) == 0.0);
        assert!(b.stirred(8, &a, &[]) > SAME && b.stirred(8, &c, &[]) > SAME);
    }
}
