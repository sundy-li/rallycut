//! Optional surface evidence on the canonical 960×540 BGR probe. Never gates ball detection.
use crate::{
    geometry::{Candidate, Sample},
    lines::segments,
    net::side_net,
};
const W: usize = 960;

fn perspective(first: Line, second: Line, blue: &[bool]) -> Option<Candidate> {
    let [x, y, u, v] = first.map(f64::from);
    let [a, b, r, s] = second.map(f64::from);
    let m = (v - y) / (u - x);
    let n = (s - b) / (r - a);
    let vx = (b - y + m * x - n * a) / (m - n);
    let vy = y + m * (vx - x);
    if (vx - u).hypot(vy - v) > 33.6
        || (vx - a).hypot(vy - b) > 33.6
        || r - x <= 259.2
        || r - x >= 892.8
        || vy <= 162.
        || vy >= 388.8
    {
        return None;
    }
    let depth = vy - (y + s) / 2.;
    if depth <= 13.5 || depth >= 108. {
        return None;
    }
    let back = |l: f64, h: f64, z: f64| {
        let mid = ((l + h) * 0.5) as f32;
        (mid + (mid - z as f32) * 0.65) as i32
    };
    let poly = [
        (x as i32, y as i32),
        (vx as f32 as i32, vy as f32 as i32),
        (r as i32, s as i32),
        (back(x, r, vx), back(y, s, vy)),
    ];
    let l = poly.iter().map(|p| p.0).min()?;
    let t = poly.iter().map(|p| p.1).min()?;
    let right = poly.iter().map(|p| p.0).max()? + 1;
    let bottom = poly.iter().map(|p| p.1).max()? + 1;
    let ratio = (right - l) as f64 / (bottom - t) as f64;
    if l < 0 || t < 135 || right > 960 || bottom > 410 || ratio <= 2.5 || ratio >= 15. {
        return None;
    }
    let mut area = 0;
    // Rasterize inclusive edge pixels before the 5×5 erosion. Continuous
    // half-plane tests discard thin surfaces along shallow sloping rims.
    let mut rows = vec![(right, l); (bottom - t) as usize];
    for i in 0..4 {
        let (x, y) = poly[i];
        let (u, v) = poly[(i + 1) % 4];
        let (a, b) = poly[(i + 2) % 4];
        let dx = u - x;
        let dy = v - y;
        if dx * (b - y) - dy * (a - x) >= 0 {
            return None;
        }
        area += y * u - x * v;
        let steps = dx.abs().max(dy.abs());
        let (x, y, dx, dy) = if dx < 0 {
            (u, v, -dx, -dy)
        } else {
            (x, y, dx, dy)
        };
        for k in 0..=steps {
            let offset =
                |delta: i32| delta.signum() * ((2 * k * delta.abs() + steps - 1) / (2 * steps));
            let col = x + offset(dx);
            let row = &mut rows[(y + offset(dy) - t) as usize];
            row.0 = row.0.min(col);
            row.1 = row.1.max(col);
        }
    }
    let mut total = 0;
    let mut supported = 0;
    for (j, window) in rows.windows(5).enumerate() {
        let start = window.iter().map(|r| r.0).max()? + 2;
        let end = window.iter().map(|r| r.1).min()? - 2;
        for i in start..=end {
            total += 1;
            supported += i32::from(blue[(t as usize + j + 2) * W + i as usize]);
        }
    }
    if total < 4148 || supported * 100 < 56 * total {
        return None;
    }
    Some(Candidate {
        bounds: [l, t, right, bottom].map(f64::from),
        score: area as f64 * 0.5 * (1. + vy / 540.) * supported as f64 / total as f64,
        method: "perspective-rims".into(),
    })
}

pub fn probe(frame: &[u8], time: f64) -> Option<Sample> {
    if frame.len() != W * H * 3 || !time.is_finite() {
        return None;
    }
    let mut white = vec![false; W * H];
    let mut side_color = white.clone();
    let mut blue = white.clone();
    for (i, p) in frame
        .chunks_exact(3)
        .enumerate()
        .take(432 * W)
        .skip(135 * W)
    {
        let (h, s, v) = hsv(p);
        let y = i / W;
        white[i] = (151..399).contains(&y) && s < 100 && v > 145;
        side_color[i] = y >= 162 && (113..=150).contains(&h) && s >= 43 && v >= 35;
        blue[i] = (95..=150).contains(&h) && s >= 35;
    }
    let lines = rims(&white);
    let mut items = vec![];
    if !lines.is_empty() {
        items.extend(side(side_color, &lines));
    }
    let slope = |[x, y, u, v]: Line| (v - y) as f64 / (u - x) as f64;
    for &a in &lines {
        if slope(a) > 0.045 && slope(a) < 0.65 {
            for &b in &lines {
                if slope(b) < -0.045 && slope(b) > -0.65 {
                    items.extend(perspective(a, b, &blue));
                }
            }
        }
    }
    items.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut unique: Vec<Candidate> = vec![];
    for item in items {
        if !unique
            .iter()
            .any(|c| crate::geometry::iou(c.bounds, item.bounds) > 0.65)
        {
            unique.push(item);
            if unique.len() == 5 {
                break;
            }
        }
    }
    let net = unique
        .first()
        .and_then(|c| side_net(frame, c.bounds.map(|x| x as usize), &c.method));
    Some(Sample {
        time,
        items: unique,
        net,
    })
}

#[test]
fn blue_without_rim_is_not_a_table() {
    let mut frame = vec![0; W * H * 3];
    for y in 190..265 {
        for x in 180..810 {
            frame[(y * W + x) * 3] = 255;
        }
    }
    assert!(probe(&frame, 0.).unwrap().items.is_empty());
    for y in 265..268 {
        frame[(y * W + 180) * 3..(y * W + 810) * 3].fill(255);
    }
    assert_eq!(
        probe(&frame, 1.).unwrap().items[0].bounds,
        [180., 190., 810., 265.]
    );
}

const H: usize = 540;
type Line = [i32; 4];

// Integer HSV at OpenCV's 180 hue levels, 12 fractional bits.
fn hsv(p: &[u8]) -> (i32, i32, i32) {
    let (b, g, r) = (p[0] as i32, p[1] as i32, p[2] as i32);
    let v = b.max(g).max(r);
    let d = v - b.min(g).min(r);
    if d == 0 {
        return (0, 0, v);
    }
    let scale = |n: i32, x: i32| ((n << 12) as f64 / x as f64).round_ties_even() as i32;
    let s = (d * scale(255, v) + 2048) >> 12;
    let base = if r == v {
        g - b
    } else if g == v {
        b - r + 2 * d
    } else {
        r - g + 4 * d
    };
    let h = (base * scale(30, d) + 2048) >> 12;
    (if h < 0 { h + 180 } else { h }, s, v)
}

// A binary mask has no weak Sobel gradients at the 50/120 thresholds.
fn rims(white: &[bool]) -> Vec<Line> {
    let mut mag = vec![0i32; W * H];
    let mut dir = vec![(0, 0); W * H];
    for y in 149..401 {
        for x in 0..W {
            let i = y * W + x;
            let l = i - usize::from(x > 0);
            let r = i + usize::from(x + 1 < W);
            let v = |j: usize| white[j] as i32;
            let dx = v(r - W) + 2 * v(r) + v(r + W) - v(l - W) - 2 * v(l) - v(l + W);
            let dy = v(l + W) + 2 * v(i + W) + v(r + W) - v(l - W) - 2 * v(i - W) - v(r - W);
            mag[i] = dx.abs() + dy.abs();
            dir[i] = (dx, dy);
        }
    }
    let mut edges = vec![false; W * H];
    for i in 149 * W..401 * W {
        let m = mag[i];
        if m == 0 {
            continue;
        }
        let (dx, dy) = dir[i];
        let x = i % W;
        let left = |j| if x > 0 { mag[j] } else { 0 };
        let right = |j| if x + 1 < W { mag[j] } else { 0 };
        edges[i] = if dy.abs() * 32768 < dx.abs() * 13573 {
            m > left(i - 1) && m >= right(i + 1)
        } else if dy.abs() * 32768 > dx.abs() * 79109 {
            m > mag[i - W] && m >= mag[i + W]
        } else if dx * dy < 0 {
            m > right(i - W + 1) && m > left(i + W - 1)
        } else {
            m > left(i - W - 1) && m > right(i + W + 1)
        };
    }
    segments(edges, W, 40, 91, 16)
        .into_iter()
        .map(|[x, y, u, v]| if x > u { [u, v, x, y] } else { [x, y, u, v] })
        .filter(|&[x, y, u, v]| u - x >= 87 && (v - y).abs() * 100 <= (u - x) * 65)
        .collect()
}

fn morph(mask: &[bool], rx: usize, ry: usize, dilate: bool) -> Vec<bool> {
    let mut sum = vec![0i32; (W + 1) * (H + 1)];
    let stride = W + 1;
    for y in 0..H {
        let mut row = 0;
        for x in 0..W {
            row += i32::from(mask[y * W + x] == dilate);
            sum[(y + 1) * stride + x + 1] = sum[y * stride + x + 1] + row;
        }
    }
    (0..W * H)
        .map(|i| {
            let x = i % W;
            let y = i / W;
            let a = x.saturating_sub(rx);
            let b = W.min(x + rx + 1);
            let c = y.saturating_sub(ry) * stride;
            let d = H.min(y + ry + 1) * stride;
            (sum[d + b] - sum[d + a] - sum[c + b] + sum[c + a] > 0) == dilate
        })
        .collect()
}

fn side(mut mask: Vec<bool>, lines: &[Line]) -> Option<Candidate> {
    for (rx, ry, dilate) in [(2, 1, false), (2, 1, true), (8, 2, true), (8, 2, false)] {
        mask = morph(&mask, rx, ry, dilate);
    }
    let mut best = None;
    let mut stack = vec![];
    for start in 0..mask.len() {
        if !mask[start] {
            continue;
        }
        stack.push(start);
        mask[start] = false;
        let mut bounds = [W, H, 0, 0];
        let mut area = 0;
        while let Some(i) = stack.pop() {
            area += 1;
            let x = i % W;
            let y = i / W;
            bounds[0] = bounds[0].min(x);
            bounds[1] = bounds[1].min(y);
            bounds[2] = bounds[2].max(x + 1);
            bounds[3] = bounds[3].max(y + 1);
            for yy in y - 1..=y + 1 {
                for xx in x.saturating_sub(1)..=(x + 1).min(W - 1) {
                    let j = yy * W + xx;
                    if std::mem::take(&mut mask[j]) {
                        stack.push(j);
                    }
                }
            }
        }
        let [l, t, r, b] = bounds;
        let w = r - l;
        let h = b - t;
        if w > 307 && w < 912 && w * 2 > h * 7 && h < 119 && area > 4147 {
            best = best.max(Some((area, bounds)));
        }
    }
    let (_, bounds) = best?;
    let [l, t, r, b] = bounds.map(|x| x as i32);
    if r - l <= 432
        || !lines
            .iter()
            .any(|&[x, y, u, v]| (r.min(u) - l.max(x)) * 5 > r - l && (y.max(v) - b).abs() <= 18)
    {
        return None;
    }
    Some(Candidate {
        bounds: bounds.map(|x| x as f64),
        score: ((r - l) * (b - t)) as f64,
        method: "side-color-rim".into(),
    })
}
