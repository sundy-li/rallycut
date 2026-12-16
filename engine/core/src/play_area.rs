//! Display-only classification. Never exclude marked tracks from rally evidence.
use crate::{tracking::Track, transits::ball_runs};

pub(crate) fn q(mut values: Vec<f64>, fraction: f64) -> f64 {
    let i = ((values.len() - 1) as f64 * fraction) as usize;
    *values.select_nth_unstable_by(i, f64::total_cmp).1
}
fn runs(t: &Track) -> Vec<(f64, f64)> {
    // Both axes in frame widths, so distances have the same physical scale.
    let pts: Vec<_> = t
        .points
        .iter()
        .map(|p| [p[0], p[1] / 960., p[2] / 960.])
        .collect();
    ball_runs(&pts)
        .into_iter()
        .filter_map(|r| {
            if r.len() < 3 {
                return None;
            }
            let elapsed = r.last()?[0] - r[0][0];
            if elapsed <= 0. {
                return None;
            }
            let span = |i: usize| {
                let mut min = r[0][i];
                let mut max = min;
                for p in r {
                    min = min.min(p[i]);
                    max = max.max(p[i]);
                }
                max - min
            };
            let d = (span(1).powi(2) + span(2).powi(2)).sqrt();
            Some((d, d / elapsed))
        })
        .collect()
}

pub fn off_play_tracks(tracks: &[Track]) -> Vec<u64> {
    let features: Vec<_> = tracks.iter().map(runs).collect();
    let every: Vec<_> = features.iter().flatten().filter(|r| r.0 >= 0.05).collect();
    if every.len() < 40 {
        return vec![];
    }
    let span = q(every.iter().map(|r| r.0).collect(), 0.9);
    let speed = q(
        every
            .iter()
            .filter(|r| r.0 >= 0.3 * span)
            .map(|r| r.1)
            .collect(),
        0.75,
    );
    let stroke = |rs: &Vec<(f64, f64)>| {
        rs.iter()
            .any(|&(d, v)| d >= 0.29 * span && v >= 0.37 * speed)
    };
    let mut area: Vec<_> = tracks
        .iter()
        .zip(&features)
        .filter(|(_, rs)| stroke(rs))
        .flat_map(|(t, _)| &t.points)
        .collect();
    area.sort_unstable_by(|a, b| a[0].total_cmp(&b[0]));
    let mut marked = vec![];
    for (t, rs) in tracks.iter().zip(&features) {
        if stroke(rs) || t.points.is_empty() {
            continue;
        }
        let mid = t.points[t.points.len() / 2][0];
        let local = &area[area.partition_point(|p| p[0] < mid - 45.)
            ..area.partition_point(|p| p[0] <= mid + 45.)];
        if local.len() < 30 {
            continue;
        }
        if [1, 2].into_iter().any(|i| {
            let center = q(t.points.iter().map(|p| p[i] / 960.).collect(), 0.5);
            let values: Vec<_> = local.iter().map(|p| p[i] / 960.).collect();
            q(values.clone(), 0.05) - center > 0.2 * span || center - q(values, 0.95) > 0.2 * span
        }) {
            marked.push(t.id);
        }
    }
    marked
}

#[test]
fn requires_nearby_strokes() {
    let mut tracks = vec![Track {
        id: 0,
        points: vec![[0., 10., 10., 1.]],
    }];
    assert!(off_play_tracks(&tracks).is_empty());
    for id in 1..=40 {
        tracks.push(Track {
            id,
            points: (0..10)
                .map(|i| [id as f64 + i as f64 * 0.03, 300. + 30. * i as f64, 250., 1.])
                .collect(),
        });
    }
    assert_eq!(off_play_tracks(&tracks), [0]);
    tracks[0].points[0][0] = 100.;
    assert!(off_play_tracks(&tracks).is_empty());
}
