//! Where on the screen there is room to write: on nothing that is there, near what the agent just did or where it wants it.

/// The screen in squares of this many pixels.
const CELL: f64 = 16.0;
const TOP: usize = 3; // GNOME's bar
/// How much lighter or darker, in any colour, one pixel of a square is than another when there is something in it.
const DETAIL: u8 = 12;
/// How many squares around a text its shadow may tint.
const SHADE: usize = 3;

/// What is where, from one frame.
pub struct Map {
    cw: usize,
    ch: usize,
    /// How much there is in each square to be covered: 1 for anything in a window, little for a picture behind the windows. And how light it is.
    cells: Vec<(f32, f32)>,
}

pub struct Spot {
    /// Left, top, width and height of the room taken, in screen pixels.
    pub at: [f64; 4],
    /// Nothing at all behind the text, so it needs no bubble.
    pub plain: bool,
    pub dark: bool,
    /// It covers nothing.
    pub free: bool,
}

/// Where a text would best be, if there is room.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wish {
    /// Not far from the work.
    Near(f64, f64),
    /// Right beside this.
    Beside([f64; 4]),
    /// Beginning here.
    At(f64, f64),
    Within([f64; 4]),
    /// As far to this side of the screen as there is room, from 0 (left, top) to 1 (right, bottom).
    Side { x: f64, y: f64, screen: (f64, f64) },
}

impl Wish {
    /// How far off a text at `r` would be.
    fn off(&self, r: [f64; 4]) -> f64 {
        let gap = |b: [f64; 4]| (b[0] - r[0] - r[2]).max(r[0] - b[0] - b[2]).max(0.0).hypot((b[1] - r[1] - r[3]).max(r[1] - b[1] - b[3]).max(0.0));
        match *self {
            Wish::Near(x, y) => 1.1 * gap([x, y, 0.0, 0.0]),
            Wish::Beside(b) => 6.0 * gap(b),
            Wish::At(x, y) => 6.0 * (r[0] - x).hypot(r[1] - y),
            Wish::Within(b) => 6.0 * (b[0] - r[0]).max(r[0] + r[2] - b[0] - b[2]).max(0.0).hypot((b[1] - r[1]).max(r[1] + r[3] - b[1] - b[3]).max(0.0)),
            Wish::Side { x, y, screen: (w, h) } => 6.0 * (r[0] + x * r[2] - x * w).hypot(r[1] + y * r[3] - y * h),
        }
    }

    /// `top right` and the like, on a screen of this size.
    pub fn words(t: &str, w: f64, h: f64) -> Option<Wish> {
        let t = t.to_lowercase().replace('-', " ");
        let known = ["top", "upper", "bottom", "lower", "left", "right", "center", "centre", "middle", "corner", "side", "the", "of", "screen"];
        if t.trim().is_empty() || !t.split_whitespace().all(|x| known.contains(&x)) {
            return None;
        }
        let has = |a: &str, b: &str| t.contains(a) || t.contains(b);
        let side = |low: bool, high: bool| if low { 0.0 } else if high { 1.0 } else { 0.5 };
        Some(Wish::Side { x: side(t.contains("left"), t.contains("right")), y: side(has("top", "upper"), has("bottom", "lower")), screen: (w, h) })
    }
}

impl Map {
    /// `px` is a BGRx frame of a screen `wide` pixels wide by its own count. With `windows`, what is outside all of them is only the desktop's picture.
    pub fn read(px: &[u8], w: usize, h: usize, wide: f64, windows: Option<&[[f64; 4]]>) -> Option<Map> {
        let side = ((CELL * w as f64 / wide.max(1.0)).round() as usize).max(4);
        let (cw, ch) = (w / side, h / side);
        if px.len() < w * h * 4 || cw < 8 || ch < 8 {
            return None;
        }
        let mut cells = Vec::with_capacity(cw * ch);
        for cy in 0..ch {
            for cx in 0..cw {
                let (mut lo, mut hi, mut sum) = ([255u8; 3], [0u8; 3], [0u32; 3]);
                for y in cy * side..(cy + 1) * side {
                    for p in px[(y * w + cx * side) * 4..][..side * 4].as_chunks::<4>().0 {
                        for k in 0..3 {
                            lo[k] = lo[k].min(p[k]);
                            hi[k] = hi[k].max(p[k]);
                            sum[k] += p[k] as u32;
                        }
                    }
                }
                let light = (sum[0] * 29 + sum[1] * 150 + sum[2] * 77) as f32 / (256 * side * side) as f32;
                let (x, y) = ((cx as f64 + 0.5) * CELL, (cy as f64 + 0.5) * CELL);
                let behind = windows.is_some_and(|all| !all.iter().any(|r| x > r[0] && x < r[0] + r[2] && y > r[1] && y < r[1] + r[3]));
                let taken = (0..3).any(|k| hi[k] - lo[k] > DETAIL);
                cells.push((if !taken { 0.0 } else if behind { 0.05 } else { 1.0 }, light));
            }
        }
        Some(Map { cw, ch, cells })
    }

    /// The squares `r` touches, and `more` around them: left, top, right, bottom.
    fn squares(&self, r: [f64; 4], more: usize) -> [usize; 4] {
        let n = |v: f64, most: usize| (v.max(0.0) as usize).min(most);
        [
            n(r[0] / CELL, self.cw).saturating_sub(more),
            n(r[1] / CELL, self.ch).saturating_sub(more),
            (n(((r[0] + r[2]) / CELL).ceil(), self.cw) + more).min(self.cw),
            (n(((r[1] + r[3]) / CELL).ceil(), self.ch) + more).min(self.ch),
        ]
    }

    /// Whether what is around `r` is no longer what it was in `old`. What is right at it may be our own shadow or cursor.
    pub fn changed(&self, old: &Map, r: [f64; 4]) -> bool {
        if (self.cw, self.ch) != (old.cw, old.ch) {
            return true;
        }
        let (a, b) = (self.squares(r, SHADE), self.squares(r, SHADE + 2));
        let (mut all, mut new) = (0, 0);
        for y in b[1]..b[3] {
            for x in b[0]..b[2] {
                if x < a[0] || x >= a[2] || y < a[1] || y >= a[3] {
                    let (now, was) = (self.cells[y * self.cw + x], old.cells[y * self.cw + x]);
                    all += 1;
                    new += (now.0 > was.0 || (now.1 - was.1).abs() > 40.0) as usize;
                }
            }
        }
        new * 5 > all
    }

    /// Our own text stands at `r` in this frame: what is under it is known from before, unless the screen has moved on since.
    pub fn under(&mut self, old: &Map, r: [f64; 4]) {
        if self.changed(old, r) {
            return;
        }
        let a = self.squares(r, SHADE);
        for y in a[1]..a[3] {
            self.cells[y * self.cw + a[0]..y * self.cw + a[2]].copy_from_slice(&old.cells[y * self.cw + a[0]..y * self.cw + a[2]]);
        }
    }

    /// The best place for a text that may take any of these `shapes`, the first being the nicest. It covers something only when nothing else is left,
    /// and then as little as it can.
    pub fn spot(&self, shapes: &[(f64, f64)], wish: Wish, avoid: &[[f64; 4]]) -> Option<Spot> {
        let (cw, ch) = (self.cw, self.ch);
        // Running totals: what there is to cover, how light it is, and the square of that.
        let mut sum = vec![[0f64; 3]; (cw + 1) * (ch + 1)];
        let at = |x: usize, y: usize| y * (cw + 1) + x;
        for y in 0..ch {
            for x in 0..cw {
                let (taken, light) = self.cells[y * cw + x];
                for (k, v) in [taken as f64, light as f64, (light * light) as f64].into_iter().enumerate() {
                    sum[at(x + 1, y + 1)][k] = v + sum[at(x, y + 1)][k] + sum[at(x + 1, y)][k] - sum[at(x, y)][k];
                }
            }
        }
        let total = |x: usize, y: usize, x2: usize, y2: usize, k: usize| sum[at(x2, y2)][k] - sum[at(x, y2)][k] - sum[at(x2, y)][k] + sum[at(x, y)][k];
        let diag = (cw as f64 * CELL).hypot(ch as f64 * CELL);
        let usual = shapes.first().map_or(1.0, |s| s.0 * s.1 / CELL / CELL).max(1.0);
        let mut best: Option<(f64, Spot)> = None;
        for (i, &(w, h)) in shapes.iter().enumerate() {
            let (nw, nh) = ((w / CELL).ceil() as usize, (h / CELL).ceil() as usize);
            if cw < nw + 2 || ch < nh + TOP {
                continue;
            }
            let n = (nw * nh) as f64;
            for y in TOP..=ch - nh {
                for x in 1..cw - nw {
                    let r = [x as f64 * CELL, y as f64 * CELL, w, h];
                    if avoid.iter().any(|a| r[0] < a[0] + a[2] + 12.0 && r[0] + w > a[0] - 12.0 && r[1] < a[1] + a[3] + 12.0 && r[1] + h > a[1] - 12.0) {
                        continue;
                    }
                    let over = total(x, y, x + nw, y + nh, 0);
                    let free = over < 0.01;
                    let mut cost = wish.off(r) / diag + i as f64 * 0.03 + if free { 0.0 } else { 10.0 + 40.0 * over / usual };
                    if best.as_ref().is_some_and(|b| cost >= b.0) {
                        continue;
                    }
                    let light = total(x, y, x + nw, y + nh, 1) / n;
                    let spread = (total(x, y, x + nw, y + nh, 2) / n - light * light).max(0.0).sqrt();
                    // Mid tones carry neither black nor white text well.
                    let plain = free && spread < 7.0 && !(95.0..165.0).contains(&light);
                    // Touching what is next to it is harder to read.
                    let tight = total(x - 1, y - 1, (x + nw + 1).min(cw), (y + nh + 1).min(ch), 0) - over > 0.5;
                    cost += spread / 250.0 + if plain { 0.0 } else { 0.25 } + if tight { 0.06 } else { 0.0 };
                    if best.as_ref().is_none_or(|b| cost < b.0) {
                        best = Some((cost, Spot { at: r, plain, dark: light < 130.0, free }));
                    }
                }
            }
        }
        best.map(|b| b.1)
    }

    /// The largest free areas, none overlapping, largest first: each with whether it is dark.
    pub fn rooms(&self, avoid: &[[f64; 4]], most: usize) -> Vec<([f64; 4], bool)> {
        let mut open: Vec<bool> = self.cells.iter().map(|c| c.0 < 0.01).collect();
        open[..TOP * self.cw].fill(false);
        for a in avoid {
            let b = self.squares(*a, 1);
            for y in b[1]..b[3] {
                open[y * self.cw + b[0]..y * self.cw + b[2]].fill(false);
            }
        }
        let mut out = vec![];
        while out.len() < most {
            // Of every square, how many open ones there are up from it; then the largest block under that skyline, row by row.
            let (mut high, mut best) = (vec![0usize; self.cw], (0, [0usize; 4]));
            for y in 0..self.ch {
                for (x, h) in high.iter_mut().enumerate() {
                    *h = if open[y * self.cw + x] { *h + 1 } else { 0 };
                }
                for x in 0..self.cw {
                    let mut low = usize::MAX;
                    for (x2, h) in high.iter().enumerate().skip(x) {
                        low = low.min(*h);
                        if low == 0 {
                            break;
                        }
                        // Too small to write in.
                        if low >= 3 && x2 - x >= 7 && low * (x2 - x + 1) > best.0 {
                            best = (low * (x2 - x + 1), [x, y + 1 - low, x2 - x + 1, low]);
                        }
                    }
                }
            }
            let (n, [x, y, w, h]) = best;
            if n == 0 {
                break;
            }
            let mut light = 0.0;
            for j in y..y + h {
                open[j * self.cw + x..j * self.cw + x + w].fill(false);
                light += self.cells[j * self.cw + x..][..w].iter().map(|c| c.1).sum::<f32>();
            }
            out.push(([x, y, w, h].map(|v| v as f64 * CELL), light / (n as f32) < 130.0));
        }
        out
    }
}

/// How wide a letter is, next to its size.
const LETTER: f64 = 0.54;
/// The margins of a note, with room for the dot that writes.
const SIDES: f64 = 46.0;

/// How many lines a text takes with `room` letters to a line, the letters in its longest line and in its longest word, and the gaps between its parts.
fn wrap(text: &str, room: usize) -> (usize, usize, usize, usize) {
    let (mut lines, mut widest, mut word, mut gaps, mut empty) = (0, 0, 0, 0, false);
    for line in text.lines().map(str::trim) {
        if line.is_empty() {
            empty = lines > 0;
            continue;
        }
        gaps += std::mem::take(&mut empty) as usize;
        // A list is set in.
        let set = if line.starts_with(['-', '*', '•', '1', '2', '3', '4', '5', '6', '7', '8', '9']) { 3 } else { 0 };
        let mut at = set;
        lines += 1;
        for w in line.split_whitespace() {
            let n = w.chars().map(|c| if c as u32 >= 0x1100 { 2 } else { 1 }).sum::<usize>();
            word = word.max(n + set);
            if at > set && at + n > room {
                lines += 1;
                at = set;
            }
            // One longer than the line is broken.
            lines += (at + n).saturating_sub(1) / room.max(1);
            at += n + 1;
            widest = widest.max((at - 1).min(room));
        }
    }
    (lines, widest, word, gaps)
}

/// Text as it is shown: a link is only its words.
fn shown(text: &str) -> String {
    let (mut out, mut rest) = (String::new(), text);
    while let Some((a, b, c)) = rest.find("](").and_then(|m| Some((rest[..m].rfind('[')?, m, m + rest[m..].find(')')?))) {
        out += &rest[..a];
        out += &rest[a + 1..b];
        rest = &rest[c + 1..];
    }
    (out + rest).replace("**", "").replace('`', "")
}

fn letters(px: Option<f64>) -> f64 {
    px.unwrap_or(15.0).clamp(12.0, 96.0)
}

/// How high `text` gets in a note this wide, in letters of `px` pixels (15 is the usual).
pub fn height(text: &str, px: Option<f64>, width: f64) -> f64 {
    let size = letters(px);
    let (lines, _, _, gaps) = wrap(&shown(text), ((width - SIDES) / (size * LETTER)) as usize);
    24.0 + size * (1.45 * lines as f64 + 0.5 * gaps as f64)
}

/// The shapes `text` can be written in, wide and low to narrow and high, the usual one first.
pub fn shapes(text: &str, px: Option<f64>) -> Vec<(f64, f64)> {
    let (size, text) = (letters(px), shown(text));
    let usual = 440.0 * (size / 15.0).clamp(1.0, 2.4);
    let mut all: Vec<(f64, f64)> = vec![];
    for k in [1.0, 0.75, 1.4, 0.55, 2.0, 0.4, 3.0] {
        let room = ((usual * k - SIDES) / (size * LETTER)) as usize;
        let (_, widest, word, _) = wrap(&text, room);
        if word > room && !all.is_empty() {
            continue;
        }
        let w = (widest as f64 * size * LETTER + SIDES).ceil().max(64.0);
        if !all.iter().any(|a| a.0 == w) {
            all.push((w, height(&text, px, w + 0.5)));
        }
    }
    all
}

/// `text` as long as it may well become while it is still being written.
pub fn longer(text: &str) -> String {
    let n = text.chars().count();
    text.to_string() + &" words".repeat((n * 8 / 5).max(120).saturating_sub(n) / 6)
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 1280;
    const H: usize = 800;

    fn paint(p: &mut [u8], r: [usize; 4], f: impl Fn(usize, usize) -> u8) {
        for y in r[1]..r[1] + r[3] {
            for x in r[0]..r[0] + r[2] {
                p[(y * W + x) * 4..][..3].fill(f(x, y));
            }
        }
    }

    fn text(x: usize, y: usize) -> u8 {
        if (y / 7).is_multiple_of(2) && (x / 3).is_multiple_of(2) { 20 } else { 255 }
    }

    /// White, with "text" on the left half and a photo at the bottom right.
    fn screen() -> Vec<u8> {
        let mut p = vec![255u8; W * H * 4];
        paint(&mut p, [0, 0, W / 2, H], text);
        paint(&mut p, [W * 2 / 3, H * 2 / 3, W / 3, H / 3], |x, y| ((x * 31 + y * 17) % 200) as u8);
        p
    }

    fn map(p: &[u8]) -> Map {
        Map::read(p, W, H, W as f64, None).unwrap()
    }

    const NOTE: [(f64, f64); 1] = [(300.0, 60.0)];

    #[test]
    fn writes_on_the_empty_part_nearest_to_the_work() {
        let s = map(&screen()).spot(&NOTE, Wish::Near(500.0, 300.0), &[]).unwrap();
        assert!(s.free && s.plain && !s.dark && s.at[0] >= 640.0 && s.at[0] < 700.0 && (200.0..360.0).contains(&s.at[1]), "{:?}", s.at);
    }

    #[test]
    fn keeps_off_our_own_windows_and_knows_dark_from_light() {
        let ours = [600.0, 0.0, 680.0, 400.0];
        let s = map(&screen()).spot(&NOTE, Wish::Near(900.0, 200.0), &[ours]).unwrap();
        assert!(s.free && s.at[1] >= 412.0, "{:?}", s.at);
        let s = map(&vec![18u8; W * H * 4]).spot(&NOTE, Wish::Near(900.0, 200.0), &[]).unwrap();
        assert!(s.plain && s.dark);
        assert!(Map::read(&[0; 16], 2, 2, 2.0, None).is_none());
    }

    #[test]
    fn takes_another_shape_rather_than_cover_anything() {
        // Text all over but for a narrow column on the right.
        let mut p = vec![255u8; W * H * 4];
        paint(&mut p, [0, 0, 1000, H], text);
        let said = "The meeting moved to Thursday at ten, and Ama asked whether you could bring the slides from last week along with you.";
        let all = shapes(said, None);
        let s = map(&p).spot(&all, Wish::Near(300.0, 300.0), &[]).unwrap();
        assert!(all[0].0 > 280.0 && s.free && s.at[0] >= 1000.0 && s.at[0] + s.at[2] <= 1280.0, "{:?} {all:?}", s.at);
        // Or a low strip.
        let mut p = vec![255u8; W * H * 4];
        paint(&mut p, [0, 0, W, 720], text);
        let s = map(&p).spot(&all, Wish::Near(300.0, 300.0), &[]).unwrap();
        assert!(s.free && s.at[1] >= 720.0 && s.at[1] + s.at[3] <= 800.0, "{:?} {all:?}", s.at);
    }

    #[test]
    fn a_thin_line_or_a_colour_as_light_as_the_rest_is_something_too() {
        let mut p = vec![255u8; W * H * 4];
        for y in (1..H).step_by(16) {
            paint(&mut p, [0, y, 900, 1], |_, _| 225);
        }
        assert!(map(&p).spot(&NOTE, Wish::Near(100.0, 300.0), &[]).unwrap().at[0] >= 896.0);
        let mut p = vec![120u8; W * H * 4];
        for i in (0..W * H).filter(|i| i % W < 900 && i % 3 == 0) {
            // Blue up and green down leave the lightness as it was.
            p[i * 4] = 220;
            p[i * 4 + 1] = 101;
        }
        assert!(map(&p).spot(&NOTE, Wish::Near(100.0, 300.0), &[]).unwrap().at[0] >= 896.0);
    }

    #[test]
    fn on_a_full_screen_covers_the_least_and_the_desktops_picture_before_a_window() {
        let mut p = vec![255u8; W * H * 4];
        paint(&mut p, [0, 0, W, H], text);
        paint(&mut p, [800, 500, 200, 60], |_, _| 255);
        let s = map(&p).spot(&NOTE, Wish::Near(100.0, 100.0), &[]).unwrap();
        assert!(!s.free && !s.plain && s.at[0] < 1000.0 && s.at[0] + 300.0 > 800.0 && (480.0..540.0).contains(&s.at[1]), "{:?}", s.at);
        let m = Map::read(&p, W, H, W as f64, Some(&[[0.0, 0.0, 700.0, 800.0]])).unwrap();
        assert!(m.spot(&NOTE, Wish::Near(100.0, 100.0), &[]).unwrap().at[0] >= 700.0);
    }

    #[test]
    fn goes_where_it_is_wanted_or_as_near_as_there_is_room() {
        let m = map(&screen());
        let at = |w: Wish| m.spot(&NOTE, w, &[]).unwrap();
        assert_eq!(at(Wish::At(800.0, 320.0)).at[..2], [800.0, 320.0]);
        let s = at(Wish::At(200.0, 320.0));
        assert!(s.free && s.at[0] < 680.0 && s.at[1] == 320.0, "{:?}", s.at);
        let s = at(Wish::words("Top right", 1280.0, 800.0).unwrap());
        assert!(s.free && s.at[0] + 300.0 > 1240.0 && s.at[1] < 80.0, "{:?}", s.at);
        let s = at(Wish::Within([700.0, 100.0, 400.0, 200.0]));
        assert!(s.free && s.at[0] >= 696.0 && s.at[0] <= 804.0 && s.at[1] >= 96.0 && s.at[1] <= 244.0, "{:?}", s.at);
        let s = at(Wish::Beside([900.0, 300.0, 100.0, 30.0]));
        assert!(s.at[1] < 360.0 && s.at[1] > 200.0, "{:?}", s.at);
        assert_eq!(Wish::words("Save", 1280.0, 800.0), None);
        assert_eq!(Wish::words("", 1280.0, 800.0), None);
    }

    #[test]
    fn lists_the_free_areas() {
        let rooms = map(&screen()).rooms(&[], 4);
        let (r, dark) = rooms[0];
        assert!(!dark && r[0] >= 640.0 && r[2] > 600.0 && r[3] > 400.0, "{rooms:?}");
        assert!(rooms.iter().all(|(r, _)| r[0] >= 640.0 && !(r[0] + r[2] > 870.0 && r[1] + r[3] > 544.0)), "{rooms:?}");
    }

    #[test]
    fn knows_what_is_under_its_own_text_until_the_screen_moves_on() {
        let (clean, r) = (vec![255u8; W * H * 4], [400.0, 300.0, 300.0, 60.0]);
        let mut p = clean.clone();
        paint(&mut p, [400, 300, 300, 60], text);
        let (old, mut now) = (map(&clean), map(&p));
        assert!(!now.changed(&old, r));
        now.under(&old, r);
        assert!(now.cells.iter().all(|c| c.0 == 0.0));
        paint(&mut p, [0, 200, 900, 300], text);
        let mut now = map(&p);
        assert!(now.changed(&old, r));
        now.under(&old, r);
        assert!(!now.spot(&NOTE, Wish::At(400.0, 304.0), &[]).unwrap().at[1].eq(&304.0));
    }

    #[test]
    fn knows_how_much_room_a_text_takes() {
        assert_eq!(shapes("Done.", None).len(), 1);
        assert!(shapes("Done.", None)[0].0 < 110.0);
        assert_eq!(shown("See [the page](https://a.org/x?y=1) and **that**"), "See the page and that");
        let list = "Three left:\n\n- milk\n- eggs\n- rice";
        assert!(height(list, None, 440.0) > 24.0 + 4.0 * 21.0);
        assert!(height(&"word ".repeat(100), None, 440.0) > 8.0 * 21.0);
        assert!(longer("Hi").len() > 110);
        // The bigger, the more.
        assert!(shapes("The answer is 42", Some(40.0))[0].1 > 60.0);
    }
}
