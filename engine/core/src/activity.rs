//! Visual activity evidence, independent of dead-ball adjudication.
use crate::{serves, tracking::Track, transits};
use serde::{Deserialize, Serialize};
#[derive(Debug, Deserialize, Clone)]
pub struct Segment {
    pub start: f64,
    pub end: f64,
    pub method: String,
    pub bounds: Vec<f64>,
}
impl Segment {
    pub fn rect(&self) -> Option<[f64; 4]> {
        let b: [f64; 4] = self.bounds.as_slice().try_into().ok()?;
        (b[2] > b[0] && b[3] > b[1]).then_some(b)
    }
    fn side(&self) -> bool {
        self.rect()
            .is_some_and(|b| transits::side_view(&self.method, b))
    }
    fn perspective(&self) -> bool {
        self.method == "perspective-rims" && self.rect().is_some()
    }
}
#[derive(Debug, Serialize)]
pub struct Activity {
    pub start: f64,
    pub end: f64,
    pub begin: &'static str,
    pub reason: &'static str,
    pub first: Option<f64>,
    pub frame: bool,
}
impl Activity {
    fn plain(start: f64, end: f64) -> Self {
        Self {
            start,
            end,
            begin: "",
            reason: "",
            first: None,
            frame: false,
        }
    }
}
type P = [f64; 4];
fn span(rows: &[P], axis: usize) -> f64 {
    let mut min = f64::INFINITY;
    let mut max = f64::NEG_INFINITY;
    for p in rows {
        min = min.min(p[axis]);
        max = max.max(p[axis]);
    }
    max - min
}
fn median_speed(rows: &[P]) -> Option<f64> {
    let mut v: Vec<_> = rows
        .windows(2)
        .filter_map(|a| {
            let dt = a[1][0] - a[0][0];
            (dt > 0.).then(|| (a[1][1] - a[0][1]).abs() / dt)
        })
        .collect();
    if v.is_empty() {
        return None;
    }
    v.sort_unstable_by(f64::total_cmp);
    Some((v[(v.len() - 1) / 2] + v[v.len() / 2]) / 2.)
}
fn perspective(input: &[P], b: [f64; 4], lo: f64, hi: f64) -> Vec<Activity> {
    let [l, top, r, bottom] = b;
    let w = r - l;
    let h = bottom - top;
    let pts: Vec<_> = input
        .iter()
        .copied()
        .filter(|&[t, x, y, _]| {
            t >= lo
                && t < hi
                && (l - w * 0.25..=r + w * 0.25).contains(&x)
                && (top - h * 1.8..=bottom + h * 0.35).contains(&y)
        })
        .collect();
    let mut history = 0;
    let mut flight = 0;
    let mut pivot: Option<(P, i32)> = None;
    let mut transit: Option<(f64, f64, i32)> = None;
    let mut active = None;
    let mut pending = None;
    let mut continuous = lo;
    let mut first_fast = None;
    let mut seed_end = -1.;
    let mut out = vec![];
    let mut emit = |start: f64, end: f64, reason: &'static str| {
        if end - start >= 0.2 {
            out.push(Activity {
                begin: "live_ball_evidence",
                reason,
                ..Activity::plain(start, end)
            });
        }
    };
    let inside = |x: f64| (l - w * 0.18..=r + w * 0.18).contains(&x);
    for (i, &p) in pts.iter().enumerate() {
        let [t, x, y, _] = p;
        if i > 0 {
            let prev = pts[i - 1][0];
            if t - prev > 0.5 {
                continuous = t;
                first_fast = None;
            }
            if t - prev > 0.8 {
                if let Some(start) = active.take() {
                    emit(start, hi.min(prev + 0.12), "activity_gap");
                }
                pending = None;
                history = i;
                pivot = None;
                transit = None;
            }
        }
        while t - pts[flight][0] > 3. {
            flight += 1;
        }
        while t - pts[history][0] > 0.95 {
            history += 1;
        }
        let hist = &pts[history..=i];
        let mut seed = None;
        let recent: Vec<_> = hist
            .iter()
            .copied()
            .filter(|a| {
                inside(a[1])
                    && ((x < l + w * 0.27 && a[1] < l + w * 0.27)
                        || (x > r - w * 0.27 && a[1] > r - w * 0.27))
            })
            .collect();
        if recent.len() >= 6
            && (0.25..=0.95).contains(&(recent.last().unwrap()[0] - recent[0][0]))
            && recent.windows(2).all(|a| a[1][0] - a[0][0] < 0.3)
        {
            let apex = (0..recent.len())
                .min_by(|&a, &b| recent[a][2].total_cmp(&recent[b][2]))
                .unwrap();
            let launch = (0..apex)
                .rev()
                .find(|&j| {
                    (j == 0 || recent[j][2] >= recent[j - 1][2]) && recent[j][2] > recent[j + 1][2]
                })
                .unwrap_or(0);
            let a = recent[launch];
            let b = recent[apex];
            if inside(x)
                && apex > 0
                && apex + 1 < recent.len()
                && a[2] - b[2] > h * 0.35
                && y - b[2] > h * 0.12
                && b[2] < top - h * 0.25
                && span(&recent, 1) < w * 0.4
            {
                seed = Some(a[0]);
            }
        }
        let toss = seed.is_some();
        let mut fast = false;
        if inside(x) && y >= top - h * 0.35 {
            let zone = if x < l + w * 0.3 {
                -1
            } else if x > r - w * 0.3 {
                1
            } else {
                0
            };
            if zone != 0 {
                if let Some((a, z)) = pivot {
                    let dt = t - a[0];
                    if zone != z && dt > 0. && dt <= 0.65 && (x - a[1]).abs() >= w * 0.4 {
                        fast = true;
                        first_fast.get_or_insert(a[0]);
                        if let Some((start, end, old)) = transit {
                            if old != zone && a[0] - end < 2.5 {
                                seed = Some(seed.map_or(start, |s| s.min(start)));
                            }
                        }
                        transit = Some((a[0], t, zone));
                    }
                }
                pivot = Some((p, zone));
            }
        }
        if active.is_none() {
            if let Some(mut s) = seed {
                if let Some(f) = first_fast.filter(|&f| f >= continuous && t - f < 3.) {
                    let prior: Vec<_> = pts[flight..=i]
                        .iter()
                        .copied()
                        .filter(|p| p[0] >= f && p[0] < s)
                        .collect();
                    if !toss || span(&prior, 2) > h * 0.3 {
                        s = s.min(f);
                    }
                }
                active = Some(lo.max(s - 0.12));
                seed_end = t;
                pending = None;
            }
        }
        if let Some(start) = active {
            let recent = |age: f64| &hist[hist.partition_point(|p| t - p[0] > age)..];
            let recovery = recent(0.18);
            let resumed = pending.is_some()
                && recovery.len() >= 4
                && t - recovery[0][0] >= 0.08
                && (x - recovery[0][1]).abs() > w * 0.08
                && median_speed(recovery).is_some_and(|v| v > w * 0.85);
            if fast || seed.is_some() || resumed {
                seed_end = t;
                pending = None;
            }
            let slow = recent(0.6);
            if pending.is_none()
                && t - seed_end > 0.25
                && slow.len() >= 8
                && t - slow[0][0] >= 0.5
                && slow
                    .iter()
                    .all(|p| (top - h * 0.3..=bottom + h * 0.3).contains(&p[2]))
                && span(slow, 2) < h * 0.65
                && span(slow, 1) < w * 0.3
                && x > l + w * 0.25
                && x < r - w * 0.2
                && median_speed(slow).is_some_and(|v| v < w * 0.85)
            {
                pending = Some(t + 0.3);
            }
            if pending.is_some_and(|deadline| t >= deadline) {
                emit(start, t.min(hi), "ball_settled");
                active = None;
                pending = None;
                history = i + 1;
                pivot = None;
                transit = None;
                first_fast = None;
            }
        }
    }
    if let (Some(start), Some(last)) = (active, pts.last()) {
        if hi - last[0] > 0.8 {
            emit(start, hi.min(last[0] + 0.12), "activity_gap");
        } else {
            emit(start, hi, "");
        }
    }
    out
}

pub fn intervals(tracks: &[Track], segments: &[Segment], limit: f64) -> (bool, Vec<Activity>) {
    let scale = if limit > 0. && segments.iter().any(|s| !s.side()) {
        serves::horizontal_scale(tracks)
    } else {
        None
    };
    if scale.is_none() && !segments.iter().any(|s| s.side() || s.perspective()) {
        return (false, vec![Activity::plain(0., limit)]);
    }
    let mut points = vec![];
    if scale.is_none() && segments.iter().any(Segment::perspective) {
        points.extend(
            tracks
                .iter()
                .flat_map(|t| &t.points)
                .map(|p| [p[0], p[1] / 960., p[2] / 540., p[3]]),
        );
        points.sort_by(|a, b| a[0].total_cmp(&b[0]).then(b[3].total_cmp(&a[3])));
        points.dedup_by(|a, b| a[0] == b[0]);
    }
    let mut out: Vec<Activity> = vec![];
    let mut pieces = segments
        .iter()
        .filter(|s| s.start < s.end.min(limit))
        .peekable();
    while let Some(s) = pieces.next() {
        let lo = s.start;
        let mut hi = s.end.min(limit);
        if s.side() {
            out.extend(
                transits::episodes(tracks, &s.method, s.rect().unwrap(), lo, hi)
                    .into_iter()
                    .map(|e| Activity {
                        start: e.start,
                        end: e.end,
                        reason: e.reason,
                        first: Some(e.first),
                        begin: "live_ball_evidence",
                        frame: false,
                    }),
            );
        } else if let Some(scale) = scale {
            while let Some(next) = pieces.next_if(|n| !n.side() && (n.start - hi).abs() < 1e-6) {
                hi = next.end.min(limit);
            }
            out.extend(
                serves::episodes(tracks, lo, hi, scale)
                    .into_iter()
                    .map(|e| Activity {
                        start: e.start,
                        end: e.end,
                        reason: e.reason,
                        first: Some(e.first),
                        begin: if e.prep {
                            "serve_prep"
                        } else {
                            "live_ball_evidence"
                        },
                        frame: true,
                    }),
            );
        } else if s.perspective() {
            out.extend(perspective(&points, s.rect().unwrap(), lo, hi));
        } else if let Some(prev) = out
            .last_mut()
            .filter(|p| p.begin.is_empty() && (p.end - lo).abs() < 1e-6)
        {
            prev.end = hi;
        } else {
            out.push(Activity::plain(lo, hi));
        }
    }
    (scale.is_some(), out)
}
