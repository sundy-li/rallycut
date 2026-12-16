use crate::affine::{HEIGHT, WIDTH};

const FRAME: usize = WIDTH * HEIGHT * 3;
const CAPACITY: usize = 4 * 3;

/// Four non-overlapping windows, stored as contiguous uint8 N x 9 x H x W.
/// The sink borrows the batch only until it returns.
pub struct Batch {
    data: Vec<u8>,
    indices: Vec<usize>,
    previous: Option<usize>,
}

impl Batch {
    pub fn new() -> Self {
        Self {
            data: vec![0; FRAME * CAPACITY],
            indices: Vec::with_capacity(CAPACITY),
            previous: None,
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
