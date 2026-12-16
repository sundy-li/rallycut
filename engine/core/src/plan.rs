//! Local single-source edit plan. Preserve manual overrides and protected boundaries.
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
#[derive(Deserialize, Default)]
#[serde(default)]
struct Rally {
    id: String,
    start: f64,
    end: f64,
    selected: bool,
    edited: bool,
    invalid: bool,
    favorite: bool,
    score: f64,
    boundary_before: bool,
}
impl Rally {
    fn human(&self) -> bool {
        self.edited || self.id.starts_with("manual-")
    }
}
#[derive(Deserialize, Default)]
#[serde(rename_all = "lowercase")]
enum Policy {
    #[default]
    Merge,
    Human,
    Machine,
    Sequential,
}
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Request {
    duration: f64,
    pre_roll: f64,
    post_roll: f64,
    max_rallies: usize,
    min_duration: f64,
    favorites_only: bool,
    overlap: Policy,
    rallies: Vec<Rally>,
}
#[derive(Serialize)]
pub struct Label {
    pub number: usize,
    pub from: f64,
}
#[derive(Serialize)]
pub struct Segment {
    pub start: f64,
    pub end: f64,
    pub labels: Vec<Label>,
}
impl Request {
    pub fn build(mut self) -> Result<Vec<Segment>> {
        ensure!(
            self.duration.is_finite()
                && self.duration > 0.
                && [self.pre_roll, self.post_roll, self.min_duration]
                    .iter()
                    .all(|v| (0.0..=60.).contains(v)),
            "invalid duration or padding"
        );
        let mut ids = HashSet::new();
        let rows = &mut self.rallies;
        for r in rows.iter_mut() {
            ensure!(
                !r.id.is_empty()
                    && ids.insert(r.id.clone())
                    && r.start >= 0.
                    && r.end > r.start
                    && r.end <= self.duration
                    && r.score.is_finite(),
                "invalid rally"
            );
            r.selected &= !r.invalid
                && (!self.favorites_only || r.favorite)
                && r.end - r.start >= self.min_duration;
        }
        let mut indices: Vec<_> = (0..rows.len()).collect();
        indices.sort_by(|&a, &b| rows[a].start.total_cmp(&rows[b].start));
        if self.max_rallies > 0 {
            let mut ranked: Vec<_> = indices
                .iter()
                .copied()
                .filter(|&i| rows[i].selected)
                .collect();
            ranked.sort_by(|&a, &b| {
                let (a, b) = (&rows[a], &rows[b]);
                b.favorite
                    .cmp(&a.favorite)
                    .then(b.score.total_cmp(&a.score))
                    .then((b.end - b.start).total_cmp(&(a.end - a.start)))
            });
            for &i in ranked.iter().skip(self.max_rallies) {
                rows[i].selected = false;
            }
        }
        if !matches!(self.overlap, Policy::Merge) {
            for &i in &indices {
                let a = &rows[i];
                if !a.selected {
                    continue;
                }
                let drop = indices
                    .iter()
                    .take_while(|&&j| !matches!(self.overlap, Policy::Sequential) || j != i)
                    .any(|&j| {
                        let b = &rows[j];
                        b.selected
                            && a.human() != b.human()
                            && a.end.min(b.end) - a.start.max(b.start) > 0.04
                            && match self.overlap {
                                Policy::Human => b.human(),
                                Policy::Machine => !b.human(),
                                Policy::Sequential => true,
                                Policy::Merge => false,
                            }
                    });
                if drop {
                    rows[i].selected = false;
                }
            }
        }
        let mut floor = 0.;
        let mut furthest: f64 = 0.;
        let mut exported: f64 = 0.;
        let mut out: Vec<Segment> = vec![];
        let mut protected = false;
        for (i, &j) in indices.iter().enumerate() {
            let r = &rows[j];
            if r.boundary_before && exported <= r.start {
                floor = if i == 0 {
                    r.start
                } else {
                    (furthest.min(r.start) + r.start) / 2.
                };
                if let Some(last) = out.last_mut() {
                    last.end = last.end.min(floor);
                }
                protected = true;
            }
            furthest = furthest.max(r.end);
            if !r.selected {
                continue;
            }
            exported = exported.max(r.end);
            let start = (r.start - self.pre_roll).max(floor);
            let end = (r.end + self.post_roll).min(self.duration);
            if let Some(last) = out.last_mut().filter(|s| !protected && start <= s.end) {
                last.end = last.end.max(end);
                last.labels.push(Label {
                    number: j + 1,
                    from: r.start,
                });
            } else {
                out.push(Segment {
                    start,
                    end,
                    labels: vec![Label {
                        number: j + 1,
                        from: start,
                    }],
                });
            }
            protected = false;
        }
        ensure!(!out.is_empty(), "no selected rallies");
        Ok(out)
    }
}
#[test]
fn protected_gap_and_favorite() {
    let mut req = Request {
        duration: 15.,
        pre_roll: 2.,
        post_roll: 2.,
        ..Default::default()
    };
    for i in 0..3 {
        req.rallies.push(Rally {
            id: i.to_string(),
            start: 1. + 4. * i as f64,
            end: 4. + 4. * i as f64,
            boundary_before: i == 1,
            selected: true,
            favorite: i == 2,
            ..Default::default()
        });
    }
    let mut limited: Request = serde_json::from_str(r#"{"duration":15,"max_rallies":1}"#).unwrap();
    limited.rallies = std::mem::take(&mut req.rallies);
    let plan = limited.build().unwrap();
    assert_eq!(plan[0].labels[0].number, 3);
    let request:Request=serde_json::from_str(r#"{"duration":15,"pre_roll":2,"post_roll":2,"rallies":[{"id":"a","start":1,"end":4,"selected":true},{"id":"b","start":5,"end":8,"selected":true,"boundary_before":true}]}"#).unwrap();
    let s = request.build().unwrap();
    assert_eq!(s.len(), 2);
    assert_eq!(s[0].end, 4.5);
    assert_eq!(s[1].start, 4.5);
}
