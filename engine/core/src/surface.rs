//! Optional shot-local geometry, sampled from the same decoded frames as inference.
use crate::{
    geometry::{vote, Sample},
    motion,
    rallies::rounded,
    session::Geometry,
    table,
};

#[derive(Default)]
pub struct SurfaceMonitor {
    state: Geometry,
    samples: Vec<Sample>,
    anchor: Option<Vec<f32>>,
    due: f64,
    hits: usize,
}
impl SurfaceMonitor {
    pub fn observe(&mut self, t: f64, cut: bool, data: &[u8], w: usize, h: usize) -> &Geometry {
        if cut {
            *self = Self {
                state: Geometry {
                    shot: self.state.shot + 1,
                    start: t,
                    ..Default::default()
                },
                ..Default::default()
            };
        }
        if t < self.due || w == 0 || h == 0 || w > 8192 || h > 8192 || data.len() < w * h * 3 {
            return &self.state;
        }
        self.due = t + 1.;
        if let Some(anchor) = &self.anchor {
            let current = motion::probe(data, w, h);
            let (dx, dy) = motion::shift(anchor, &current);
            let (x, y) = (dx as f64 / 128., dy as f64 / 72.);
            self.hits = if x.abs() <= 0.03 && y.abs() <= 0.03 {
                0
            } else {
                self.hits + 1
            };
            if self.hits < 2 {
                return &self.state;
            }
            self.hits = 0;
            if follow(&mut self.state, x, y) {
                self.anchor = Some(current);
                return &self.state;
            }
            self.anchor = None;
            self.state.bounds.clear();
            self.state.net.clear();
            self.state.method.clear();
        }
        if let Some(sample) = table::probe(&resize(data, w, h), t) {
            self.samples.push(sample);
        }
        if let Some(surface) = vote(&self.samples) {
            self.state.bounds = surface
                .bounds
                .iter()
                .enumerate()
                .map(|(i, x)| rounded(x / if i % 2 == 0 { 960. } else { 540. }, 6))
                .collect();
            self.state.method = surface.method.into();
            self.state.net = surface.net.map(Vec::from).unwrap_or_default();
            self.anchor = Some(motion::probe(data, w, h));
            self.samples.clear();
        } else if self.samples.first().is_some_and(|s| t - s.time >= 9.) {
            self.samples.clear();
            self.due = t + 30.;
        }
        &self.state
    }
}
fn follow(g: &mut Geometry, x: f64, y: f64) -> bool {
    if !(x.abs() < 0.25 && y.abs() < 0.25) {
        return false;
    }
    let moved: Vec<_> = g
        .bounds
        .iter()
        .enumerate()
        .map(|(i, v)| rounded(v + if i % 2 == 0 { x } else { y }, 6))
        .collect();
    if moved.iter().any(|v| !(0.0..=1.).contains(v)) {
        return false;
    }
    g.bounds = moved;
    for (i, v) in g.net.iter_mut().enumerate() {
        *v = rounded(*v + if i % 3 == 0 { x } else { y }, 6);
    }
    if g.net.iter().any(|v| !(0.0..=1.).contains(v)) {
        g.net.clear();
    }
    true
}
// Exact box area in integer subpixels; geometry only, never a model input.
fn resize(src: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut dst = vec![0; 960 * 540 * 3];
    for y in 0..540 {
        for x in 0..960 {
            let mut sum = [0u64; 3];
            for j in y * h / 540..((y + 1) * h).div_ceil(540) {
                let dy = ((y + 1) * h).min((j + 1) * 540) - (y * h).max(j * 540);
                for i in x * w / 960..((x + 1) * w).div_ceil(960) {
                    let dx = ((x + 1) * w).min((i + 1) * 960) - (x * w).max(i * 960);
                    for c in 0..3 {
                        sum[c] += src[(j * w + i) * 3 + c] as u64 * (dx * dy) as u64;
                    }
                }
            }
            for c in 0..3 {
                dst[(y * 960 + x) * 3 + c] = ((sum[c] + (w * h / 2) as u64) / (w * h) as u64) as u8;
            }
        }
    }
    dst
}
#[test]
fn surface_is_optional_and_shot_local() {
    let mut m = SurfaceMonitor::default();
    let mut frame = vec![0; 1920 * 1080 * 3];
    for y in 380..530 {
        for x in 360..1620 {
            frame[(y * 1920 + x) * 3] = 255;
        }
    }
    for y in 530..536 {
        frame[(y * 1920 + 360) * 3..(y * 1920 + 1620) * 3].fill(255);
    }
    for t in [0., 1.] {
        assert!(m.observe(t, false, &frame, 1920, 1080).bounds.is_empty());
    }
    let mut g = m.observe(2., false, &frame, 1920, 1080).clone();
    assert_eq!(g.method, "side-color-rim");
    assert!(follow(&mut g, 0.04, 0.));
    assert!(!follow(&mut g, 0.24, 0.));
    let next = m.observe(2.1, true, &frame, 1920, 1080);
    assert_eq!(next.shot, 1);
    assert!(next.bounds.is_empty());
}
