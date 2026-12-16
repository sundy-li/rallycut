//! Borrowed Android YUV_420_888 planes. U/V may be interleaved and overlap.
use anyhow::{ensure, Result};
#[repr(C)]
pub struct Plane {
    data: *const u8,
    len: usize,
    row: usize,
    pixel: usize,
}
#[repr(C)]
pub struct Yuv {
    planes: [Plane; 3],
    left: u32,
    top: u32,
    hd: u32,
}
impl Yuv {
    /// Caller supplies three readable planes for this synchronous call only.
    pub unsafe fn convert(&self, w: usize, h: usize, out: &mut [u8]) -> Result<()> {
        let (x, y) = (self.left as usize, self.top as usize);
        ensure!(
            x <= 8192 && y <= 8192 && self.hd <= 1,
            "invalid crop or matrix"
        );
        let mut data = [&[][..]; 3];
        for (i, p) in self.planes.iter().enumerate() {
            let shift = usize::from(i != 0);
            ensure!(
                !p.data.is_null()
                    && p.len <= isize::MAX as usize
                    && (1..=4).contains(&p.pixel)
                    && (1..=1 << 20).contains(&p.row),
                "invalid plane"
            );
            let last = ((x + w - 1) >> shift) * p.pixel;
            ensure!(
                last < p.row
                    && (((y + h - 1) >> shift) as u64 * p.row as u64 + last as u64) < p.len as u64,
                "short plane"
            );
            data[i] = std::slice::from_raw_parts(p.data, p.len);
        }
        let [l, u, v] = &self.planes;
        let (blue, gu, gv, red) = if self.hd == 1 {
            (541, 55, 136, 459)
        } else {
            (516, 100, 208, 409)
        };
        let clip = |a: i32| ((a + 128) >> 8).clamp(0, 255) as u8;
        for (j, row) in out.chunks_exact_mut(w * 3).enumerate() {
            let yy = &data[0][(y + j) * l.row..];
            let cb = &data[1][((y + j) / 2) * u.row..];
            let cr = &data[2][((y + j) / 2) * v.row..];
            for (i, p) in row.chunks_exact_mut(3).enumerate() {
                let c = (x + i) / 2;
                let lum = 298 * (yy[(x + i) * l.pixel] as i32 - 16);
                let a = cb[c * u.pixel] as i32 - 128;
                let b = cr[c * v.pixel] as i32 - 128;
                p.copy_from_slice(&[
                    clip(lum + blue * a),
                    clip(lum - gu * a - gv * b),
                    clip(lum + red * b),
                ]);
            }
        }
        Ok(())
    }
}
#[test]
fn odd_crop_interleaved_and_short_plane() {
    let plane = |s: &[u8], row, pixel| Plane {
        data: s.as_ptr(),
        len: s.len(),
        row,
        pixel,
    };
    let y = [16u8; 12];
    let uv = [128, 128, 255, 128, 128, 255, 0, 0];
    let mut f = Yuv {
        planes: [plane(&y, 4, 1), plane(&uv, 4, 2), plane(&uv[1..], 4, 2)],
        left: 1,
        top: 1,
        hd: 1,
    };
    let mut dst = [0; 12];
    unsafe { f.convert(2, 2, &mut dst) }.unwrap();
    assert_eq!(dst, [0, 0, 0, 255, 0, 0, 0, 0, 228, 0, 96, 0]);
    f.planes[2].len -= 1;
    assert!(unsafe { f.convert(2, 2, &mut dst) }.is_err());
}
