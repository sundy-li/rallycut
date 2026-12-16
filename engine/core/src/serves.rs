//! Frame-serve-v8. All durations are source PTS; no table required.
use crate::{play_area::q, tracking::Track, transits::ball_runs};
type Point = [f64; 3];
#[derive(Clone, Copy)]
struct Run {
    a: f64,
    b: f64,
    x: f64,
    y: f64,
    dx: f64,
    dy: f64,
    vertical: f64,
    speed: f64,
}
impl Run {
    fn inside(self) -> bool {
        self.x > 0.06 && self.x < 0.94
    }
}
#[derive(Debug, Clone, Copy)]
pub struct Scale {
    pub speed: f64,
    pub span: f64,
}
#[derive(Debug)]
pub struct Episode {
    pub start: f64,
    pub end: f64,
    pub reason: &'static str,
    pub first: f64,
    pub prep: bool,
}
fn extent(points: &[Point], axis: usize) -> f64 {
    let mut lo = points[0][axis];
    let mut hi = lo;
    for p in points {
        lo = lo.min(p[axis]);
        hi = hi.max(p[axis]);
    }
    hi - lo
}
fn points(t: &Track, lo: f64, hi: f64) -> Vec<Point> {
    t.points
        .iter()
        .filter(|p| lo <= p[0] && p[0] < hi)
        .map(|p| [p[0], p[1] / 960., p[2] / 540.])
        .collect()
}
fn runs(p: &[Point]) -> Vec<Run> {
    ball_runs(p)
        .into_iter()
        .filter_map(|r| {
            if r.len() < 3 {
                return None;
            }
            let [a, x, u] = r[0];
            let [b, y, v] = *r.last()?;
            if b <= a {
                return None;
            }
            let dx = (x - y).abs();
            Some(Run {
                a,
                b,
                x,
                y,
                dx,
                dy: extent(r, 2),
                vertical: (v - u).abs() * 9. / 16.,
                speed: dx / (b - a),
            })
        })
        .collect()
}
/// Reject end-on play even when a few horizontal runs are present.
pub fn horizontal_scale(tracks: &[Track]) -> Option<Scale> {
    let all: Vec<_> = tracks
        .iter()
        .flat_map(|t| runs(&points(t, -1., f64::INFINITY)))
        .collect();
    let long: Vec<_> = all
        .iter()
        .filter(|r| r.dx.max(r.vertical) >= 0.12)
        .collect();
    if long.len() < 40
        || long.iter().filter(|r| r.dx > 2. * r.vertical).count() * 10 < long.len() * 7
    {
        return None;
    }
    let moving: Vec<_> = all.iter().filter(|r| r.dx >= 0.05).collect();
    if moving.len() < 40 {
        return None;
    }
    let span = q(moving.iter().map(|r| r.dx).collect(), 0.9);
    let speed = q(
        moving
            .iter()
            .filter(|r| r.dx >= 0.3 * span)
            .map(|r| r.speed)
            .collect(),
        0.75,
    );
    Some(Scale { speed, span })
}
#[derive(Clone, Copy)]
struct Bounce {
    a: f64,
    b: f64,
    x: f64,
    dy: f64,
}
fn vertical(p: &[Point], span: f64, out: &mut Vec<Bounce>) {
    let mut first = 0;
    let mut direction = 0.;
    let ratio = 540. / 960.;
    let mut close = |s: &[Point]| {
        if s.len() < 3 {
            return;
        }
        let last = s[s.len() - 1];
        let dy = last[2] * ratio - s[0][2] * ratio;
        if last[0] > s[0][0]
            && (0.06 * span..=0.6 * span).contains(&dy.abs())
            && extent(s, 1) <= 0.5 * dy.abs()
        {
            out.push(Bounce {
                a: s[0][0],
                b: last[0],
                x: s.iter().map(|v| v[1]).sum::<f64>() / s.len() as f64,
                dy,
            });
        }
    };
    for i in 1..p.len() {
        let step = (p[i][2] - p[i - 1][2]) * ratio;
        let moving = step.abs() > 0.002;
        let turn = moving && direction * step < 0.;
        if turn || p[i][0] - p[i - 1][0] > 0.15 {
            close(&p[first..i]);
            first = i - usize::from(turn);
            direction = 0.;
        }
        if moving {
            direction = step;
        }
    }
    close(&p[first..]);
}
fn bursts(mut parts: Vec<Bounce>, span: f64) -> Vec<Bounce> {
    parts.sort_by(|a, b| a.a.total_cmp(&b.a));
    let mut result = vec![];
    let mut first = 0;
    for i in 1..=parts.len() {
        let last = parts[i - 1];
        if i < parts.len() {
            let next = parts[i];
            if next.a - last.b <= 0.35
                && next.dy * last.dy < 0.
                && (next.x - last.x).abs() <= 0.2 * span
            {
                continue;
            }
        }
        if i - first >= 3 {
            result.push(Bounce {
                b: last.b,
                ..parts[first]
            });
        }
        first = i;
    }
    result
}
struct Group {
    serve: Run,
    last: f64,
    weak: f64,
    toss: Option<f64>,
    drift: Option<f64>,
    lobs: Vec<f64>,
}
pub fn episodes(tracks: &[Track], lo: f64, hi: f64, scale: Scale) -> Vec<Episode> {
    let Scale { speed, span } = scale;
    let mut items = vec![];
    let mut parts = vec![];
    for t in tracks {
        let p = points(t, lo, hi);
        items.extend(runs(&p));
        vertical(&p, span, &mut parts);
    }
    items.sort_by(|a, b| a.a.total_cmp(&b.a).then(a.b.total_cmp(&b.b)));
    let prep = bursts(parts, span);
    let toss = |r: &Run| r.dy >= 0.29 * span && r.dy >= 1.5 * r.dx && r.dx < 0.4 * span;
    let tosses: Vec<_> = items.iter().filter(|r| toss(r)).collect();
    let tossed = |r: &Run, after: f64| {
        tosses
            .iter()
            .find(|t| {
                t.a >= r.a - 2.5 && t.a <= r.a && (t.y - r.x).abs() <= 0.29 * span && t.a > after
            })
            .map(|t| t.a)
    };
    let mut groups = vec![];
    let mut current: Option<Group> = None;
    for &r in &items {
        let idle = current.as_ref().is_none_or(|g| r.a - g.last > 3.);
        let strong = r.dx >= 0.29 * span
            && r.inside()
            && (r.speed >= 0.37 * speed
                || (idle && r.speed >= 0.21 * speed && tossed(&r, f64::NEG_INFINITY).is_some()));
        let weak = r.dx >= 0.06 * span && r.speed >= 0.11 * speed;
        if let Some(g) = current.as_mut() {
            if r.b - r.a >= 1.
                && r.speed < 0.33 * speed
                && r.dx >= 0.06 * span
                && r.a >= g.last - 0.05
            {
                g.drift = Some(r.b);
                continue;
            }
            if let Some(d) = g.drift {
                if strong && r.speed >= 0.64 * speed && r.a - d <= 0.5 {
                    g.drift = None;
                    g.weak = g.weak.max(r.a);
                } else if strong || r.a - d > 0.5 {
                    groups.push(current.take().unwrap());
                }
            }
        }
        if let Some(g) = current.as_mut() {
            let gap = r.a - g.last;
            if toss(&r) && (0.0..=0.8).contains(&(r.a - g.weak)) && gap <= 3. {
                g.weak = g.weak.max(r.b);
                g.lobs.push(r.a);
            }
            if strong {
                let restart = gap >= 1. && tossed(&r, g.last).is_some_and(|t| !g.lobs.contains(&t));
                if !restart && (gap <= 1.8 || (gap <= 3. && r.a - g.weak <= 0.8)) {
                    g.last = g.last.max(r.b);
                    g.weak = g.weak.max(g.last);
                    continue;
                }
            } else if weak {
                if r.a - g.weak <= 0.8 && gap <= 3. {
                    g.weak = g.weak.max(r.b);
                }
                continue;
            }
        }
        if !strong {
            continue;
        }
        let t = tossed(&r, f64::NEG_INFINITY);
        if t.is_none()
            && (r.speed < 0.64 * speed
                || items.iter().any(|p| {
                    !p.inside() && p.dx >= 0.29 * span && (0.0..=1.5).contains(&(r.a - p.b))
                }))
        {
            continue;
        }
        if let Some(g) = current.replace(Group {
            serve: r,
            last: r.b,
            weak: r.b,
            toss: t,
            drift: None,
            lobs: vec![],
        }) {
            groups.push(g);
        }
    }
    groups.extend(current);
    let mut floor = lo;
    let mut out = vec![];
    for g in groups {
        let r = g.serve;
        let mut first = r.a;
        let mut t = g.toss;
        if t.is_none() {
            let mut direction = r.y > r.x;
            let mut reversed = false;
            let mut lead = None;
            let mut time = first;
            for p in items
                .iter()
                .rev()
                .filter(|p| p.b <= r.a + 1e-6 && p.a >= floor)
            {
                if time - p.b > 0.8 {
                    break;
                }
                if p.dx < 0.08 * span || p.speed < 0.11 * speed || !p.inside() {
                    continue;
                }
                let way = p.y > p.x;
                reversed |= way != direction;
                direction = way;
                lead = Some(p);
                time = p.a;
            }
            if let Some(p) = lead.filter(|_| reversed) {
                first = p.a;
                t = tossed(p, floor);
            }
        }
        let serve = t.unwrap_or(first);
        let mut start = floor.max(t.map_or(first - 1., |a| a - 1.2));
        let middle = (r.x + r.y) / 2.;
        let bounce = prep.iter().find(|p| {
            p.a >= floor
                && p.b >= serve - 8.
                && p.b <= serve
                && (p.x - middle) * (r.x - middle) > 0.
        });
        if let Some(p) = bounce {
            start = floor.max(start.min(p.a - 0.2));
        }
        let end = hi.min(g.last + 0.8);
        if end - start < 0.2 {
            continue;
        }
        if t.is_none()
            && bounce.is_none()
            && items
                .iter()
                .filter(|p| p.a >= first - 1e-6 && p.a < end && p.dx >= 0.12 * span)
                .nth(1)
                .is_none()
        {
            continue;
        }
        out.push(Episode {
            start,
            end,
            reason: if hi - g.last < 1.8 { "" } else { "stroke_gap" },
            first,
            prep: bounce.is_some(),
        });
        floor = end;
    }
    out
}
