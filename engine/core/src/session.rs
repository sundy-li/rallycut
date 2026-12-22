//! Host-neutral incremental analysis. One observation per scored frame, with immutable geometry.
use crate::{
    activity::Segment,
    hotspots::Hotspots,
    play_area::off_play_tracks,
    rallies::{rounded, Analysis},
    tracking::{Track, Tracker},
    validity::Validity,
};
use anyhow::{ensure, Result};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Default, Deserialize, PartialEq, Clone)]
pub struct Geometry {
    pub shot: usize,
    pub start: f64,
    pub bounds: Vec<f64>,
    pub net: Vec<f64>,
    pub method: String,
}
#[derive(Default)]
pub struct Session {
    tracker: Tracker,
    accepted: Vec<Track>,
    validity: Validity,
    segments: Vec<Segment>,
    previous: Option<Geometry>,
    last: Option<f64>,
    detected: usize,
    count: usize,
    // Opt-in (RALLYCUT_HOTSPOTS=1): drop candidates at spots that keep firing. Read on the first frame.
    hotspots: Option<Option<Hotspots>>,
}
impl Session {
    pub fn preview(&self, duration: f64, cuts: Vec<f64>) -> Vec<Value> {
        let mut segments = self.segments.clone();
        let Some(last) = segments.last_mut() else {
            return vec![];
        };
        last.end = duration;
        let state = Analysis {
            duration,
            segments,
            cuts,
            impacts: vec![],
            gap: 0.,
            exclusions: self.validity.dead.clone(),
        };
        state.score(&self.accepted)
    }
    pub(crate) fn snapshot(&self, cuts: Vec<f64>) -> Value {
        let t = self.last.unwrap_or(0.);
        let rallies = self.preview(t, cuts);
        let tracks: Vec<_> = self
            .accepted
            .iter()
            .rev()
            .take(8)
            .filter(|tr| tr.points.last().is_some_and(|p| p[0] >= t - 3.))
            .map(|tr| tr.wire(false))
            .collect();
        json!({"time":t,"track_count":self.accepted.len(),"tracks":tracks,"rally_count":rallies.len(),"rallies":&rallies[rallies.len().saturating_sub(5)..]})
    }
    pub fn accepted(&self) -> &[Track] {
        &self.accepted
    }
    pub fn observe(&mut self, t: f64, g: &Geometry, points: &[[f64; 3]]) -> Result<()> {
        ensure!(
            t.is_finite() && t >= 0. && self.last.is_none_or(|prev| t > prev),
            "invalid frame time"
        );
        ensure!(
            points.len() <= 8 && points.iter().flatten().all(|v| (0.0..=1.0).contains(v)),
            "invalid model output"
        );
        let filtered;
        let points = match self.hotspots.get_or_insert_with(|| {
            (std::env::var("RALLYCUT_HOTSPOTS").as_deref() == Ok("1")).then(Hotspots::default)
        }) {
            Some(h) => {
                filtered = h.filter(t, points);
                &filtered[..]
            }
            None => points,
        };
        if self.previous.as_ref() != Some(g) {
            ensure!(
                g.start.is_finite()
                    && g.start >= 0.
                    && g.start <= t
                    && self
                        .previous
                        .as_ref()
                        .is_none_or(|prev| g.shot >= prev.shot && g.start >= prev.start),
                "invalid shot order"
            );
            ensure!(
                g.bounds.is_empty()
                    || g.bounds.len() == 4
                        && g.bounds.iter().all(|v| (0.0..=1.0).contains(v))
                        && g.bounds[0] < g.bounds[2]
                        && g.bounds[1] < g.bounds[3],
                "invalid geometry"
            );
            ensure!(
                g.net.is_empty()
                    || g.net.len() == 6
                        && g.net.iter().all(|v| (0.0..=1.0).contains(v))
                        && g.net[0] < g.net[3]
                        && g.net[1] < g.net[2]
                        && g.net[4] < g.net[5],
                "invalid net"
            );
            let cut = self
                .previous
                .as_ref()
                .is_none_or(|prev| prev.shot != g.shot)
                .then_some(g.start);
            self.validity
                .bind(g.bounds.as_slice().try_into().ok(), &g.net, &g.method, cut);
            if let Some(s) = self.segments.last_mut() {
                s.end = t;
            }
            self.segments.push(Segment {
                start: if self.last.is_none() { 0. } else { t },
                end: t,
                method: g.method.clone(),
                bounds: g.bounds.clone(),
            });
            self.previous = Some(g.clone());
        }
        self.validity.observe(t, points);
        self.accepted
            .extend(self.tracker.observe(t, g.shot, points));
        self.last = Some(t);
        self.detected += usize::from(!points.is_empty());
        self.count += 1;
        Ok(())
    }
    pub fn finish(
        mut self,
        duration: f64,
        cuts: Vec<f64>,
        impacts: Vec<f64>,
        gap: f64,
    ) -> Result<Value> {
        ensure!(
            duration.is_finite()
                && duration > 0.
                && self.last.is_some_and(|t| t <= duration)
                && gap.is_finite(),
            "invalid duration or missing observations"
        );
        ensure!(
            cuts.windows(2).all(|p| p[0] < p[1])
                && cuts.iter().all(|t| (0.0..=duration).contains(t))
                && impacts.iter().all(|t| t.is_finite() && *t >= 0.),
            "invalid cuts or audio"
        );
        if let Some(&t) = cuts
            .last()
            .filter(|_| self.previous.as_ref().is_some_and(|g| g.shot != cuts.len()))
        {
            self.validity.bind(None, &[], "unavailable", Some(t));
        }
        self.validity.finish(duration);
        self.segments.last_mut().unwrap().end = duration;
        self.accepted.extend(self.tracker.finish());
        self.accepted
            .sort_by(|a, b| a.points[0][0].total_cmp(&b.points[0][0]));
        let marked: std::collections::HashSet<_> =
            off_play_tracks(&self.accepted).into_iter().collect();
        let analysis = Analysis {
            duration,
            segments: self.segments,
            cuts,
            impacts,
            gap,
            exclusions: self.validity.dead,
        };
        let rallies = analysis.score(&self.accepted);
        let tracks: Vec<_> = self
            .accepted
            .iter()
            .map(|tr| tr.wire(marked.contains(&tr.id)))
            .collect();
        Ok(
            json!({"rallies":rallies,"tracks":tracks,"rally_events":self.validity.events,"sampled_frames":self.count,"detection_frames":self.detected}),
        )
    }
}
impl Track {
    pub fn wire(&self, hidden: bool) -> Value {
        let points:Vec<_>=self.points.iter().map(|p|json!({"t":rounded(p[0],6),"x":rounded(p[1]/960.,6),"y":rounded(p[2]/540.,6),"confidence":rounded(p[3],6)})).collect();
        let mut v = json!({"id":self.id.to_string(),"points":points});
        if hidden {
            v["off_play"] = json!(true);
        }
        v
    }
}
#[derive(Deserialize)]
pub struct Input {
    pub duration: f64,
    pub cuts: Vec<f64>,
    pub impacts: Vec<f64>,
    #[serde(default)]
    pub gap: f64,
    pub shots: Vec<Geometry>,
    pub frames: Vec<(f64, usize, Vec<[f64; 3]>)>,
}
impl Input {
    pub fn analyze(self) -> Result<Value> {
        let mut session = Session::default();
        for (t, i, raw) in self.frames {
            session.observe(
                t,
                self.shots
                    .get(i)
                    .ok_or_else(|| anyhow::anyhow!("unknown geometry"))?,
                &raw,
            )?;
        }
        session.finish(self.duration, self.cuts, self.impacts, self.gap)
    }
}
