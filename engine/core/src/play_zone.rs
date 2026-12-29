//! Keep ball candidates near the calibrated main table; balls at other tables, in the crowd or rolling
//! on the floor fall outside. Bounds are normalized [left, top, right, bottom] of the table surface.
//! Without bounds every candidate is kept. Margins are in table widths (960x540 pixel scale):
//! 0.3 to each side, 0.6 above, and the table height plus 0.3 below.
use crate::session::{Geometry, Session};
use anyhow::Result;

pub fn near_table(bounds: &[f64], c: &[f64; 3]) -> bool {
    let [l, t, r, b] = match bounds {
        [l, t, r, b] => [*l, *t, *r, *b],
        _ => return true,
    };
    let w = r - l;
    let wy = w * 960. / 540.;
    (l - 0.3 * w..=r + 0.3 * w).contains(&c[0])
        && (t - 0.6 * wy..=b + (b - t) + 0.3 * wy).contains(&c[1])
}

pub fn filter(bounds: &[f64], raw: &[[f64; 3]]) -> Vec<[f64; 3]> {
    raw.iter()
        .copied()
        .filter(|c| near_table(bounds, c))
        .collect()
}

fn iou(a: [f64; 4], b: [f64; 4]) -> f64 {
    let inter =
        (a[2].min(b[2]) - a[0].max(b[0])).max(0.) * (a[3].min(b[3]) - a[1].max(b[1])).max(0.);
    inter / ((a[2] - a[0]) * (a[3] - a[1]) + (b[2] - b[0]) * (b[3] - b[1]) - inter)
}
fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    (v[v.len() / 2] + v[(v.len() - 1) / 2]) * 0.5
}
fn center(g: &[(f64, [f64; 4])]) -> [f64; 4] {
    std::array::from_fn(|i| median(g.iter().map(|(_, b)| b[i]).collect()))
}

/// Table from frames sampled across the first minutes (not just the first seconds, which are often
/// set-up time). `samples`: (time, candidate boxes in 960x540 pixels), in time order. The largest
/// IoU >= 0.6 cluster must cover >= 4 distinct frames over >= 30 s and clearly beat any disjoint
/// runner-up. Returns normalized [left, top, right, bottom].
pub fn seed(samples: &[(f64, Vec<[f64; 4]>)]) -> Option<[f64; 4]> {
    let mut groups: Vec<Vec<(f64, [f64; 4])>> = vec![];
    for (t, boxes) in samples {
        for &b in boxes {
            match groups.iter_mut().find(|g| iou(center(g), b) >= 0.6) {
                Some(g) => g.push((*t, b)),
                None => groups.push(vec![(*t, b)]),
            }
        }
    }
    let frames = |g: &Vec<(f64, [f64; 4])>| {
        let mut t: Vec<_> = g.iter().map(|p| p.0).collect();
        t.sort_by(f64::total_cmp);
        t.dedup();
        t
    };
    groups.sort_by_key(|g| std::cmp::Reverse(frames(g).len())); // stable: earliest cluster wins ties
    let best = groups.first()?;
    let times = frames(best);
    if times.len() < 4 || times[times.len() - 1] - times[0] < 30. {
        return None;
    }
    let b = center(best);
    if let Some(other) = groups.get(1) {
        if frames(other).len() * 10 > times.len() * 6 && iou(center(other), b) < 0.25 {
            return None;
        }
    }
    Some([b[0] / 960., b[1] / 540., b[2] / 960., b[3] / 540.])
}

/// Share of stroke points (tracks with >= 8 points spanning >= 15% of the width) inside the play
/// zone of the table in force at each point's time. None without strokes under a known table.
/// Points are (t, x, y) normalized. A partial box (e.g. only the far half) fails this check.
pub fn coverage<'a>(
    table_at: impl Fn(f64) -> Option<&'a [f64]>,
    tracks: &[Vec<[f64; 3]>],
) -> Option<f64> {
    let (mut inside, mut total) = (0usize, 0usize);
    for tr in tracks {
        let (lo, hi) = tr
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), p| {
                (l.min(p[1]), h.max(p[1]))
            });
        if tr.len() < 8 || hi - lo < 0.15 {
            continue;
        }
        for p in tr {
            if let Some(b) = table_at(p[0]) {
                total += 1;
                inside += usize::from(near_table(b, &[p[1], p[2], 1.]));
            }
        }
    }
    (total > 0).then(|| inside as f64 / total as f64)
}

pub const MIN_COVERAGE: f64 = 0.9;

/// One scored frame: time, shot, shot start, table bounds, candidates.
pub type Scored = (f64, usize, f64, Vec<f64>, Vec<[f64; 3]>);

/// Rebuild the analysis with candidates outside the main-table play zone removed, if the table
/// (per-shot calibration, else the 8-minute seed) contains the long strokes of the unfiltered run.
/// Returns the coverage and, when accepted, the filtered result.
pub fn table_filtered(
    log: &[Scored],
    seed: Option<[f64; 4]>,
    manual: bool,
    unfiltered: &serde_json::Value,
    finish: impl FnOnce(Session) -> Result<serde_json::Value>,
) -> Result<(Option<f64>, Option<serde_json::Value>)> {
    let seed = seed.map(Vec::from);
    let table = |i: usize| -> Option<&[f64]> {
        // A user-marked table wins over per-shot calibration.
        let b = &log[i].3;
        if b.len() == 4 && !manual {
            Some(b)
        } else {
            seed.as_deref()
        }
    };
    let at = |t: f64| {
        table(
            log.partition_point(|f| f.0 < t - 1e-6)
                .min(log.len().saturating_sub(1)),
        )
    };
    let tracks: Vec<Vec<[f64; 3]>> = unfiltered["tracks"]
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("tracks"))?
        .iter()
        .map(|tr| {
            tr["points"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|p| {
                    [
                        p["t"].as_f64().unwrap_or(0.),
                        p["x"].as_f64().unwrap_or(0.),
                        p["y"].as_f64().unwrap_or(0.),
                    ]
                })
                .collect()
        })
        .collect();
    let coverage = coverage(at, &tracks);
    if !coverage.is_some_and(|c| c >= MIN_COVERAGE) {
        return Ok((coverage, None));
    }
    let mut session = Session::default();
    for (i, (t, shot, start, _, raw)) in log.iter().enumerate() {
        let g = Geometry {
            shot: *shot,
            start: *start,
            ..Default::default()
        };
        let kept = match table(i) {
            Some(b) => filter(b, raw),
            None => raw.clone(),
        };
        session.observe(*t, &g, &kept)?;
    }
    Ok((coverage, Some(finish(session)?)))
}

#[test]
fn keeps_play_volume_only() {
    // Table 20% of the frame wide: the zone spans x 0.34..0.66, y 0.237..0.757.
    let table = [0.4, 0.45, 0.6, 0.55];
    assert!(near_table(&[], &[0.0, 0.0, 1.]));
    assert!(near_table(&table, &[0.5, 0.5, 1.])); // over the table
    assert!(near_table(&table, &[0.35, 0.3, 1.])); // high toss beside the table
    assert!(!near_table(&table, &[0.2, 0.5, 1.])); // another table to the left
    assert!(!near_table(&table, &[0.5, 0.9, 1.])); // floor in front
    assert!(!near_table(&table, &[0.5, 0.1, 1.])); // ceiling lamp
    assert_eq!(filter(&table, &[[0.5, 0.5, 1.], [0.2, 0.5, 1.]]).len(), 1);
}

#[test]
fn seed_needs_agreeing_frames_over_time() {
    let table = [300., 210., 700., 300.];
    let half = [230., 340., 510., 420.];
    let mut samples: Vec<_> = (0..5).map(|i| (i as f64 * 10., vec![table])).collect();
    let b = seed(&samples).unwrap();
    assert!((b[0] - 300. / 960.).abs() < 1e-9 && (b[3] - 300. / 540.).abs() < 1e-9);
    assert!(seed(&samples[..3]).is_none()); // too few frames
    for s in &mut samples {
        s.1.push(half);
    }
    assert!(seed(&samples).is_none()); // two disjoint tables of equal support
    let close: Vec<_> = (0..5).map(|i| (i as f64, vec![table])).collect();
    assert!(seed(&close).is_none()); // all within 30 s
}

#[test]
fn manual_table_overrides_shot_bounds() {
    let points: Vec<serde_json::Value> = (0..10)
        .map(|i| {
            serde_json::json!({
                "t": i as f64 * 0.03,
                "x": 0.35 + i as f64 * 0.03,
                "y": 0.45
            })
        })
        .collect();
    let unfiltered = serde_json::json!({"tracks": [{"points": points}]});
    let log: Vec<Scored> = (0..10)
        .map(|i| {
            (
                i as f64 * 0.03,
                0,
                0.,
                vec![0.01, 0.01, 0.02, 0.02],
                vec![[0.5, 0.5, 0.9]],
            )
        })
        .collect();
    let finish = |s: Session| s.finish(0.3, vec![], vec![], 0.);
    let (coverage, filtered) =
        table_filtered(&log, Some([0.3, 0.4, 0.7, 0.55]), false, &unfiltered, finish).unwrap();
    assert!(coverage.is_some_and(|c| c < MIN_COVERAGE));
    assert!(filtered.is_none());
    let (coverage, filtered) =
        table_filtered(&log, Some([0.3, 0.4, 0.7, 0.55]), true, &unfiltered, finish).unwrap();
    assert!(coverage.is_some_and(|c| c >= MIN_COVERAGE));
    assert!(filtered.is_some());
}

#[test]
fn coverage_rejects_partial_table() {
    let full = [0.3, 0.4, 0.7, 0.55];
    let stroke: Vec<[f64; 3]> = (0..10)
        .map(|i| [i as f64 * 0.03, 0.35 + i as f64 * 0.03, 0.45])
        .collect();
    let tracks = vec![stroke, vec![[0., 0.9, 0.9]; 3]];
    assert_eq!(coverage(|_| Some(&full[..]), &tracks), Some(1.0));
    let half = [0.25, 0.63, 0.45, 0.77]; // far half only: the stroke runs off its right side
    assert!(coverage(|_| Some(&half[..]), &tracks).unwrap() < MIN_COVERAGE);
    assert_eq!(coverage(|_| None, &tracks), None);
}
