use crate::affine::{HEIGHT, WIDTH};

const FRAME: usize = WIDTH * HEIGHT * 3;
const CAPACITY: usize = 4 * 3;

pub fn bytes(values: &[f32]) -> &[u8] {
    // SAFETY: initialized f32 has no padding; borrow cannot outlive values.
    unsafe { std::slice::from_raw_parts(values.as_ptr().cast(), std::mem::size_of_val(values)) }
}

/// Contiguous N x 9 x H x W. Keep the exact FP32 operation order of
/// pretrained.normalize_input; reciprocal multiplication can change rounding.
pub struct Normalizer(Vec<f32>);

impl Default for Normalizer {
    fn default() -> Self {
        Self::new()
    }
}
impl Normalizer {
    pub fn storage(&mut self) -> &mut [f32] {
        &mut self.0
    }

    pub fn new() -> Self {
        Self(vec![0.0; CAPACITY * FRAME])
    }

    pub fn apply(&mut self, data: &[u8]) -> &[f32] {
        const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
        const STD: [f32; 3] = [0.229, 0.224, 0.225];
        const PLANE: usize = WIDTH * HEIGHT;
        assert!(!data.is_empty() && data.len().is_multiple_of(3 * FRAME));
        let out = &mut self.0[..data.len()];
        for (i, (src, dst)) in data
            .chunks_exact(PLANE)
            .zip(out.chunks_exact_mut(PLANE))
            .enumerate()
        {
            let (mean, std) = (MEAN[i % 3], STD[i % 3]);
            for (&pixel, value) in src.iter().zip(dst) {
                *value = (f32::from(pixel) / 255.0 - mean) / std;
            }
        }
        out
    }
}

/// Four non-overlapping windows, stored as contiguous uint8 N x 9 x H x W.
/// The sink borrows the batch only until it returns.
pub struct Batch {
    data: Vec<u8>,
    indices: Vec<usize>,
    previous: Option<usize>,
    pub duplicates: usize,
}

impl Default for Batch {
    fn default() -> Self {
        Self::new()
    }
}
impl Batch {
    pub fn new() -> Self {
        Self {
            data: vec![0; FRAME * CAPACITY],
            indices: Vec::with_capacity(CAPACITY),
            previous: None,
            duplicates: 0,
        }
    }

    pub fn push(
        &mut self,
        index: usize,
        cut: bool,
        pixels: &[u8],
        emit: &mut impl FnMut(&[usize], &[u8]),
    ) {
        if cut {
            // Only discard the unfinished window, not earlier complete ones.
            self.indices.truncate(self.indices.len() / 3 * 3);
            self.previous = None;
        }
        if let Some(start) = self.previous {
            if &self.data[start..start + FRAME] == pixels {
                self.duplicates += 1;
                return;
            }
        }
        let start = self.indices.len() * FRAME;
        self.data[start..start + FRAME].copy_from_slice(pixels);
        self.previous = Some(start);
        self.indices.push(index);
        if self.indices.len() == CAPACITY {
            self.flush(emit);
        }
    }

    pub fn flush(&mut self, emit: &mut impl FnMut(&[usize], &[u8])) {
        let count = self.indices.len() / 3 * 3;
        if count > 0 {
            emit(&self.indices[..count], &self.data[..count * FRAME]);
        }
        // The last slot remains valid for duplicate checks across full batches.
        self.indices.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cut_drops_partial_and_resets_duplicate_history() {
        let mut b = Batch::new();
        let mut result = vec![];
        let mut emit = |ids: &[usize], bytes: &[u8]| {
            assert_eq!(bytes.len(), ids.len() * FRAME);
            result.push(ids.to_vec());
        };
        for (i, v) in [1, 2, 3, 4, 5, 5, 5, 6, 7, 8].into_iter().enumerate() {
            b.push(i, i == 5, &vec![v; FRAME], &mut emit);
        }
        b.flush(&mut emit);
        assert_eq!(result, [vec![0, 1, 2, 5, 7, 8]]);
    }

    #[test]
    fn normalized_tail_reuses_only_valid_planes() {
        let mut norm = Normalizer::new();
        let input = vec![255; CAPACITY * FRAME];
        let full = norm.apply(&input);
        assert_eq!(full.len(), input.len());
        assert_eq!(full[full.len() - 1], (1.0f32 - 0.406) / 0.225);
        let ptr = full.as_ptr();
        let tail = norm.apply(&vec![0; 3 * FRAME]);
        assert_eq!(tail.as_ptr(), ptr);
        assert_eq!(tail.len(), 3 * FRAME);
        assert_eq!(tail[FRAME], -0.485f32 / 0.229);
        assert_eq!(tail[FRAME + WIDTH * HEIGHT], -0.456f32 / 0.224);
    }

    #[test]
    fn dedup_survives_full_batch() {
        let mut b = Batch::new();
        let mut result = vec![];
        let mut emit = |ids: &[usize], _: &[u8]| result.push(ids.to_vec());
        for i in 0..16 {
            b.push(
                i,
                false,
                &vec![if i == 12 { 11 } else { i as u8 }; FRAME],
                &mut emit,
            );
        }
        b.flush(&mut emit);
        assert_eq!(result, [(0..12).collect::<Vec<_>>(), vec![13, 14, 15]]);
    }
}
