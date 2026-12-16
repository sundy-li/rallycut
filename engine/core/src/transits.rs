//! Side-transit-v4: only measured, trusted side rims qualify. A gap is not a referee event.
use crate::tracking::Track;
type Point = [f64; 3];

pub fn side_view(method: &str, b: [f64; 4]) -> bool {
    let [l, t, r, d] = b;
    method == "side-color-rim"
        && b.iter().all(|x| (0.0..=1.0).contains(x))
        && d > t
        && (r - l) / (d - t) > 4.
}

/// Split tracker hops before reversals: a stationary ball cannot initiate a stroke.
pub fn ball_runs(points: &[Point]) -> Vec<&[Point]> {
    let mut out = vec![];
    if points.len() < 3 {
        return out;
    }
    let steps: Vec<_> = points
        .windows(2)
        .map(|p| (p[1][1] - p[0][1]).abs())
        .collect();
    let still = |a: &[f64]| a.is_empty() || a.iter().sum::<f64>() / a.len() as f64 <= 0.005;
    let mut start = 0;
    for end in 1..=points.len() {
        let i = end - 1;
        if end < points.len()
            && !(steps[i] >= 0.06
                && still(&steps[i.saturating_sub(2)..i])
                && still(&steps[end..(end + 2).min(steps.len())]))
        {
            continue;
        }
        let piece = &points[start..end];
        start = end;
        if piece.len() < 3 {
            continue;
        }
        let mut from = 0;
        let mut min = piece[0][1];
        let mut max = min;
        for j in 1..piece.len() {
            let a = piece[j - 1];
            let c = piece[j];
            let dx = c[1] - a[1];
            let reversal = dx * (a[1] - piece[from][1]) < 0. && dx.abs() > 0.002;
            let launch = j - from >= 5 && max - min <= 0.01 && dx.abs() > 0.006;
            if c[0] - a[0] > 0.15 || reversal || launch {
                out.push(&piece[from..j]);
                from = j;
                min = c[1];
                max = c[1];
            }
            min = min.min(c[1]);
            max = max.max(c[1]);
        }
        out.push(&piece[from..]);
    }
    out
}

struct Transit {
    start: f64,
    end: f64,
    dx: f64,
    speed: f64,
    apex: f64,
    toss: bool,
}
struct Group {
    first: f64,
    end: f64,
    strong: usize,
    apex: f64,
}
#[derive(Debug, PartialEq)]
pub struct Episode {
    pub start: f64,
    pub end: f64,
    pub reason: &'static str,
    pub first: f64,
}

/// Call separately per immutable geometry segment, with times in source seconds.
pub fn episodes(tracks: &[Track], method: &str, b: [f64; 4], lo: f64, hi: f64) -> Vec<Episode> {
    if !side_view(method, b) || lo >= hi {
        return vec![];
    }
    let [left, top, right, bottom] = b;
    let width = right - left;
    let height = bottom - top;
    let x = |p: Point| (p[1] - left) / width;
    let mut items = vec![];
    for track in tracks {
        let points: Vec<_> = track
            .points
            .iter()
            .filter(|p| lo <= p[0] && p[0] < hi)
            .map(|p| [p[0], p[1] / 960., p[2] / 540.])
            .collect();
        for mut run in ball_runs(&points) {
            if run.len() < 3 {
                continue;
            }
            while run.len() > 3
                && (x(run[1]) - x(run[0])).abs() < 0.05
                && (run[1][2] - run[0][2]).abs() / height > 0.5
            {
                run = &run[1..];
            }
            let start = run[0][0];
            let last = run[run.len() - 1];
            let end = last[0];
            if end <= start {
                continue;
            }
            let (mut ymin, mut ymax) = (run[0][2], run[0][2]);
            for p in run {
                ymin = ymin.min(p[2]);
                ymax = ymax.max(p[2]);
            }
            if run.iter().all(|&p| x(p) < -0.35)
                || run.iter().all(|&p| x(p) > 1.35)
                || ymin > bottom + height * 1.5
                || ymax < top - height * 3.
            {
                continue;
            }
            let x0 = x(run[0]);
            let dx = (x(last) - x0).abs();
            let apex = (top - ymin) / height;
            let toss = dx <= 0.15
                && (ymax - ymin) / height >= 0.5
                && apex >= 0.4
                && !(0.15..=0.85).contains(&x0);
            items.push(Transit {
                start,
                end,
                dx,
                speed: dx / (end - start),
                apex,
                toss,
            });
        }
    }
    items.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.end.total_cmp(&b.end)));
    let mut groups: Vec<Group> = vec![];
    for t in &items {
        let strong = (-0.5..=1.6).contains(&t.apex)
            && ((t.dx >= 0.55 && t.speed >= 1.) || (t.dx >= 0.3 && t.speed >= 1.4 && t.apex <= 1.));
        let weak = t.dx >= 0.15 && t.speed >= 0.6 && t.apex <= 2.2;
        if !(strong || weak) {
            continue;
        }
        if let Some(g) = groups.last_mut() {
            if t.start - g.end <= if strong { 1.2 } else { 0.5 } {
                g.end = g.end.max(t.end);
                g.strong += usize::from(strong);
                continue;
            }
        }
        if strong && (t.apex <= 1. || t.speed >= 1.5) {
            groups.push(Group {
                first: t.start,
                end: t.end,
                strong: 1,
                apex: t.apex,
            });
        }
    }
    let mut floor = lo;
    let mut out = vec![];
    for g in groups {
        if g.strong == 1 && g.apex > 0.8 {
            continue;
        }
        let mut start = g.first - 1.3;
        if let Some(t) = items.iter().rev().find(|t| {
            t.toss && t.start >= floor && g.first - 2.5 <= t.start && t.start <= g.first - 0.1
        }) {
            start = start.min(t.start - 0.2);
        }
        start = start.max(floor);
        let end = (g.end + 0.5).min(hi);
        if end - start < 0.2 {
            continue;
        }
        out.push(Episode {
            start,
            end,
            first: g.first,
            reason: if hi - g.end < 1.2 { "" } else { "transit_gap" },
        });
        floor = end;
    }
    out
}

#[test]
fn only_side_geometry_can_confirm_a_gap() {
    let tracks = [Track {
        id: 1,
        points: (0..=12)
            .map(|i| [2. + i as f64 / 30., 192. + 48. * i as f64, 216., 1.])
            .collect(),
    }];
    let b = [0.2, 0.4, 0.8, 0.5];
    assert!(episodes(&tracks, "unknown", b, 0., 8.).is_empty());
    assert_eq!(
        episodes(&tracks, "side-color-rim", b, 0., 8.)[0].reason,
        "transit_gap"
    );
    assert_eq!(episodes(&tracks, "side-color-rim", b, 0., 3.)[0].reason, "");
}
