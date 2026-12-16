//! Side-view net mesh from two independently supported dark posts.
use crate::{lines::segments, rallies::rounded};

/// BGR24 input in the same 960×540 coordinate space as the surface detector.
pub fn side_net(frame: &[u8], bounds: [usize; 4], method: &str) -> Option<[f64; 6]> {
    let [l, t, r, b] = bounds;
    if method != "side-color-rim"
        || frame.len() != 960 * 540 * 3
        || r > 960
        || b > 540
        || r <= l
        || b <= t
        || r - l < 4 * (b - t)
    {
        return None;
    }
    let span = (r - l) as f64;
    let depth = (b - t) as f64;
    let x1 = (l as f64 + span * 0.25) as usize;
    let x2 = (l as f64 + span * 0.80) as usize;
    let y1 = (t as f64 - depth * 0.6) as usize;
    let y2 = (b as f64 - depth * 0.08) as usize;
    let w = x2 - x1;
    let h = y2 - y1;
    let dark = |x: usize, y: usize| {
        let i = 3 * (y * 960 + x);
        (frame[i] as u32 * 3735 + frame[i + 1] as u32 * 19235 + frame[i + 2] as u32 * 9798 + 16384)
            >> 15
            < 95
    };
    let k = 9.max((depth * 0.16) as usize);
    let mut mask = vec![false; w * h];
    // Vertical opening, neutral border. Even-sized kernels shift interior runs down one row.
    for x in 0..w {
        let mut start = 0;
        for end in 0..=h {
            if end < h && dark(x + x1, end + y1) {
                continue;
            }
            let first = if start == 0 { 0 } else { start + k / 2 };
            let last = if end == h {
                h
            } else {
                end.saturating_sub(k - 1 - k / 2)
            };
            if first < last {
                for y in first.saturating_sub(k - 1 - k / 2)..h.min(last + k / 2) {
                    mask[y * w + x] = true;
                }
            }
            start = end + 1;
        }
    }
    let mut strokes = vec![];
    for [ax, ay, bx, by] in segments(mask, w, 9, 10.max((depth * 0.2) as i32), 2) {
        if (ax - bx).abs() > 2 {
            continue;
        }
        let low = ay.min(by) as usize + y1;
        let high = ay.max(by) as usize + y1;
        if (low as f64) < t as f64 - depth * 0.32
            || low as f64 > t as f64 + depth * 0.25
            || (high - low) as f64 > depth * 1.15
        {
            continue;
        }
        strokes.push(((ax + bx) as usize + 2 * x1, low, high));
    }
    strokes.sort_unstable();
    let mut rows = strokes.as_slice();
    let mut posts = vec![];
    while let Some(&(lo, _, _)) = rows.first() {
        let n = rows.partition_point(|s| s.0 - lo < 8);
        let group = &rows[..n];
        rows = &rows[n..];
        let hi = group.last()?.0;
        let low = group.iter().map(|s| s.1).min()?;
        let high = group.iter().map(|s| s.2).max()?;
        if hi - lo < 2 || ((high - low) as f64) < depth * 0.28 {
            continue;
        }
        let count: usize = (low..=high)
            .map(|y| (lo / 2..=hi / 2).filter(|&x| dark(x, y)).count())
            .sum();
        if count * 100 >= 78 * (high - low + 1) * (hi / 2 - lo / 2 + 1) {
            posts.push((lo + hi, low, high));
        }
    }
    let mut pairs = vec![];
    for &a in &posts {
        for &p in &posts {
            let distance = (p.0 as f64 - a.0 as f64) / 4.;
            let center = l as f64 + span * 0.55;
            if distance > span * 0.12
                && distance < span * 0.45
                && p.0 as f64 / 4. >= center
                && a.0 as f64 / 4. <= center
                && a.1.abs_diff(p.1) as f64 <= depth * 0.6
                && a.2.abs_diff(p.2) as f64 <= depth * 0.7
            {
                pairs.push((a.2 - a.1 + p.2 - p.1, a, p));
            }
        }
    }
    let (_, a, p) = pairs.into_iter().max()?;
    Some(
        [
            a.0 as f64 / 3840.,
            a.1 as f64 / 540.,
            a.2 as f64 / 540.,
            p.0 as f64 / 3840.,
            p.1 as f64 / 540.,
            p.2 as f64 / 540.,
        ]
        .map(|v| rounded(v, 6)),
    )
}

#[test]
fn requires_two_posts() {
    let mut frame = vec![180; 960 * 540 * 3];
    let bounds = [180, 198, 814, 265];
    for (x, y, right, bottom) in [(632, 201, 642, 246), (430, 192, 438, 222)] {
        assert_eq!(side_net(&frame, bounds, "side-color-rim"), None);
        for row in y..=bottom {
            frame[(row * 960 + x) * 3..(row * 960 + right + 1) * 3].fill(15);
        }
    }
    let n = side_net(&frame, bounds, "side-color-rim").unwrap();
    assert!((0.44..0.47).contains(&n[0]) && (0.65..0.68).contains(&n[3]));
    assert_eq!(side_net(&frame, bounds, "perspective-rims"), None);
}
