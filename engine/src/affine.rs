//! Scale and letterbox only; matching the float32 matrix in prepare_frame.
use ffmpeg_next::util::frame::Video;

pub const WIDTH: usize = 512;
pub const HEIGHT: usize = 288;

struct Axis {
    base: i32,
    frac: u32,
}

pub struct Affine {
    x: Vec<Axis>,
    y: Vec<Axis>,
    pixels: Vec<u8>,
}

impl Affine {
    pub fn new(w: u32, h: u32) -> Self {
        let scale = (WIDTH as f64 / w as f64).min(HEIGHT as f64 / h as f64);
        let s = scale as f32 as f64;
        let inv = s * (1.0 / (s * s));
        let axis = |n: usize, size: u32, horizontal: bool| {
            let offset = ((n as f64 - size as f64 * scale) / 2.) as f32 as f64;
            let translation = -inv * offset;
            (0..n)
                .map(|i| {
                    // warpAffine quantizes inverse coordinates to 10 bits, then
                    // rounds to 5-bit interpolation phases. X has separate deltas.
                    let d = i as f64 * inv;
                    let fixed = if horizontal {
                        (d * 1024.).round_ties_even() as i32
                            + (translation * 1024.).round_ties_even() as i32
                    } else {
                        ((d + translation) * 1024.).round_ties_even() as i32
                    };
                    let phase = (fixed + 16) >> 5;
                    Axis {
                        base: phase >> 5,
                        frac: (phase & 31) as u32,
                    }
                })
                .collect()
        };
        Self {
            x: axis(WIDTH, w, true),
            y: axis(HEIGHT, h, false),
            pixels: vec![0; WIDTH * HEIGHT * 3],
        }
    }

    pub fn apply(&mut self, frame: &Video) -> &[u8] {
        let (w, h) = (frame.width() as i32, frame.height() as i32);
        let stride = frame.stride(0);
        let src = frame.data(0);
        for (y, row) in self.y.iter().zip(self.pixels.chunks_exact_mut(WIDTH * 3)) {
            for (x, p) in self.x.iter().zip(row.chunks_exact_mut(3)) {
                // Check the entire 2x2 footprint once, not per tap and channel.
                if x.base >= 0 && x.base + 1 < w && y.base >= 0 && y.base + 1 < h {
                    let offset = y.base as usize * stride + x.base as usize * 3;
                    let top = &src[offset..offset + 6];
                    let bottom = &src[offset + stride..offset + stride + 6];
                    for (c, value) in p.iter_mut().enumerate() {
                        let line =
                            |s: &[u8]| s[c] as u32 * (32 - x.frac) + s[c + 3] as u32 * x.frac;
                        *value =
                            ((line(top) * (32 - y.frac) + line(bottom) * y.frac + 512) >> 10) as u8;
                    }
                    continue;
                }
                let sample = |i: i32, j: i32, c: usize| -> u32 {
                    if i < 0 || j < 0 || i >= w || j >= h {
                        return 0;
                    }
                    src[j as usize * stride + i as usize * 3 + c] as u32
                };
                for (c, value) in p.iter_mut().enumerate() {
                    let line = |j| {
                        sample(x.base, j, c) * (32 - x.frac) + sample(x.base + 1, j, c) * x.frac
                    };
                    *value = ((line(y.base) * (32 - y.frac) + line(y.base + 1) * y.frac + 512)
                        >> 10) as u8;
                }
            }
        }
        &self.pixels
    }
}

#[test]
fn letterbox_blends_with_black_at_the_source_edge() {
    let mut frame = Video::new(ffmpeg_next::format::Pixel::BGR24, 144, 144);
    frame.data_mut(0).fill(200);
    let mut affine = Affine::new(144, 144);
    let pixels = affine.apply(&frame);
    let at = |x: usize, y: usize| pixels[(y * WIDTH + x) * 3];
    assert_eq!(at(110, 0), 0);
    assert_eq!(at(111, 0), 100);
    assert_eq!(at(112, 0), 200);
    assert_eq!(at(399, 287), 50);
    assert_eq!(at(400, 287), 0);
}
