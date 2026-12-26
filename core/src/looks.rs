//! Finds a thing again by its looks: cut out of one frame, looked for in the next ones.

/// So many places of a thing are compared.
const SPOTS: usize = 64;
/// The first of these are the ones rarest on the screen; where half of them are wrong the rest needn't be looked at.
const GATE: usize = 8;
/// How far a colour may be off.
const OFF: u8 = 36;

/// A frame, or part of it: BGRx, `w` pixels to a row.
#[derive(Clone, Copy)]
pub struct Px<'a> {
    pub px: &'a [u8],
    pub w: usize,
    pub h: usize,
}

impl Px<'_> {
    fn at(&self, x: usize, y: usize) -> [u8; 3] {
        let i = (y * self.w + x) * 4;
        [self.px[i], self.px[i + 1], self.px[i + 2]]
    }
}

fn near(a: [u8; 3], b: [u8; 3]) -> bool {
    a[0].abs_diff(b[0]) <= OFF && a[1].abs_diff(b[1]) <= OFF && a[2].abs_diff(b[2]) <= OFF
}

pub struct Thing {
    pub w: usize,
    pub h: usize,
    /// Places in it and what is there, those first whose like is rarest elsewhere.
    spots: Vec<Spot>,
    /// More of them, its edges too, for finding its place to the pixel.
    fine: Vec<Spot>,
}

type Spot = (usize, usize, [u8; 3]);

/// Where it is, and how much of it is as it was, in percent.
pub type Found = (usize, usize, i32);

impl Thing {
    /// None if it is all of one colour with what is around it, so that it would be found everywhere.
    pub fn cut(f: Px, [x, y, w, h]: [usize; 4]) -> Option<Thing> {
        if w < 4 || h < 4 || x + w > f.w || y + h > f.h {
            return None;
        }
        let bin = |c: [u8; 3]| (c[0] as usize >> 4) << 8 | (c[1] as usize >> 4) << 4 | c[2] as usize >> 4;
        let mut many = vec![0u32; 4096];
        (0..f.h).step_by(5).for_each(|v| (0..f.w).step_by(5).for_each(|u| many[bin(f.at(u, v))] += 1));
        // Even places tell more than edges: they are right also a pixel beside. Finely enough for the thinnest thing.
        let step = (((w * h) as f64 / (SPOTS * 6) as f64).sqrt() as usize).max(1);
        let mut all = vec![];
        for v in (1..h - 1).step_by(step) {
            for u in (1..w - 1).step_by(step) {
                let c = f.at(x + u, y + v);
                let even = [(x + u - 1, y + v), (x + u + 1, y + v), (x + u, y + v - 1), (x + u, y + v + 1)].into_iter().filter(|p| near(f.at(p.0, p.1), c)).count();
                all.push((many[bin(c)], 4 - even, u, v, c));
            }
        }
        let rare = all.iter().map(|a| a.0).min()?;
        let common = many.iter().max().copied().unwrap_or(0);
        if rare == common {
            return None;
        }
        let fine = all.iter().map(|a| (a.2, a.3, a.4)).collect();
        all.sort_by_key(|a| (a.1 > 1, a.0));
        // Half of them the rarest, spread over it, the rest from everywhere, so that its shape counts too.
        let half = all.len().min(SPOTS / 2 * 3);
        let mut spots: Vec<_> = (0..SPOTS / 2).filter_map(|i| all[..half].get(i * half / (SPOTS / 2))).collect();
        spots.dedup_by_key(|a| (a.2, a.3));
        spots.extend((0..SPOTS / 2).filter_map(|i| all[half..].get(i * (all.len() - half) / (SPOTS / 2))));
        spots.dedup_by_key(|a| (a.2, a.3));
        Some(Thing { w, h, spots: spots.into_iter().map(|a| (a.2, a.3, a.4)).collect(), fine })
    }

    fn like(&self, f: Px, x: usize, y: usize, least: usize) -> Option<usize> {
        let may = self.spots.len() - least;
        let mut bad = 0;
        for s in &self.spots {
            if !near(f.at(x + s.0, y + s.1), s.2) {
                bad += 1;
                if bad > may {
                    return None;
                }
            }
        }
        Some(self.spots.len() - bad)
    }

    /// How far it is from being just here; what is hidden or was the ground behind it counts no more than a little.
    fn off(&self, f: Px, x: usize, y: usize) -> u32 {
        let all = self.fine.iter().map(|s| (f.at(x + s.0, y + s.1), s.2));
        all.map(|(a, b)| (0..3).map(|c| a[c].abs_diff(b[c]) as u32).sum::<u32>().min(OFF as u32 * 3)).sum()
    }

    /// All of them in a part of the frame, the likest first. `least`: so much of it has to be as it was, in percent.
    pub fn all(&self, f: Px, [x, y, w, h]: [usize; 4], least: i32) -> Vec<Found> {
        let least = (self.spots.len() * least.clamp(1, 100) as usize).div_ceil(100);
        let (right, low) = ((x + w).min(f.w), (y + h).min(f.h));
        let mut got: Vec<(usize, usize, usize)> = vec![];
        if x + self.w > right || y + self.h > low {
            return vec![];
        }
        let (all, gate) = (f.px.as_chunks::<4>().0, &self.spots[..GATE.min(self.spots.len())]);
        let mut wrong = vec![0u8; right - self.w + 1 - x];
        for v in (y..=low - self.h).step_by(2) {
            // A whole row at a time, which the processor does many of at once.
            wrong.fill(0);
            for (n, (sx, sy, c)) in gate.iter().enumerate() {
                // Nowhere in this row is even one of the rarest right.
                if n == GATE / 2 && wrong.iter().min().is_some_and(|m| *m as usize == n) {
                    break;
                }
                let row = &all[(v + sy) * f.w + x + sx..][..wrong.len()];
                for (n, p) in wrong.iter_mut().zip(row) {
                    let off = p[0].abs_diff(c[0]).max(p[1].abs_diff(c[1])).max(p[2].abs_diff(c[2]));
                    *n += (off > OFF) as u8;
                }
            }
            for (i, _) in wrong.iter().enumerate().filter(|(_, n)| (**n as usize) * 2 < gate.len()) {
                if let Some(n) = self.like(f, x + i, v, least) {
                    got.push((n, x + i, v));
                }
            }
        }
        got.sort_by_key(|g| std::cmp::Reverse(g.0));
        let mut out: Vec<Found> = vec![];
        for (n, u, v) in got {
            if out.len() < 64 && !out.iter().any(|o| o.0.abs_diff(u) < self.w / 2 + 1 && o.1.abs_diff(v) < self.h / 2 + 1) {
                // To the pixel.
                let around = (v.max(y + 2) - 2..=(v + 2).min(low - self.h)).flat_map(|b| (u.max(x + 2) - 2..=(u + 2).min(right - self.w)).map(move |a| (a, b)));
                let (u, v) = around.min_by_key(|p| self.off(f, p.0, p.1)).unwrap_or((u, v));
                out.push((u, v, (n * 100 / self.spots.len()) as i32));
            }
        }
        out
    }
}

/// How far what is different in this part of two frames has gone from the one to the other; None if it only looks different.
fn shift(a: Px, b: Px, [x, y, w, h]: [usize; 4]) -> Option<(i32, i32)> {
    const FAR: i32 = 120;
    // The ground, if it is of one colour: it looks the same wherever one looks.
    let rim: Vec<[u8; 3]> = (x..x + w).step_by(3).flat_map(|u| [(u, y), (u, y + h - 1)]).chain((y..y + h).step_by(3).flat_map(|v| [(x, v), (x + w - 1, v)])).map(|(u, v)| a.at(u, v)).collect();
    let ground = rim.iter().map(|c| (rim.iter().filter(|o| near(**o, *c)).count(), *c)).max_by_key(|g| g.0).filter(|g| g.0 * 10 > rim.len() * 7).map(|g| g.1);
    let step = (((w * h) as f64 / 6000.0).sqrt() as usize).max(1);
    let (mut was, mut is) = (vec![], vec![]);
    for v in (y..y + h).step_by(step) {
        for u in (x..x + w).step_by(step) {
            let (c, d) = (a.at(u, v), b.at(u, v));
            if near(c, d) {
                continue;
            }
            for (all, c) in [(&mut was, c), (&mut is, d)] {
                if ground.is_none_or(|g| !near(c, g)) {
                    all.push((u as i32, v as i32, c));
                }
            }
        }
    }
    if was.len() < 24 {
        return None;
    }
    let some: Vec<_> = (0..96.min(was.len())).map(|i| was[(i * 7919) % was.len()]).collect();
    let right = |s: &(i32, i32, [u8; 3]), (dx, dy): (i32, i32)| {
        let (u, v) = (s.0 + dx, s.1 + dy);
        u >= 0 && v >= 0 && u < b.w as i32 && v < b.h as i32 && near(s.2, b.at(u as usize, v as usize))
    };
    // Of two colours half fits anywhere: it has to be a good deal more than that. And on a ground of many colours half of what is different is ground
    // that was hidden or is now, and that went nowhere.
    let chance = (0..64).map(|i| (i * 37 % 241 - FAR, i * 89 % 241 - FAR)).map(|d| some.iter().filter(|s| right(s, d)).count()).sum::<usize>() as f64 / 64.0 / some.len() as f64;
    let least = chance + (1.0 - chance) * if ground.is_some() { 0.7 } else { 0.4 };
    let like = |dx: i32, dy: i32| {
        let (first, rest) = some.split_at(16);
        let n = first.iter().filter(|s| right(s, (dx, dy))).count();
        if (n as f64) < 16.0 * least * 0.6 {
            return None;
        }
        let n = n + rest.iter().filter(|s| right(s, (dx, dy))).count();
        (n as f64 >= least * some.len() as f64).then_some(n)
    };
    let mut all: Vec<_> = (-FAR..=FAR).flat_map(|dy| (-FAR..=FAR).map(move |dx| (dx, dy))).filter_map(|(dx, dy)| like(dx, dy).map(|n| (n, -(dx * dx + dy * dy), dx, dy))).collect();
    // To the pixel: those that fit about as well are compared in all of it, and backwards too.
    all.sort_unstable_by(|a, b| b.cmp(a));
    all.truncate(150);
    let at = |f: Px, u: i32, v: i32| (u >= 0 && v >= 0 && u < f.w as i32 && v < f.h as i32).then(|| f.at(u as usize, v as usize));
    let gap = |p: Option<[u8; 3]>, q: Option<[u8; 3]>| p.zip(q).map_or(90, |(p, q)| (0..3).map(|c| p[c].abs_diff(q[c]) as u32).sum::<u32>().min(90));
    let off = |dx: i32, dy: i32| was.iter().map(|s| gap(Some(s.2), at(b, s.0 + dx, s.1 + dy))).chain(is.iter().map(|s| gap(Some(s.2), at(a, s.0 - dx, s.1 - dy)))).sum::<u32>();
    let (_, _, dx, dy) = all.into_iter().map(|g| (off(g.2, g.3), -g.1, g.2, g.3)).min()?;
    // A pixel or two fits also where something only changes a little.
    (dx.abs().max(dy.abs()) >= 3).then_some((dx, dy))
}

/// Something that moves: its box in pixels, and how far it goes in a second, if it goes anywhere.
pub type Mover = ([usize; 4], Option<(f64, f64)>);

/// What is different between two frames `secs` apart.
pub fn moving(a: Px, b: Px, secs: f64) -> Vec<Mover> {
    const CELL: usize = 8;
    if (a.w, a.h) != (b.w, b.h) || secs <= 0.0 {
        return vec![];
    }
    let (cw, ch) = (a.w / CELL, a.h / CELL);
    let mut other: Vec<bool> = (0..cw * ch).map(|i| [(1, 1), (5, 1), (3, 3), (1, 5), (5, 5)].iter().any(|(x, y)| !near(a.at(i % cw * CELL + x, i / cw * CELL + y), b.at(i % cw * CELL + x, i / cw * CELL + y)))).collect();
    let mut boxes = vec![];
    for i in 0..other.len() {
        if !std::mem::take(&mut other[i]) {
            continue;
        }
        let (mut todo, mut n, mut q) = (vec![i], 0, [i % cw, i / cw, i % cw, i / cw]);
        while let Some(j) = todo.pop() {
            let (x, y) = (j % cw, j / cw);
            (n, q) = (n + 1, [q[0].min(x), q[1].min(y), q[2].max(x), q[3].max(y)]);
            // What is a little apart belongs together too: where a small thing was and where it is now.
            for v in y.saturating_sub(3)..=(y + 3).min(ch - 1) {
                for u in x.saturating_sub(3)..=(x + 3).min(cw - 1) {
                    if std::mem::take(&mut other[v * cw + u]) {
                        todo.push(v * cw + u);
                    }
                }
            }
        }
        boxes.push((n, [q[0] * CELL, q[1] * CELL, (q[2] + 1 - q[0]) * CELL, (q[3] + 1 - q[1]) * CELL]));
    }
    boxes.sort_by_key(|b| std::cmp::Reverse(b.0));
    boxes.truncate(5);
    boxes.into_iter().map(|(_, q)| (q, shift(a, b, q).map(|d| (d.0 as f64 / secs, d.1 as f64 / secs)))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A screen with letters and lines, and a figure of three colours at each of `at`.
    fn screen(w: usize, h: usize, at: &[(usize, usize)], shift: u8) -> Vec<u8> {
        let mut px = vec![0u8; w * h * 4];
        let mut put = |x: usize, y: usize, c: [u8; 3]| px[(y * w + x) * 4..][..3].copy_from_slice(&c.map(|c| c.saturating_add(shift)));
        for y in 0..h {
            for x in 0..w {
                put(x, y, if (x * x * 7 + y * y * 13 + x * y * 5) % 97 < 9 { [40, 40, 40] } else if y % 60 < 3 { [200, 120, 30] } else { [220, 225, 230] });
            }
        }
        for &(l, t) in at {
            for y in 0..40 {
                for x in 0..32 {
                    let (dx, dy) = (x as i32 - 16, y as i32 - 12);
                    if dx * dx + dy * dy < 140 { put(l + x, t + y, [30, 60, 210]) } else if y > 22 && (8..24).contains(&x) { put(l + x, t + y, [180, 40, 40]) }
                }
            }
        }
        px
    }

    #[test]
    fn a_thing_is_found_again_where_it_went() {
        let (w, h) = (1920, 1080);
        let was = screen(w, h, &[(300, 400)], 0);
        let t = Thing::cut(Px { px: &was, w, h }, [300, 400, 32, 40]).unwrap();
        for at in [(301, 400), (1403, 777), (0, 5), (1888, 1040)] {
            let is = screen(w, h, &[at], 12);
            let spent = || std::fs::read_to_string("/proc/thread-self/schedstat").unwrap().split(' ').next().unwrap().parse::<f64>().unwrap() / 1e6;
            let t0 = spent();
            let got = t.all(Px { px: &is, w, h }, [0, 0, w, h], 65);
            eprintln!("whole screen: {:.1} ms of the processor, {got:?}", spent() - t0);
            assert_eq!(got.len(), 1);
            assert!(got[0].0.abs_diff(at.0) <= 1 && got[0].1.abs_diff(at.1) <= 1, "{at:?} {got:?}");
        }
        let two = screen(w, h, &[(100, 100), (900, 500)], 0);
        assert_eq!(t.all(Px { px: &two, w, h }, [0, 0, w, h], 65).len(), 2);
        assert_eq!(t.all(Px { px: &two, w, h }, [800, 400, 300, 300], 65).len(), 1);
        assert!(t.all(Px { px: &screen(w, h, &[], 0), w, h }, [0, 0, w, h], 65).is_empty());
        let is = screen(w, h, &[(120, 100), (900, 488)], 0);
        let mut got = moving(Px { px: &two, w, h }, Px { px: &is, w, h }, 0.1);
        got.sort_by_key(|g| g.0[0]);
        assert!(matches!(got[..], [(_, Some((200.0, 0.0))), (_, Some((0.0, -120.0)))]), "{got:?}");
        // On a ground of many colours, too, and what only turns into something else goes nowhere.
        let ground = |at: (usize, usize), word: u8| {
            let mut px: Vec<u8> = (0..w * h).flat_map(|i| { let n = (i % w / 23 * 7 + i / w / 17 * 5) % 6; [[30, 40, 200, 0], [190, 120, 30, 0], [20, 200, 230, 0], [90, 170, 40, 0], [170, 60, 140, 0], [240, 240, 235, 0]][n] }).collect();
            (0..44).for_each(|y| (0..40).for_each(|x| px[((at.1 + y) * w + at.0 + x) * 4..][..3].copy_from_slice(&[(x * 6) as u8, (y * 5) as u8, 128])));
            (0..14).for_each(|y| (0..60).for_each(|x| px[((900 + y) * w + 1500 + x) * 4..][..3].fill(if (x * x * word as usize + y * y * 7 + x * y * 3) % 23 < 8 { 0 } else { 250 })));
            px
        };
        let (is, then) = (ground((500, 300), 3), ground((531, 288), 8));
        let spent = std::time::Instant::now();
        let mut got = moving(Px { px: &is, w, h }, Px { px: &then, w, h }, 0.1);
        eprintln!("what moves: {:.1} ms, {got:?}", spent.elapsed().as_secs_f64() * 1e3);
        got.sort_by_key(|g| g.0[0]);
        assert!(matches!(got[..], [(_, Some((310.0, -120.0))), (_, None)]), "{got:?}");
        // Nothing but the ground can't be told from the rest of it.
        let flat = vec![9u8; w * h * 4];
        assert!(Thing::cut(Px { px: &flat, w, h }, [10, 10, 40, 40]).is_none());
    }
}
