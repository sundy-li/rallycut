use super::{gray, rc_probe, Thumb, N};
use rustfft::{num_complex::Complex32 as C, FftPlanner};
const W: usize = 128;
const H: usize = 72;

pub(crate) fn probe(data: &[u8], w: usize, h: usize) -> Vec<f32> {
    let (dx, dy) = (w / W, h / H);
    let mut out = vec![0.; W * H];
    for (i, v) in out.iter_mut().enumerate() {
        let mut sum = 0u32;
        for y in 0..dy {
            let k = ((i / W * dy + y) * w + i % W * dx) * 3;
            for bgr in data[k..k + 3 * dx].chunks_exact(3) {
                sum += gray(bgr);
            }
        }
        *v = (sum as f32 / (dx * dy) as f32).round_ties_even();
    }
    out
}
fn fft(a: &mut [C], p: &mut FftPlanner<f32>, inverse: bool) {
    let plan = |p: &mut FftPlanner<f32>, n| {
        if inverse {
            p.plan_fft_inverse(n)
        } else {
            p.plan_fft_forward(n)
        }
    };
    plan(p, W).process(a);
    let col = plan(p, H);
    let mut buf = [C::default(); H];
    for x in 0..W {
        for y in 0..H {
            buf[y] = a[y * W + x];
        }
        col.process(&mut buf);
        for y in 0..H {
            a[y * W + x] = buf[y];
        }
    }
}
pub(crate) fn shift(a: &[f32], b: &[f32]) -> (f32, f32) {
    let mut planner = FftPlanner::new();
    let mut spectrum = |v: &[f32]| {
        let mut z: Vec<_> = v
            .iter()
            .enumerate()
            .map(|(i, &x)| {
                let hann =
                    |j: usize, n: usize| (std::f32::consts::PI * j as f32 / (n - 1) as f32).sin();
                C::new(x * hann(i % W, W) * hann(i / W, H), 0.)
            })
            .collect();
        fft(&mut z, &mut planner, false);
        z
    };
    let mut cross = spectrum(a);
    for (x, y) in cross.iter_mut().zip(spectrum(b)) {
        let z = *x * y.conj();
        *x = z / (z.norm() + f32::EPSILON);
    }
    fft(&mut cross, &mut planner, true);
    let at = |x: usize, y: usize| cross[((y + H / 2) % H) * W + (x + W / 2) % W].re;
    let mut peak = (0, 0);
    for y in 0..H {
        for x in 0..W {
            if at(x, y) > at(peak.0, peak.1) {
                peak = (x, y);
            }
        }
    }
    let (mut sx, mut sy, mut mass) = (0., 0., 0.);
    for y in peak.1.saturating_sub(2)..=(peak.1 + 2).min(H - 1) {
        for x in peak.0.saturating_sub(2)..=(peak.0 + 2).min(W - 1) {
            let v = at(x, y);
            sx += v * x as f32;
            sy += v * y as f32;
            mass += v;
        }
    }
    (64. - sx / mass, 36. - sy / mass)
}
fn veto(a: &[f32], b: &[f32]) -> bool {
    let (dx, dy) = shift(a, b);
    if !(dx.abs() < 32. && dy.abs() < 18.) {
        return false;
    }
    let (mx, my) = (
        (dx.abs().ceil() as usize + 2).max(4),
        (dy.abs().ceil() as usize + 2).max(4),
    );
    let mut sum = 0.;
    for y in my..H - my {
        for x in mx..W - mx {
            let coord = |p: usize, d: f32| {
                let v = p as f32 - (32. * d).round_ties_even() / 32.;
                (v.floor() as usize, v.fract())
            };
            let (u, fx) = coord(x, dx);
            let (v, fy) = coord(y, dy);
            let row = |j: usize| a[j * W + u] * (1. - fx) + a[j * W + u + 1] * fx;
            sum += (row(v) * (1. - fy) + row(v + 1) * fy - b[y * W + x]).abs();
        }
    }
    sum < 15. * ((W - 2 * mx) * (H - 2 * my)) as f32
}

/// One fixed-size packed BGR stream; no table geometry is inferred here.
pub struct Monitor {
    previous: Vec<u8>,
    thumb: Thumb,
    last: f64,
    w: usize,
    h: usize,
    pub vetoes: usize,
}
impl Monitor {
    pub fn new(w: usize, h: usize) -> Option<Self> {
        if w == 0
            || h == 0
            || w > 32768
            || h > 32768
            || !w.is_multiple_of(W)
            || !h.is_multiple_of(H)
        {
            return None;
        }
        Some(Self {
            previous: vec![],
            thumb: [0; N],
            last: 0.,
            w,
            h,
            vetoes: 0,
        })
    }
    pub fn push(&mut self, t: f64, data: &[u8]) -> bool {
        let (w, h) = (self.w, self.h);
        assert_eq!(data.len(), w * h * 3);
        let mut next = [0; N];
        // SAFETY: packed length checked, thumbnails are separate stack arrays.
        let candidate = unsafe { rc_probe(data.as_ptr(), w, h, &self.thumb, &mut next) } == 1;
        let mut cut = false;
        if candidate && !self.previous.is_empty() && t - self.last >= 1. {
            if veto(&probe(&self.previous, w, h), &probe(data, w, h)) {
                self.vetoes += 1;
            } else {
                cut = true;
                self.last = t;
            }
        }
        self.thumb = next;
        self.previous.clear();
        self.previous.extend_from_slice(data);
        cut
    }
}
#[test]
fn shake_and_cut() {
    let mut m = Monitor::new(1280, 720).unwrap();
    let mut s = 31u32;
    let mut data: Vec<_> = (0..1280 * 720 * 3)
        .map(|_| {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            (s >> 24) as u8
        })
        .collect();
    assert!(!m.push(0., &data));
    data.rotate_left(15);
    assert!(!m.push(1.5, &data));
    assert_eq!(m.vetoes, 1);
    data.fill(0);
    assert!(m.push(3., &data));
}
