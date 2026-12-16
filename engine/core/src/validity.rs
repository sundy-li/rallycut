//! Side-view dead-ball evidence. Missing geometry never implies a fault.
use crate::rallies::{rounded, Dead, Event};
use serde_json::{json, Value};
type P = [f64; 4];
#[derive(Clone, Copy)]
struct Table {
    l: f64,
    t: f64,
    r: f64,
    b: f64,
    w: f64,
    h: f64,
    mid: f64,
    side: bool,
}
impl Table {
    fn half(self, x: f64) -> f64 {
        if x < self.mid - self.w * 0.025 {
            -1.
        } else if x > self.mid + self.w * 0.025 {
            1.
        } else {
            0.
        }
    }
}
struct Pending {
    end: f64,
    due: f64,
    point: P,
    reason: &'static str,
    confidence: f64,
    signals: &'static [&'static str],
    origin: f64,
    contact: f64,
}
#[derive(Default)]
struct Flight {
    side: f64,
    crossings: usize,
    cross: bool,
    surface: bool,
    bounced: bool,
    direction: f64,
}
#[derive(Default)]
pub struct Validity {
    table: Option<Table>,
    net: Vec<f64>,
    flight: Flight,
    history: Vec<P>,
    context: Vec<P>,
    pending: Option<Pending>,
    waiting: bool,
    pub events: Vec<Value>,
    pub dead: Vec<Dead>,
}
fn span(p: &[P], i: usize) -> f64 {
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for a in p {
        lo = lo.min(a[i]);
        hi = hi.max(a[i]);
    }
    hi - lo
}
fn reset(p: &mut Vec<P>, point: P, max: usize) {
    p.push(point);
    let n = p
        .partition_point(|q| point[0] - q[0] > 2.2)
        .max(p.len().saturating_sub(max));
    p.drain(..n);
}
fn event(
    kind: &str,
    time: f64,
    now: f64,
    p: P,
    reason: &str,
    confidence: f64,
    signals: &[&str],
) -> Value {
    json!({"type":kind,"time":rounded(time,6),"confirmed_at":rounded(now.max(time),6),"reason":reason,"confidence":confidence,"signals":signals,"x":rounded(p[1],6),"y":rounded(p[2],6)})
}
impl Validity {
    pub fn bind(&mut self, bounds: Option<P>, net: &[f64], method: &str, cut: Option<f64>) {
        if let Some(t) = cut {
            if self.waiting {
                let d = self.dead.last_mut().unwrap();
                d.end = t.max(d.start);
                d.resume_reason = Some("camera_cut".into());
                self.waiting = false;
            }
        }
        self.table = bounds.and_then(|[l, t, r, b]| {
            let w = r - l;
            let h = b - t;
            (w > 0. && h > 0.).then_some(Table {
                l,
                t,
                r,
                b,
                w,
                h,
                mid: (l + r) / 2.,
                side: method == "side-color-rim" && w / h > 4.,
            })
        });
        self.net = net.to_vec();
        self.history.clear();
        self.context.clear();
        self.pending = None;
        self.flight = Flight::default();
    }
    fn net_at(&self, x: f64, w: f64) -> Option<(f64, f64)> {
        match self.net.as_slice() {
            [mid, t, b] if (x - mid).abs() <= w * 0.07 => Some((*t, *b)),
            [l, lt, lb, r, rt, rb] if *l <= x && x <= *r && r > l => {
                let k = (x - l) / (r - l);
                Some((lt + (rt - lt) * k, lb + (rb - lb) * k))
            }
            _ => None,
        }
    }
    fn confirm(&mut self, t: f64) {
        if let Some(p) = self.pending.as_ref() {
            if self.waiting || t < p.due || self.dead.last().is_some_and(|d| p.end - d.start < 0.35)
            {
                return;
            }
            self.events.push(event(
                "dead_ball",
                p.end,
                t,
                p.point,
                p.reason,
                p.confidence,
                p.signals,
            ));
            self.dead.push(Dead {
                start: p.end,
                end: p.end,
                resume_reason: None,
                event: Event {
                    time: rounded(p.end, 6),
                    reason: p.reason.into(),
                    confidence: p.confidence,
                },
            });
            self.waiting = true;
            self.pending = None;
            self.history.clear();
            self.context.clear();
            self.flight = Flight::default();
        }
    }
    fn restart(&mut self, start: f64, p: P, reason: &str) {
        let d = self.dead.last_mut().unwrap();
        d.end = start.max(d.start);
        self.events.push(event(
            "restart",
            d.end,
            p[0],
            p,
            reason,
            0.72,
            &["new_live_ball_evidence", "dead_return_not_reused"],
        ));
        self.waiting = false;
        self.pending = None;
        self.flight = Flight::default();
    }
    pub fn finish(&mut self, end: f64) {
        if let Some(p) = &self.pending {
            self.confirm(end.min(p.due));
        }
        if self.waiting {
            self.dead.last_mut().unwrap().end = end;
        }
    }
    pub fn observe(&mut self, t: f64, raw: &[[f64; 3]]) {
        let Some(g) = self.table else {
            return;
        };
        let (w, h) = (g.w, g.h);
        let candidates = raw.iter().filter(|p| {
            p[2] >= 0.7
                && p[1] <= g.b + 0.07
                && p[0] >= g.l - 0.2
                && p[0] <= g.r + 0.2
                && p.iter().all(|v| v.is_finite())
        });
        if let Some(p) = &self.pending {
            if candidates.clone().any(|a| match p.reason {
                "net_drop_same_side" => (a[0] - p.contact) * (-p.origin) > w * 0.06,
                "held_after_flight" => {
                    (a[0] - p.point[1]).abs() > w * 0.04 || (a[1] - p.point[2]).abs() > h * 0.14
                }
                "below_table_stopped" => {
                    a[1] < g.b - h * 0.04
                        || self.history.last().is_some_and(|old| {
                            t - old[0] < 0.15 && (a[0] - old[1]).abs() > w * 0.08
                        })
                }
                _ => false,
            }) {
                self.pending = None;
            }
        }
        self.confirm(t);
        let old = self.history.last().copied();
        let cost = |a: &[f64; 3]| {
            if let Some(p) = old.filter(|p| t - p[0] < 0.15) {
                ((a[0] - p[1]) / w).hypot((a[1] - p[2]) / w) - a[2] * 0.02
            } else {
                -a[2]
            }
        };
        let Some(&[x, y, s]) = candidates.min_by(|a, b| cost(a).total_cmp(&cost(b))) else {
            return;
        };
        let p = [t, x, y, s];
        let contiguous = old.filter(|q| t > q[0] && t - q[0] < 0.15);
        if contiguous.is_none() {
            self.history.clear();
            self.flight = Flight::default();
        }
        reset(&mut self.history, p, 180);
        reset(&mut self.context, p, 240);
        let pts = &self.history;
        let f = &mut self.flight;
        let side = g.half(x);
        if side != 0. {
            if f.side != 0. && side != f.side {
                f.crossings += 1;
                f.cross = true;
                f.surface = false;
                f.bounced = false;
            }
            f.side = side;
        }
        if f.cross && (g.t + h * 0.02..=g.b - h * 0.08).contains(&y) {
            f.surface = true;
        }
        let dx = contiguous.map_or(0., |a| x - a[1]);
        if dx.abs() > w * 0.003 {
            let dir = dx.signum();
            if f.direction != 0. && dir != f.direction && (x - g.mid).abs() > w * 0.35 {
                f.cross = false;
                f.surface = false;
                f.bounced = false;
            }
            f.direction = dir;
        }
        if let [.., a, b, _] = pts.as_slice() {
            if b[2] - a[2] > h * 0.025
                && b[2] - y > h * 0.025
                && b[1] > g.l + w * 0.02
                && b[1] < g.r - w * 0.02
                && b[2] > g.t + h * 0.08
                && b[2] < g.b - h * 0.08
            {
                f.bounced = true;
                let half = g.half(b[1]);
                if self.waiting && f.crossings == 0 && half * dx < 0. {
                    let cutoff = self
                        .context
                        .windows(2)
                        .filter(|v| {
                            v[1][0] < b[0] - 0.05
                                && v[1][0] - v[0][0] < 0.15
                                && (v[1][1] - v[0][1]) * half > w * 0.04
                        })
                        .map(|v| v[1][0])
                        .next_back()
                        .unwrap_or(-1.);
                    let start = self
                        .context
                        .iter()
                        .find(|a| a[0] >= b[0] - 1.15 && a[0] > cutoff && g.half(a[1]) == half)
                        .map_or(b[0], |a| a[0]);
                    self.restart(start, p, "serve_own_half_bounce");
                    return;
                }
            }
        }
        let active = |rows: &[P]| rows.len() >= 3 && span(rows, 1) > w * 0.07;
        if self.waiting {
            if f.crossings >= 2 && f.bounced && active(pts) {
                self.restart(pts[0][0], p, "reciprocal_play_after_occlusion");
            }
            return;
        }
        if !g.side || pts.len() < 3 || self.pending.is_some() {
            return;
        }
        let hold = &pts[pts.partition_point(|a| t - a[0] > 0.35)..];
        if hold.len() >= 5
            && t - hold[0][0] >= 0.28
            && (x - g.mid).abs() > w * 0.4
            && span(hold, 1) < w * 0.025
            && span(hold, 2) < h * 0.08
            && self
                .context
                .iter()
                .find(|a| a[0] >= t - 1. && a[0] < t - 0.35)
                .is_some_and(|a| (x - a[1]) * (x - g.mid).signum() > w * 0.1)
        {
            self.pending = Some(Pending {
                end: hold[0][0],
                due: t + 0.22,
                point: p,
                reason: "held_after_flight",
                confidence: 0.70,
                signals: &[
                    "fast_incoming_flight",
                    "player_end_zone",
                    "sustained_low_motion",
                ],
                origin: 0.,
                contact: 0.,
            });
            return;
        }
        let threshold = g.b + h * 0.18;
        if y > threshold {
            let low: Vec<_> = pts
                .iter()
                .copied()
                .filter(|a| t - a[0] <= 0.6 && a[2] > threshold)
                .collect();
            if low.len() >= 3
                && t - low[0][0] >= 0.18
                && span(&low, 2) < h * 0.12
                && span(&low, 1) < w * 0.08
            {
                let before: Vec<_> = pts
                    .iter()
                    .copied()
                    .filter(|a| a[0] >= low[0][0] - 0.65 && a[0] < low[0][0] && a[2] <= threshold)
                    .collect();
                if let [.., a, b] = before.as_slice() {
                    if low[0][0] - b[0] < 0.2 && b[2] - a[2] > h * 0.05 && active(&before) {
                        self.pending = Some(Pending {
                            end: low[0][0] + 0.04,
                            due: t + 0.2,
                            point: p,
                            reason: "below_table_stopped",
                            confidence: 0.76,
                            signals: &[
                                "descending_from_table",
                                "below_table_plane",
                                "sustained_low_band",
                                "slowed_after_flight",
                                "no_fast_recovery",
                            ],
                            origin: 0.,
                            contact: 0.,
                        });
                        return;
                    }
                }
            }
        }
        if !active(hold) {
            return;
        }
        if f.cross
            && !f.surface
            && !f.bounced
            && y < g.t - h * 0.04
            && contiguous.is_some_and(|a| {
                (x > g.r + w * 0.025 && a[1] > g.r && dx > w * 0.006)
                    || (x < g.l - w * 0.025 && a[1] < g.l && dx < -w * 0.006)
            })
        {
            self.pending = Some(Pending {
                end: t + 0.04,
                due: t + 0.24,
                point: p,
                reason: "out_without_table_bounce",
                confidence: 0.83,
                signals: &[
                    "crossed_table_midline",
                    "beyond_target_end",
                    "above_table",
                    "no_target_table_contact",
                ],
                origin: 0.,
                contact: 0.,
            });
            return;
        }
        let Some((_, bottom)) = self.net_at(x, w) else {
            return;
        };
        let approach = &pts[pts.partition_point(|a| t - a[0] > 0.45)..];
        if approach.len() < 5 {
            return;
        }
        let entered = |a: &P| {
            self.net_at(a[1], w)
                .is_some_and(|(lo, hi)| a[2] >= lo && a[2] <= hi + h * 0.2)
        };
        let Some(c) = approach.iter().find(|a| entered(a)) else {
            return;
        };
        let incoming = c[1] - approach[0][1];
        let origin = -incoming.signum();
        if incoming.abs() > w * 0.02
            && approach.iter().any(|a| a[0] >= c[0] + 0.12 && entered(a))
            && approach
                .iter()
                .filter(|a| a[0] >= c[0])
                .all(|a| (a[1] - c[1]) * (-origin) <= w * 0.025)
            && y - c[2] > h * 0.12
            && (x - c[1]).abs() < w * 0.04
            && ((x - c[1]) * origin > w * 0.005 || y > bottom + h * 0.05)
        {
            self.pending = Some(Pending {
                end: t,
                due: t + 0.18,
                point: p,
                reason: "net_drop_same_side",
                confidence: 0.72,
                origin,
                contact: c[1],
                signals: &[
                    "calibrated_net_band",
                    "same_side_drop",
                    "horizontal_stall",
                    "no_through_crossing",
                ],
            });
        }
    }
}
