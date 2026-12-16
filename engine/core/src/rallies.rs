//! Final source-time scoring. No edit padding or audio-only rallies.
use crate::{
    activity::{self, Segment},
    tracking::Track,
};
use serde::Deserialize;
use serde_json::{json, Value};
type Point = [f64; 4];
#[derive(Clone, Deserialize)]
pub struct Event {
    pub time: f64,
    pub reason: String,
    pub confidence: f64,
}
#[derive(Deserialize, Clone)]
pub struct Dead {
    pub start: f64,
    pub end: f64,
    pub event: Event,
    pub resume_reason: Option<String>,
}
#[derive(Deserialize)]
pub struct Analysis {
    pub duration: f64,
    pub segments: Vec<Segment>,
    pub cuts: Vec<f64>,
    pub exclusions: Vec<Dead>,
    pub impacts: Vec<f64>,
    pub gap: f64,
}
#[derive(Clone)]
struct Stop {
    at: f64,
    event: Event,
}
struct Window<'a> {
    lo: f64,
    hi: f64,
    begin: &'a str,
    stop: Option<Stop>,
    frame: bool,
}
pub(crate) fn rounded(x: f64, n: usize) -> f64 {
    format!("{x:.n$}").parse().unwrap()
}
fn trim(group: &[Point], bounds: Option<Point>) -> &[Point] {
    if group.len() < 3 {
        return group;
    }
    let (step, speed, bottom) = bounds.map_or((0.18, 0.35, f64::INFINITY), |[l, t, r, b]| {
        let w = (r - l) * 960.;
        (
            (w * 0.2).max(0.13),
            (w * 0.6).max(0.32),
            b * 540. + (b * 540. - t * 540.) * 0.05,
        )
    });
    let mut last = None;
    let mut idle = None;
    let mut left = 0;
    let mut right = 0;
    for (i, p) in group.iter().enumerate() {
        while p[0] - group[left][0] > 0.175 {
            left += 1;
        }
        while right < group.len() && group[right][0] - p[0] <= 0.175 {
            right += 1;
        }
        let mut n = 0;
        let mut path = 0.;
        let mut first = 0.;
        let mut prev: Option<&Point> = None;
        for a in group[left..right].iter().filter(|a| a[2] <= bottom) {
            n += 1;
            if let Some(b) = prev {
                let dt = a[0] - b[0];
                let dist = (a[1] - b[1]).hypot(a[2] - b[2]);
                if dt > 0. && dt <= 0.16 && dist <= step {
                    path += dist;
                }
            } else {
                first = a[0];
            }
            prev = Some(a);
        }
        if n >= 3 && prev.unwrap()[0] - first >= 0.1 && path / (prev.unwrap()[0] - first) >= speed {
            last = Some(i);
            idle = None;
        } else if let Some(end) = last {
            let start = *idle.get_or_insert(i);
            if p[0] - group[start][0] >= 0.8 * 0.75 && p[0] < group[start][0] + 0.8 {
                return &group[..=end];
            }
            if p[0] >= group[start][0] + 0.8 {
                idle = Some((start + 1..=i).find(|&j| p[0] < group[j][0] + 0.8).unwrap());
                if p[0] - group[idle.unwrap()][0] >= 0.8 * 0.75 {
                    return &group[..=end];
                }
            }
        }
    }
    group
}
struct Rally {
    a: f64,
    b: f64,
    score: f64,
    confidence: f64,
    hits: usize,
    start: String,
    end: Option<Event>,
    bridged: bool,
}
impl Rally {
    fn json(self, id: usize) -> Value {
        let mut v = json!({"id":format!("visual-{id:05}"),"start":self.a,"end":self.b,"score":self.score,"confidence":self.confidence,"evidence":"visual","selected":true,"edited":false});
        if self.hits > 0 || self.bridged {
            v["audio_hits"] = json!(self.hits);
        }
        if self.bridged {
            v["bridged"] = json!(true);
        }
        if !self.start.is_empty() {
            v["boundary_before"] = json!(true);
            v["start_reason"] = json!(self.start);
        }
        if let Some(e) = self.end {
            v["end_reason"] = json!(e.reason);
            v["end_event_time"] = json!(e.time);
            v["end_confidence"] = json!(e.confidence);
        }
        v
    }
}
impl Analysis {
    fn windows(&self, tracks: &[Track]) -> (bool, Vec<Window<'_>>) {
        let (view, activity) = activity::intervals(tracks, &self.segments, self.duration);
        let mut start: f64 = 0.;
        let mut reason = "activity";
        let mut out = vec![];
        for dead in self.exclusions.iter().map(Some).chain([None]) {
            let hi = dead.map_or(self.duration, |d| d.start);
            for a in &activity {
                let left = start.max(a.start);
                let right = hi.min(a.end);
                if right <= left || dead.is_some() && right <= a.first.unwrap_or(a.start) {
                    continue;
                }
                let mut begin = if !a.begin.is_empty() && a.start >= start {
                    a.begin
                } else {
                    reason
                };
                let mut stop = dead.filter(|_| hi <= a.end).map(|d| Stop {
                    at: d.start,
                    event: d.event.clone(),
                });
                if stop.is_none() && !a.reason.is_empty() && a.end <= hi {
                    stop = Some(Stop {
                        at: a.end,
                        event: Event {
                            reason: a.reason.into(),
                            time: a.end,
                            confidence: 0.6,
                        },
                    });
                }
                if begin == "activity" && self.cuts.iter().any(|&t| (t - left).abs() < 1e-6) {
                    begin = "camera_cut";
                }
                let mut lo = left;
                for &t in self.cuts.iter().filter(|&&t| t > left && t < right) {
                    if t <= lo {
                        continue;
                    }
                    out.push(Window {
                        lo,
                        hi: t,
                        begin,
                        stop: Some(Stop {
                            at: t,
                            event: Event {
                                time: t,
                                reason: "camera_cut".into(),
                                confidence: 0.,
                            },
                        }),
                        frame: a.frame,
                    });
                    lo = t;
                    begin = "camera_cut";
                }
                out.push(Window {
                    lo,
                    hi: right,
                    begin,
                    stop,
                    frame: a.frame,
                });
            }
            if let Some(d) = dead {
                start = d.end;
                reason = d.resume_reason.as_deref().unwrap_or("serve_restart");
            }
        }
        (view, out)
    }
    pub fn score(&self, tracks: &[Track]) -> Vec<Value> {
        let (view, windows) = self.windows(tracks);
        let mut observations: Vec<_> = tracks
            .iter()
            .flat_map(|t| t.points.iter().copied())
            .collect();
        observations.sort_unstable_by(|a, b| a.partial_cmp(b).unwrap());
        let mut floor: f64 = 0.;
        let mut all: Vec<Rally> = vec![];
        for w in windows {
            let lo = w.lo;
            let hi = w.hi;
            let from = observations.partition_point(|p| p[0] < lo);
            let to = observations.partition_point(|p| p[0] < hi);
            let bounds = self
                .segments
                .iter()
                .rev()
                .find(|s| s.start <= lo && lo < s.end)
                .filter(|s| !view || s.method == "side-color-rim")
                .and_then(Segment::rect);
            let mut visual = vec![];
            let mut brief = vec![];
            for (index, group) in observations[from..to]
                .chunk_by(|a, b| b[0] - a[0] <= 1.15)
                .enumerate()
            {
                let g = trim(group, bounds);
                let first = g[0][0];
                let last = g[g.len() - 1][0];
                let dt = last - first;
                let bins = g
                    .chunk_by(|a, b| (a[0] * 5.) as i64 == (b[0] * 5.) as i64)
                    .count();
                let regular = if index == 0 {
                    dt >= 0.35 && g.len() >= 4 && bins >= 2
                } else {
                    dt >= 1. && g.len() >= 8 && bins >= 4
                };
                if !regular && (w.stop.is_none() || dt < 0.2 || g.len() < 3 || bins < 2) {
                    continue;
                }
                let a = (first - 1.6).max(0.);
                let b = (last + 0.55).min(self.duration);
                let confidence = rounded(
                    (0.3 + (bins as f64 / (dt * 5.).max(1.) * 0.35).min(0.35)
                        + (g.len() as f64 / 100.).min(0.2))
                    .min(0.85),
                    3,
                );
                let score = rounded(((b - a) / 20. * 70. + bins.min(30) as f64).min(100.), 1);
                let a = rounded(a, 6);
                let b = rounded(b, 6);
                let hits = self
                    .impacts
                    .iter()
                    .filter(|&&t| t >= lo && t < hi && t >= a - 0.15 && t <= b + 0.15)
                    .count();
                let r = Rally {
                    a,
                    b,
                    score,
                    confidence,
                    hits,
                    start: String::new(),
                    end: None,
                    bridged: false,
                };
                if regular {
                    visual.push(r);
                } else if b >= hi - 0.7 && hi.min(b) - lo.max(a) < 1. {
                    brief.push(r);
                }
            }
            for r in brief {
                if !visual.iter().any(|v| v.a <= r.a && v.b >= r.b) {
                    visual.push(r);
                }
            }
            let mut prev = floor.max(if w.begin == "serve_restart" {
                lo - 1.6
            } else {
                lo
            });
            visual.retain_mut(|r| {
                r.a = rounded(prev.max(r.a), 6);
                r.b = rounded(r.b.min(hi), 6);
                if r.b - r.a < 0.04 {
                    return false;
                }
                prev = r.b;
                true
            });
            if visual.is_empty() {
                continue;
            }
            if w.frame {
                let a = visual[0].a;
                let b = visual.last().unwrap().b;
                let mut main = visual
                    .into_iter()
                    .rev()
                    .max_by(|a, b| (a.b - a.a).total_cmp(&(b.b - b.a)))
                    .unwrap();
                main.a = a;
                main.b = if b < hi - 0.8 - 1e-6 {
                    rounded(hi, 6)
                } else {
                    b
                };
                visual = vec![main];
            }
            if matches!(
                w.begin,
                "serve_restart" | "camera_cut" | "live_ball_evidence" | "serve_prep"
            ) {
                visual[0].start = w.begin.into();
            }
            let tail = visual.last_mut().unwrap();
            if let Some(stop) = w.stop.filter(|s| tail.b >= s.at - 0.9) {
                tail.end = Some(stop.event);
            }
            floor = floor.max(tail.b);
            for r in visual {
                if let Some(p) = all.last_mut() {
                    let gap = r.a - p.b;
                    if gap >= 0.
                        && gap <= self.gap
                        && p.end.is_none()
                        && r.start != "camera_cut"
                        && !self.exclusions.iter().any(|d| d.start < r.a && d.end > p.b)
                        && !self.cuts.iter().any(|&t| p.b < t && t < r.a)
                    {
                        p.b = r.b;
                        p.score = p.score.max(r.score);
                        p.confidence = p.confidence.max(r.confidence);
                        p.hits += r.hits;
                        p.bridged = true;
                        p.end = r.end;
                        continue;
                    }
                }
                all.push(r);
            }
        }
        all.into_iter()
            .enumerate()
            .map(|(i, r)| r.json(i + 1))
            .collect()
    }
}
