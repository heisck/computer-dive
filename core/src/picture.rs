//! Pictures of the screen for the model: made smaller, written down, and the last few of them kept in memory.
use anyhow::{Result, anyhow};
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Instant;

/// How a picture is written down.
pub enum Kind {
    Jpeg(u8),
    Webp,
}

impl Kind {
    pub fn encode(&self, rgb: &[u8], w: u32, h: u32) -> Result<Vec<u8>> {
        match self {
            Kind::Jpeg(quality) => {
                let mut out = vec![];
                image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, *quality).encode(rgb, w, h, image::ExtendedColorType::Rgb8)?;
                Ok(out)
            }
            Kind::Webp => {
                let mut c = webp::WebPConfig::new().map_err(|_| anyhow!("no WebP here"))?;
                // The quickest way there is; the slower ones save another quarter and take up to three times as long.
                (c.quality, c.method, c.thread_level) = (60.0, 0, 1);
                Ok(webp::Encoder::from_rgb(rgb, w, h).encode_advanced(&c).map_err(|e| anyhow!("no picture: {e:?}"))?.to_vec())
            }
        }
    }
}

/// The means of a row whose columns are already added up, `high` each. Most cover `W` of them, which goes quicker when that is known beforehand.
fn across<const W: usize>(sums: &[u16], columns: &[(usize, usize)], high: usize, to: &mut [u8]) {
    let sums = sums.as_chunks::<4>().0;
    // Times this and without the last 24 bits is the same as divided by as many as were added up, for up to 255 of them.
    let part = |wide: usize| (1u32 << 24) / (wide * high) as u32 + 1;
    let usual = part(W);
    for (t, &(a, b)) in to.as_chunks_mut::<3>().0.iter_mut().zip(columns) {
        let (mut sum, mut by) = ([0u32; 4], usual);
        match sums[a..b].first_chunk::<W>().filter(|_| b - a == W) {
            Some(all) => all.iter().for_each(|p| (0..4).for_each(|c| sum[c] += p[c] as u32)),
            None => {
                by = part(b - a);
                sums[a..b].iter().for_each(|p| (0..4).for_each(|c| sum[c] += p[c] as u32));
            }
        }
        let mean = sum.map(|c| ((c * by) >> 24) as u8);
        *t = [mean[2], mean[1], mean[0]];
    }
}

/// Part of a BGRx frame `w` pixels wide as RGB, `out` large, each pixel the mean of those it covers: skipping some would break up small letters.
pub fn shrink(px: &[u8], w: usize, [x, y, aw, ah]: [usize; 4], step: f64, out: [usize; 2]) -> Vec<u8> {
    let mut rgb = vec![0; out[0] * out[1] * 3];
    let row = |j: usize| &px[((y + j) * w + x) * 4..][..aw * 4];
    if step == 1.0 {
        for (j, to) in rgb.chunks_exact_mut((out[0] * 3).max(1)).enumerate() {
            for (t, p) in to.as_chunks_mut::<3>().0.iter_mut().zip(row(j).as_chunks::<4>().0) {
                *t = [p[2], p[1], p[0]];
            }
        }
        return rgb;
    }
    let covers = |i: usize, most: usize| ((i as f64 * step) as usize, (((i + 1) as f64 * step).ceil() as usize).min(most));
    let columns: Vec<_> = (0..out[0]).map(|i| covers(i, aw)).collect();
    // First down, a whole row at a time, which the processor does many of at once; then across.
    let mut sums = vec![0u16; aw * 4];
    for (j, to) in rgb.chunks_exact_mut((out[0] * 3).max(1)).enumerate() {
        let (from, end) = covers(j, ah);
        sums.fill(0);
        for v in from..end {
            for (s, p) in sums.iter_mut().zip(row(v)) {
                *s += *p as u16;
            }
        }
        match columns.first().map_or(0, |c| c.1 - c.0) {
            2 => across::<2>(&sums, &columns, end - from, to),
            3 => across::<3>(&sums, &columns, end - from, to),
            _ => across::<1>(&sums, &columns, end - from, to),
        }
    }
    rgb
}

/// How many pixels of two pictures of one size differ by more than `by`, but for those in `except` (left, top, right, bottom).
fn differ(a: &[u8], b: &[u8], w: usize, by: u8, except: &[[usize; 4]]) -> usize {
    if a.len() != b.len() {
        return usize::MAX;
    }
    let rows = a.chunks_exact((w * 3).max(1)).zip(b.chunks_exact((w * 3).max(1))).enumerate().filter(|(_, (a, b))| a != b);
    rows.map(|(y, (a, b))| {
        let pixels = a.as_chunks::<3>().0.iter().zip(b.as_chunks::<3>().0).enumerate();
        pixels.filter(|(x, (a, b))| (0..3).any(|c| a[c].abs_diff(b[c]) > by) && !except.iter().any(|r| *x >= r[0] && *x < r[2] && y >= r[1] && y < r[3])).count()
    })
    .sum()
}

/// So many are kept, which is some seconds of a screen that never rests: under a megabyte.
const KEPT: usize = 24;
/// Less than this part of it is a caret that blinks or a clock that ticks, and no new picture to look back at.
const SAME: f64 = 0.0004;

/// The small picture of the screen as it is, ready to be sent, and those before it. All of it only ever in memory.
#[derive(Default)]
pub struct Small {
    now: Option<(Vec<u8>, Arc<Vec<u8>>)>,
    /// The last one kept, as it was before it was written down, and all that are, with the time each was new.
    last: Vec<u8>,
    kept: VecDeque<(Instant, Arc<Vec<u8>>)>,
}

impl Small {
    /// The one that is ready, if the screen still looks like it but for what is in `except`.
    pub fn ready(&self, rgb: &[u8], w: usize, except: &[[usize; 4]]) -> Option<Arc<Vec<u8>>> {
        self.now.as_ref().filter(|n| differ(&n.0, rgb, w, 0, except) == 0).map(|n| n.1.clone())
    }

    pub fn put(&mut self, rgb: Vec<u8>, w: usize, at: Instant, picture: Arc<Vec<u8>>) {
        if differ(&self.last, &rgb, w, 8, &[]) as f64 > SAME * (rgb.len() / 3) as f64 {
            self.last.clone_from(&rgb);
            self.kept.push_back((at, picture.clone()));
            if self.kept.len() > KEPT {
                self.kept.pop_front();
            }
        }
        self.now = Some((rgb, picture));
    }

    /// Up to `most` of those the screen went through since `from`, evenly, the one it had then first; without the last, which is what it shows now.
    pub fn since(&self, from: Instant, most: usize) -> Vec<(Instant, Arc<Vec<u8>>)> {
        let first = self.kept.iter().rposition(|k| k.0 <= from).unwrap_or(0);
        let mut all: Vec<_> = self.kept.iter().skip(first).cloned().collect();
        all.pop();
        let n = all.len();
        if n <= most { all } else { (0..most).map(|i| all[i * (n - 1) / (most - 1).max(1)].clone()).collect() }
    }
}

/// Pictures of one size next to each other, two in a row.
pub fn sheet(all: &[Arc<Vec<u8>>]) -> Option<(Vec<u8>, u32, u32)> {
    let all: Vec<_> = all.iter().filter_map(|p| webp::Decoder::new(p).decode()).collect();
    let (w, h) = all.first().map(|p| (p.width() as usize, p.height() as usize))?;
    let (across, down) = (all.len().min(2), all.len().div_ceil(2));
    let mut rgb = vec![0; w * across * h * down * 3];
    for (n, p) in all.iter().enumerate().filter(|(_, p)| p.width() as usize == w && p.len() == w * h * 3) {
        for (y, row) in p.chunks_exact(w * 3).enumerate() {
            let at = ((n / 2 * h + y) * w * across + n % 2 * w) * 3;
            rgb[at..at + w * 3].copy_from_slice(row);
        }
    }
    Some((rgb, (w * across) as u32, (h * down) as u32))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_shrunk_picture_is_the_mean_of_what_it_covers() {
        let (w, h) = (101, 67);
        let px: Vec<u8> = (0..w * h * 4).map(|i| (i * 7919 % 251) as u8).collect();
        for ([x, y, aw, ah], widest) in [([0, 0, w, h], 101), ([0, 0, w, h], 50), ([3, 5, 80, 41], 64), ([3, 5, 80, 41], 200), ([100, 66, 1, 1], 9)] {
            let step = (aw as f64 / widest as f64).max(1.0);
            let out = [(aw as f64 / step) as usize, (ah as f64 / step) as usize];
            let got = shrink(&px, w, [x, y, aw, ah], step, out);
            assert_eq!(got.len(), out[0] * out[1] * 3);
            for (n, p) in got.as_chunks::<3>().0.iter().enumerate() {
                let span = |i: usize, most: usize| (i as f64 * step) as usize..(((i + 1) as f64 * step).ceil() as usize).min(most);
                let all: Vec<_> = span(n / out[0], ah).flat_map(|v| span(n % out[0], aw).map(move |u| ((y + v) * w + x + u) * 4)).collect();
                let mean = |c: usize| (all.iter().map(|i| px[i + c] as u32).sum::<u32>() / all.len() as u32) as u8;
                assert_eq!(*p, [mean(2), mean(1), mean(0)], "{n} at {step}");
            }
        }
    }

    #[test]
    fn a_ready_picture_is_only_given_while_the_screen_looks_like_it() {
        let (w, h) = (64, 36);
        let (rgb, mut s) = (vec![200u8; w * h * 3], Small::default());
        assert!(s.ready(&rgb, w, &[]).is_none());
        s.put(rgb.clone(), w, Instant::now(), Arc::new(vec![1]));
        assert!(s.ready(&rgb, w, &[]).is_some());
        // One pixel, by as little as can be, is a change; in our own icon it isn't.
        let mut other = rgb.clone();
        other[(10 * w + 20) * 3] += 1;
        assert!(s.ready(&other, w, &[]).is_none() && s.ready(&other, w, &[[0, 0, 20, 36]]).is_none());
        assert!(s.ready(&other, w, &[[20, 10, 21, 11]]).is_some());
        // A screen of another size is another screen.
        assert!(s.ready(&rgb[..w * 30 * 3], w, &[]).is_none());
    }

    #[test]
    fn looks_back_evenly_and_never_far() {
        let (w, h, t, mut s) = (960, 540, Instant::now(), Small::default());
        let sec = Duration::from_secs;
        for i in 0..40u8 {
            let p = Arc::new(vec![i]);
            s.put(vec![i + i % 2 * 100; w * h * 3], w, t + sec(i as u64), p.clone());
            // The same again, and a caret: nothing to look back at.
            let mut caret = vec![i + i % 2 * 100; w * h * 3];
            s.put(caret.clone(), w, t + sec(i as u64), Arc::new(vec![100]));
            (200..212).for_each(|y| caret[(y * w + 300) * 3..][..6].fill(255));
            s.put(caret, w, t + sec(i as u64), Arc::new(vec![100]));
        }
        let which = |from: u64, most| s.since(t + sec(from), most).iter().map(|k| k.1[0]).collect::<Vec<_>>();
        assert_eq!(which(37, 3), [37, 38]);
        assert_eq!(which(30, 3), [30, 34, 38]);
        assert_eq!(which(0, 3), [16, 27, 38]);
        assert!(Small::default().since(t, 3).is_empty());
    }

    #[test]
    fn puts_pictures_side_by_side() {
        let one = |c: u8| Arc::new(Kind::Webp.encode(&vec![c; 32 * 16 * 3], 32, 16).unwrap());
        assert!(sheet(&[]).is_none());
        let (rgb, w, h) = sheet(&[one(0), one(120), one(250)]).unwrap();
        assert_eq!((w, h), (64, 32));
        let at = |x: usize, y: usize| rgb[(y * 64 + x) * 3];
        assert!(at(5, 5) < 10 && at(40, 5).abs_diff(120) < 10 && at(5, 20) > 240 && at(40, 20) == 0);
    }
}
