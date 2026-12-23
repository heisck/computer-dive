//! What changed on the screen, from its frames: whether a click did anything, and when things have come to rest. Works for
//! every app, also one that tells nothing about itself.
use crate::desk::Frames;
use std::time::{Duration, Instant};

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
        let (w, ..) = f.latest(px);
        Self::of(px, w, dense)
    }

    fn of(px: &[u8], w: usize, dense: f64) -> Glance {
        let at = px.chunks_exact(w.max(1) * 4).step_by(STEP).flat_map(|r| r.as_chunks::<4>().0.iter().step_by(STEP).map(|p| [p[0], p[1], p[2]])).collect();
        Glance { w: w.div_ceil(STEP), gap: STEP as f64 / dense, at }
    }

    /// The points that differ, but for those in `except` (x, y, w, h).
    fn differ<'a>(&'a self, old: &'a Glance, except: &'a [[f64; 4]]) -> impl Iterator<Item = (f64, f64)> + 'a {
        let same = self.at.len() == old.at.len();
        let all = self.at.iter().zip(&old.at).enumerate().filter(move |(_, (a, b))| same && (0..3).any(|c| a[c].abs_diff(b[c]) > 8));
        all.map(|(i, _)| ((i % self.w) as f64 * self.gap, (i / self.w) as f64 * self.gap)).filter(|(x, y)| !except.iter().any(|r| *x >= r[0] && *x < r[0] + r[2] && *y >= r[1] && *y < r[1] + r[3]))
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

/// Returns once the screen is different from `before` and has stayed as it is for a moment. Only the caller knows how long that is worth waiting for.
pub async fn rest(f: &Frames, dense: f64, before: &Glance, except: impl Fn() -> Vec<[f64; 4]>) {
    let (mut px, mut seq) = (vec![], f.seq.clone());
    let (mut last, mut since) = (before.clone(), Instant::now());
    loop {
        seq.mark_unchanged();
        let now = Glance::take(f, dense, &mut px);
        let ours = except();
        // A cursor that blinks or a clock that ticks is not movement.
        if now.moved(&last, &ours) > 0.0004 {
            (last, since) = (now.clone(), Instant::now());
        }
        let far = now.moved(before, &ours);
        // A new view is what was waited for. Something small may only be the button that was pressed.
        let quiet = if far > 0.02 { 180 } else { 600 };
        if far > 0.0004 && since.elapsed() >= Duration::from_millis(quiet) {
            return;
        }
        let _ = tokio::time::timeout(Duration::from_millis(60), seq.changed()).await;
        // Not more often than the eye would.
        tokio::time::sleep(Duration::from_millis(12)).await;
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
    }
}
