//! Where on the screen there is room to write: near what the agent just did, over the calmest patch, on nothing of ours.

pub struct Spot {
    /// Left, top and the most width to use, in screen pixels.
    pub at: [f64; 3],
    /// Nothing at all behind the text, so it needs no bubble.
    pub plain: bool,
    pub dark: bool,
}

const CELL: usize = 16;
const TOP: usize = 48; // GNOME's bar

/// `px` is a BGRx frame. `size` is what the text will take, about.
pub fn spot(px: &[u8], w: usize, h: usize, size: (f64, f64), near: (f64, f64), avoid: &[[f64; 4]]) -> Option<Spot> {
    let (cw, ch) = (w / CELL, h / CELL);
    let (nw, nh) = ((size.0 / CELL as f64).ceil() as usize, (size.1 / CELL as f64).ceil() as usize);
    if px.len() < w * h * 4 || cw < nw + 3 || ch < nh + 5 {
        return None;
    }
    let luma = |x: usize, y: usize| {
        let i = (y * w + x) * 4;
        (px[i] as u32 * 29 + px[i + 1] as u32 * 150 + px[i + 2] as u32 * 77) as f64 / 256.0
    };
    // Running totals over the cells: how much detail each holds, how light it is, and the square of that.
    let mut sum = vec![[0f64; 3]; (cw + 1) * (ch + 1)];
    for cy in 0..ch {
        for cx in 0..cw {
            let (mut busy, mut light) = (0.0, 0.0);
            for j in 0..4 {
                for i in 0..4 {
                    let (x, y) = (cx * CELL + i * 4, cy * CELL + j * 4);
                    let v = luma(x, y);
                    light += v / 16.0;
                    let right = luma((x + 3).min(w - 1), y);
                    let below = luma(x, (y + 3).min(h - 1));
                    if (v - right).abs().max((v - below).abs()) > 10.0 {
                        busy += 1.0 / 16.0;
                    }
                }
            }
            let at = |x: usize, y: usize| y * (cw + 1) + x;
            for (k, v) in [busy, light, light * light].into_iter().enumerate() {
                sum[at(cx + 1, cy + 1)][k] = v + sum[at(cx, cy + 1)][k] + sum[at(cx + 1, cy)][k] - sum[at(cx, cy)][k];
            }
        }
    }
    let mean = |x: usize, y: usize, k: usize| {
        let at = |x: usize, y: usize| sum[y * (cw + 1) + x][k];
        (at(x + nw, y + nh) - at(x, y + nh) - at(x + nw, y) + at(x, y)) / (nw * nh) as f64
    };
    let (fw, fh, diag) = ((nw * CELL) as f64, (nh * CELL) as f64, ((w * w + h * h) as f64).sqrt());
    let mut best: Option<(f64, Spot)> = None;
    for y in TOP / CELL..ch - nh {
        for x in 1..cw - nw {
            let (l, t) = ((x * CELL) as f64, (y * CELL) as f64);
            if avoid.iter().any(|r| l < r[0] + r[2] + 12.0 && l + fw > r[0] - 12.0 && t < r[1] + r[3] + 12.0 && t + fh > r[1] - 12.0) {
                continue;
            }
            let (busy, light) = (mean(x, y, 0), mean(x, y, 1));
            let spread = (mean(x, y, 2) - light * light).max(0.0).sqrt();
            // Mid tones carry neither black nor white text well.
            let plain = busy < 0.004 && spread < 7.0 && !(95.0..165.0).contains(&light);
            let far = ((near.0 - near.0.clamp(l, l + fw)).powi(2) + (near.1 - near.1.clamp(t, t + fh)).powi(2)).sqrt() / diag;
            let cost = busy * 5.0 + spread / 250.0 + if plain { 0.0 } else { 0.25 } + far * 1.1;
            if best.as_ref().is_none_or(|b| cost < b.0) {
                best = Some((cost, Spot { at: [l, t, fw.max(300.0).min(w as f64 - l - 16.0)], plain, dark: light < 130.0 }));
            }
        }
    }
    best.map(|b| b.1)
}

/// About how much room a text of `n` characters takes, in letters of `px` pixels (15 is the usual).
pub fn size(n: usize, px: Option<f64>) -> (f64, f64) {
    let k = (px.unwrap_or(15.0) / 15.0).clamp(1.0, 6.4);
    let one = n as f64 * 7.8 * k + 34.0;
    let most = 440.0 * k.min(2.4);
    (one.clamp(90.0, most), 24.0 + 22.0 * k * (one / (most - 40.0)).ceil().clamp(1.0, 14.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// White, with "text" on the left half and a photo at the bottom right.
    fn screen(w: usize, h: usize) -> Vec<u8> {
        let mut p = vec![255u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let v = if x < w / 2 && (y / 7) % 2 == 0 && (x / 3) % 2 == 0 { 20 } else if x > w * 2 / 3 && y > h * 2 / 3 { ((x * 31 + y * 17) % 200) as u8 } else { 255 };
                p[(y * w + x) * 4..][..3].fill(v);
            }
        }
        p
    }

    #[test]
    fn writes_on_the_empty_part_nearest_to_the_work() {
        let (w, h) = (1280, 800);
        let s = spot(&screen(w, h), w, h, (300.0, 60.0), (500.0, 300.0), &[]).unwrap();
        assert!(s.plain && !s.dark && s.at[0] >= 640.0 && s.at[0] < 700.0 && (200.0..360.0).contains(&s.at[1]), "{:?}", s.at);
    }

    #[test]
    fn keeps_off_our_own_windows_and_knows_dark_from_light() {
        let (w, h) = (1280, 800);
        let ours = [600.0, 0.0, 680.0, 400.0];
        let s = spot(&screen(w, h), w, h, (300.0, 60.0), (900.0, 200.0), &[ours]).unwrap();
        assert!(s.at[1] >= 412.0 || s.at[0] + 300.0 < 600.0, "{:?}", s.at);
        let s = spot(&vec![18u8; w * h * 4], w, h, (300.0, 60.0), (900.0, 200.0), &[]).unwrap();
        assert!(s.plain && s.dark);
        assert!(spot(&[0; 16], 2, 2, (300.0, 60.0), (0.0, 0.0), &[]).is_none());
    }
}
