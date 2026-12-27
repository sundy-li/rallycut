//! Drop ball candidates at spots that keep lighting up: lamps, glass reflections, resting balls.
//! A candidate is dropped when, within the last `window` seconds, at least `count` distinct earlier
//! frames had a candidate in its 3x3 grid neighbourhood (`radius` px cells, 960x540 tracking space).
//! Every candidate, kept or dropped, is remembered, so a spot stays suppressed while it keeps firing.
use std::collections::{HashMap, VecDeque};

pub struct Hotspots {
    radius: f64,
    window: f64,
    count: usize,
    cells: HashMap<(i64, i64), VecDeque<f64>>,
    seen: Vec<f64>,
}

impl Default for Hotspots {
    fn default() -> Self {
        Self::new(6., 30., 12)
    }
}

impl Hotspots {
    pub fn new(radius: f64, window: f64, count: usize) -> Self {
        Self {
            radius,
            window,
            count,
            cells: HashMap::new(),
            seen: vec![],
        }
    }
    fn cell(&self, c: &[f64; 3]) -> (i64, i64) {
        (
            (c[0] * 960. / self.radius).floor() as i64,
            (c[1] * 540. / self.radius).floor() as i64,
        )
    }
    /// Call once per scored frame, in time order.
    pub fn filter(&mut self, t: f64, raw: &[[f64; 3]]) -> Vec<[f64; 3]> {
        let since = t - self.window;
        let mut keep = vec![];
        for c in raw {
            let (gx, gy) = self.cell(c);
            self.seen.clear();
            for dx in -1..=1 {
                for dy in -1..=1 {
                    if let Some(times) = self.cells.get_mut(&(gx + dx, gy + dy)) {
                        while times.front().is_some_and(|&s| s < since) {
                            times.pop_front();
                        }
                        self.seen.extend(times.iter());
                    }
                }
            }
            self.seen.sort_unstable_by(f64::total_cmp);
            self.seen.dedup();
            if self.seen.len() < self.count {
                keep.push(*c);
            }
        }
        for c in raw {
            let key = self.cell(c);
            self.cells.entry(key).or_default().push_back(t);
        }
        if self.cells.len() > 4096 {
            self.cells
                .retain(|_, times| times.back().is_some_and(|&s| s >= since));
        }
        keep
    }
}

#[test]
fn suppresses_repeated_spot_but_not_moving_ball() {
    let mut h = Hotspots::new(6., 30., 3);
    let lamp = [0.5, 0.2, 0.9];
    let kept: Vec<usize> = (0..6)
        .map(|i| h.filter(i as f64 * 0.033, &[lamp]).len())
        .collect();
    assert_eq!(kept, [1, 1, 1, 0, 0, 0]);
    // A ball moving 10 px per frame is never near its own history.
    let mut h = Hotspots::new(6., 30., 3);
    for i in 0..30 {
        let ball = [0.1 + i as f64 * 10. / 960., 0.5, 0.9];
        assert_eq!(h.filter(i as f64 * 0.033, &[ball]).len(), 1);
    }
    // The lamp is released once it has been quiet for longer than the window.
    let mut h = Hotspots::new(6., 1., 3);
    for i in 0..5 {
        h.filter(i as f64 * 0.033, &[lamp]);
    }
    assert_eq!(h.filter(2.0, &[lamp]).len(), 1);
}
