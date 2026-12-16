//! Deterministic progressive voting on a binary edge mask. Coordinates are pixels.
pub(crate) fn segments(
    mut mask: Vec<bool>,
    w: usize,
    threshold: i32,
    min_len: i32,
    gap: usize,
) -> Vec<[i32; 4]> {
    let h = mask.len() / w;
    let mut points: Vec<_> = mask
        .iter()
        .enumerate()
        .filter_map(|(i, &v)| v.then_some(((i % w) as i32, (i / w) as i32)))
        .collect();
    let radius = w + h;
    let stride = 2 * radius + 1;
    let mut votes = vec![0i32; 180 * stride];
    let angles: Vec<_> = (0..180)
        .map(|i| {
            let angle = i as f64 * (std::f32::consts::PI / 180.) as f64;
            (angle.cos() as f32, angle.sin() as f32)
        })
        .collect();
    let bins = |x: i32, y: i32| {
        angles.iter().enumerate().map(move |(i, &(c, s))| {
            ((i * stride + radius) as i32 + (x as f32 * c + y as f32 * s).round_ties_even() as i32)
                as usize
        })
    };
    let mut lines = vec![];
    let mut state = u64::MAX;
    while !points.is_empty() {
        state = (state as u32 as u64) * 4164903690 + (state >> 32);
        let (x, y) = points.swap_remove(state as u32 as usize % points.len());
        if !mask[y as usize * w + x as usize] {
            continue;
        }
        let mut best = threshold - 1;
        let mut normal = None;
        for (i, k) in bins(x, y).enumerate() {
            votes[k] += 1;
            if votes[k] > best {
                best = votes[k];
                normal = Some(angles[i]);
            }
        }
        let Some((c, s)) = normal else { continue };
        // Step along the major axis and keep the minor coordinate in Q16.
        let horizontal = s.abs() > c.abs();
        let (dx, dy) = if horizontal {
            (
                -s.signum() as i32,
                (c * 65536. / s.abs()).round_ties_even() as i32,
            )
        } else {
            (
                (-s * 65536. / c.abs()).round_ties_even() as i32,
                c.signum() as i32,
            )
        };
        let mut ends = [(x, y); 2];
        let mut paths = [vec![], vec![]];
        for (i, sign) in [1, -1].into_iter().enumerate() {
            let mut skip = 0;
            for step in 0..w.max(h) as i32 {
                let at = |p, d, major| {
                    if major {
                        p + step * sign * d
                    } else {
                        p + ((step * sign * d + 32768) >> 16)
                    }
                };
                let a: i32 = at(x, dx, horizontal);
                let b: i32 = at(y, dy, !horizontal);
                if a < 0 || b < 0 || a >= w as i32 || b >= h as i32 {
                    break;
                }
                if mask[b as usize * w + a as usize] {
                    ends[i] = (a, b);
                    paths[i].push((a, b));
                    skip = 0;
                } else {
                    skip += 1;
                    if skip > gap {
                        break;
                    }
                }
            }
        }
        let [(a, b), (u, v)] = ends;
        let good = (a - u).abs().max((b - v).abs()) >= min_len;
        for (px, py) in paths.into_iter().flatten() {
            if std::mem::take(&mut mask[py as usize * w + px as usize]) && good {
                for k in bins(px, py) {
                    votes[k] -= 1;
                }
            }
        }
        if good {
            lines.push([a, b, u, v]);
        }
    }
    lines
}
