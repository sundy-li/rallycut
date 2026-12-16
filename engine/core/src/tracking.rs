//! Greedy motion matching in the canonical 960 x 540 tracking space.
#[derive(Debug, serde::Deserialize)]
pub struct Track {
    pub id: u64,
    pub points: Vec<[f64; 4]>, // decoded PTS, x, y, confidence
}
impl Track {
    fn last(&self) -> [f64; 4] {
        *self.points.last().unwrap()
    }
    fn accepted(&self) -> bool {
        if self.points.len() < 3 || self.last()[0] - self.points[0][0] < 0.05 {
            return false;
        }
        [1, 2].into_iter().any(|axis| {
            let mut lo = self.points[0][axis];
            let mut hi = lo;
            for p in &self.points {
                lo = lo.min(p[axis]);
                hi = hi.max(p[axis]);
            }
            hi - lo >= 960. * 0.008
        })
    }
}

#[derive(Default)]
pub struct Tracker {
    active: Vec<Track>,
    edges: Vec<(f64, usize, usize)>,
    shot: Option<usize>,
    last_id: u64,
}
impl Tracker {
    pub fn finish(&mut self) -> Vec<Track> {
        self.active.drain(..).filter(Track::accepted).collect()
    }
    /// Call once per scored frame, with normalized model output in detector order.
    pub fn observe(&mut self, t: f64, shot: usize, raw: &[[f64; 3]]) -> Vec<Track> {
        let mut done = if self.shot.replace(shot) != Some(shot) {
            self.finish()
        } else {
            vec![]
        };
        self.edges.clear();
        for (ti, tr) in self.active.iter().enumerate() {
            let [prev, x, y, _] = tr.last();
            let dt = t - prev;
            if dt <= 0. || dt > 0.24 {
                continue;
            }
            let (mut px, mut py) = (x, y);
            if tr.points.len() >= 2 {
                let [pt, ox, oy, _] = tr.points[tr.points.len() - 2];
                if prev > pt {
                    px += (x - ox) / (prev - pt) * dt;
                    py += (y - oy) / (prev - pt) * dt;
                }
            }
            let limit = 960. * (0.045 + 1.6 * dt);
            for (ci, &[nx, ny, q]) in raw.iter().enumerate() {
                let (cx, cy) = (nx * 960., ny * 540.);
                let d = (cx - x).hypot(cy - y);
                let r = (cx - px).hypot(cy - py);
                if d <= limit && r <= limit {
                    self.edges.push((r + d * 0.2 - q * 5., ti, ci));
                }
            }
        }
        self.edges
            .sort_unstable_by(|a, b| a.partial_cmp(b).unwrap());
        let mut assigned = [false; 100];
        let mut used = vec![false; raw.len()];
        let point = |[x, y, q]: [f64; 3]| [t, x * 960., y * 540., q];
        for &(_, ti, ci) in &self.edges {
            if !assigned[ti] && !used[ci] {
                self.active[ti].points.push(point(raw[ci]));
                assigned[ti] = true;
                used[ci] = true;
            }
        }
        let expired = self
            .active
            .extract_if(.., |tr| t - tr.last()[0] > 0.20 || tr.points.len() >= 60);
        done.extend(expired.filter(Track::accepted));
        for (i, &p) in raw.iter().enumerate() {
            if !used[i] {
                self.last_id += 1;
                self.active.push(Track {
                    id: self.last_id,
                    points: vec![point(p)],
                });
            }
        }
        self.active.sort_unstable_by(|a, b| {
            b.points
                .len()
                .cmp(&a.points.len())
                .then_with(|| b.last()[3].total_cmp(&a.last()[3]))
                .then(a.id.cmp(&b.id))
        });
        self.active.truncate(100);
        done
    }
}

#[test]
fn cut_expiry_and_static_rejection() {
    let mut tr = Tracker::default();
    for i in 0..3 {
        assert!(tr
            .observe(
                i as f64 * 0.03,
                0,
                &[[0.1 + i as f64 * 0.01, 0.5, 0.8], [0.8, 0.5, 1.]]
            )
            .is_empty());
    }
    let done = tr.observe(0.09, 1, &[[0.13, 0.5, 0.8]]);
    assert_eq!(done.len(), 1);
    assert_eq!(done[0].id, 1);
    tr.observe(0.12, 1, &[[0.14, 0.5, 0.8]]);
    tr.observe(0.15, 1, &[[0.15, 0.5, 0.8]]);
    assert_eq!(tr.observe(0.4, 1, &[])[0].id, 3);
    assert!(tr.finish().is_empty());
}
