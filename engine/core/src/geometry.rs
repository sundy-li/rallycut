//! Temporal evidence for one bounded probe window within one camera shot.
use crate::rallies::rounded;
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize)]
pub struct Candidate {
    pub bounds: [f64; 4],
    pub score: f64,
    pub method: String,
}
#[derive(Deserialize)]
pub struct Sample {
    pub time: f64,
    pub items: Vec<Candidate>,
    pub net: Option<[f64; 6]>,
}
#[derive(Serialize, Debug)]
pub struct Surface<'a> {
    pub bounds: [f64; 4],
    pub method: &'a str,
    pub net: Option<[f64; 6]>,
}
pub(crate) fn iou(a: [f64; 4], b: [f64; 4]) -> f64 {
    let area = |r: [f64; 4]| (r[2] - r[0]) * (r[3] - r[1]);
    let overlap =
        (a[2].min(b[2]) - a[0].max(b[0])).max(0.) * (a[3].min(b[3]) - a[1].max(b[1])).max(0.);
    overlap / (area(a) + area(b) - overlap)
}
fn median(values: impl Iterator<Item = f64>) -> f64 {
    let mut v: Vec<_> = values.collect();
    v.sort_by(f64::total_cmp);
    (v[v.len() / 2] + v[(v.len() - 1) / 2]) * 0.5
}
fn net(samples: &[Sample]) -> Option<[f64; 6]> {
    let nets: Vec<_> = samples.iter().filter_map(|s| s.net).collect();
    let stable: Vec<_> = nets
        .iter()
        .filter(|n| {
            nets.iter()
                .filter(|other| (0..6).all(|i| (n[i] - other[i]).abs() < 0.025))
                .count()
                >= 3
        })
        .collect();
    (!stable.is_empty())
        .then(|| std::array::from_fn(|i| rounded(median(stable.iter().map(|n| n[i])), 6)))
}
/// Never substitute a whole-frame rectangle for missing or ambiguous evidence.
pub fn vote(samples: &[Sample]) -> Option<Surface<'_>> {
    let mut groups: Vec<Vec<(f64, &Candidate)>> = vec![];
    for sample in samples {
        let mut items: Vec<_> = sample.items.iter().collect();
        items.sort_by(|a, b| b.score.total_cmp(&a.score));
        for item in items {
            let best = groups
                .iter()
                .enumerate()
                .filter_map(|(i, g)| {
                    let (t, last) = g.last()?;
                    (*t != sample.time).then(|| (iou(last.bounds, item.bounds), i))
                })
                .max_by(|a, b| a.0.total_cmp(&b.0));
            match best {
                Some((score, i)) if score >= 0.60 => groups[i].push((sample.time, item)),
                _ => groups.push(vec![(sample.time, item)]),
            }
        }
    }
    let mut eligible: Vec<_> = groups
        .iter()
        .filter(|g| g.len() >= 3 && g.last().unwrap().0 - g[0].0 >= 2.)
        .map(|g| {
            let score = median(g.iter().map(|(_, c)| c.score));
            (score * g.len().min(8) as f64, score, g)
        })
        .collect();
    eligible.sort_by(|a, b| b.0.total_cmp(&a.0));
    let &(_, score, best) = eligible.first()?;
    let bounds =
        std::array::from_fn(|i| median(best.iter().map(|(_, c)| c.bounds[i])).round_ties_even());
    if let Some((_, second, other)) = eligible.get(1) {
        if *second > score * 0.85 && iou(bounds, other.last()?.1.bounds) < 0.25 {
            return None;
        }
    }
    Some(Surface {
        bounds,
        method: &best.last()?.1.method,
        net: net(samples),
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    fn table(x: f64) -> Candidate {
        Candidate {
            bounds: [x, 150., x + 300., 200.],
            score: 100.,
            method: "side-color-rim".into(),
        }
    }
    #[test]
    fn distinct_times_and_competing_surfaces() {
        let mut samples: Vec<_> = (0..3)
            .map(|i| Sample {
                time: i as f64,
                items: vec![table(i as f64), table(500.)],
                net: Some([0.4; 6]),
            })
            .collect();
        assert!(vote(&samples).is_none());
        samples[0].items.pop();
        let found = vote(&samples).unwrap();
        assert_eq!(found.bounds[0], 1.);
        assert_eq!(found.net, Some([0.4; 6]));
        samples[1].net = Some([0.6; 6]);
        assert_eq!(vote(&samples).unwrap().net, None);
        samples[1].time = 0.;
        assert!(vote(&samples).is_none());
    }
}
