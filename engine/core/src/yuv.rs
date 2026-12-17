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
            #[cfg(target_arch = "aarch64")]
            let prefix = if x % 2 == 0 && l.pixel == 1 && u.pixel == 2 && v.pixel == 2 {
                // Each chroma lane reads one padding byte as well; leave the final block scalar.
                let count = w.saturating_sub(1) / 16 * 16;
                if count > 0 {
                    neon_row(
                        &yy[x..x + count],
                        &cb[x..x + count],
                        &cr[x..x + count],
                        &mut row[..3 * count],
                        [blue, gu, gv, red],
                    );
                }
                count
            } else {
                0
            };
            #[cfg(not(target_arch = "aarch64"))]
            let prefix = 0;
            for (i, p) in row.chunks_exact_mut(3).enumerate().skip(prefix) {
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
#[cfg(target_arch = "aarch64")]
unsafe fn neon_row(y: &[u8], u: &[u8], v: &[u8], out: &mut [u8], [blue, gu, gv, red]: [i32; 4]) {
    use std::arch::aarch64::*;
    for i in (0..y.len()).step_by(16) {
        let chroma = |p: &[u8]| {
            vreinterpretq_s16_u16(vsubl_u8(vld2_u8(p.as_ptr().add(i)).0, vdup_n_u8(128)))
        };
        let a = chroma(u);
        let b = chroma(v);
        let l = vld2_u8(y.as_ptr().add(i));
        let rgb = |s| {
            let lum = vreinterpretq_s16_u16(vsubl_u8(s, vdup_n_u8(16)));
            let four = |c, a, b| {
                let base = vmull_n_s16(c, 298);
                [
                    vmlal_n_s16(base, a, blue as i16),
                    vmlsl_n_s16(vmlsl_n_s16(base, a, gu as i16), b, gv as i16),
                    vmlal_n_s16(base, b, red as i16),
                ]
            };
            let lo = four(vget_low_s16(lum), vget_low_s16(a), vget_low_s16(b));
            let hi = four(vget_high_s16(lum), vget_high_s16(a), vget_high_s16(b));
            [0usize, 1, 2].map(|k| {
                vqmovun_s16(vcombine_s16(
                    vrshrn_n_s32::<8>(lo[k]),
                    vrshrn_n_s32::<8>(hi[k]),
                ))
            })
        };
        let even = rgb(l.0);
        let odd = rgb(l.1);
        let zip = |k: usize| {
            let z = vzip_u8(even[k], odd[k]);
            vcombine_u8(z.0, z.1)
        };
        vst3q_u8(
            out.as_mut_ptr().add(3 * i),
            uint8x16x3_t(zip(0), zip(1), zip(2)),
        );
    }
}
#[test]
fn interleaved_matches_planar() {
    let data: Vec<u8> = (0..1024)
        .map(|i| ((i * 143 + i / 17) % 256) as u8)
        .collect();
    let u: Vec<_> = data.iter().step_by(2).copied().collect();
    let v: Vec<_> = data[1..].iter().step_by(2).copied().collect();
    let plane = |s: &[u8], pixel| Plane {
        data: s.as_ptr(),
        len: s.len(),
        row: 128,
        pixel,
    };
    for hd in [0, 1] {
        for w in [16, 17, 32, 49, 117] {
            let mut src = Yuv {
                planes: [plane(&data, 1), plane(&data, 2), plane(&data[1..], 2)],
                left: 2,
                top: 1,
                hd,
            };
            let mut actual = vec![0; w * 7 * 3];
            let mut expected = actual.clone();
            unsafe { src.convert(w, 7, &mut actual) }.unwrap();
            src.planes[1] = Plane {
                row: 64,
                ..plane(&u, 1)
            };
            src.planes[2] = Plane {
                row: 64,
                ..plane(&v, 1)
            };
            unsafe { src.convert(w, 7, &mut expected) }.unwrap();
            assert_eq!(actual, expected);
        }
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
