pub const W: usize = 512;
pub const H: usize = 288;
#[derive(Default)]
pub struct Peaks {
    mask: Vec<u8>,
    queue: Vec<usize>,
}
impl Peaks {
    pub fn run(&mut self, map: &[f32], w: f64, h: f64) -> Vec<[f64; 3]> {
        let scale = (512. / w).min(288. / h);
        let tx = ((512. - scale * w) / 2.) as f32 as f64;
        let ty = ((288. - scale * h) / 2.) as f32 as f64;
        self.mask.resize(W * H, 0);
        for (m, &v) in self.mask.iter_mut().zip(map) {
            *m = u8::from(v >= 0.7);
        }
        let mut points = vec![];
        let mut pos = 0;
        while let Some(offset) = self.mask[pos..].iter().position(|&x| x != 0) {
            pos += offset;
            self.queue.clear();
            self.queue.push(pos);
            self.mask[pos] = 0;
            let mut i = 0;
            let (mut sx, mut sy, mut mass, mut peak) = (0., 0., 0., 0f32);
            let mut block = usize::MAX;
            while i < self.queue.len() {
                let p = self.queue[i];
                i += 1;
                let (x, y) = (p % W, p / W);
                let v = map[p];
                // OpenCV's default 8-connected labeling orders components by 2x2 block.
                block = block.min(y / 2 * W + x / 2);
                sx += x as f64 * v as f64;
                sy += y as f64 * v as f64;
                mass += v as f64;
                peak = peak.max(v);
                for row in y.saturating_sub(1)..=(y + 1).min(H - 1) {
                    for col in x.saturating_sub(1)..=(x + 1).min(W - 1) {
                        let q = row * W + col;
                        if self.mask[q] != 0 {
                            self.mask[q] = 0;
                            self.queue.push(q);
                        }
                    }
                }
            }
            if i > 400 {
                continue;
            }
            // FP16 probabilities >= .7 have a common 2^-11 grid; their sum is exact in FP32.
            let x = (sx / mass - tx) / scale;
            let y = (sy / mass - ty) / scale;
            if (0.0..w).contains(&x) && (0.0..h).contains(&y) {
                points.push((block, [x / w, y / h, peak as f64]));
            }
        }
        points.sort_unstable_by(|a, b| b.1[2].total_cmp(&a.1[2]).then(a.0.cmp(&b.0)));
        points.into_iter().take(8).map(|(_, p)| p).collect()
    }
}
