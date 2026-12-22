//! Shared local algorithms. Decoders and inference backends live in platform hosts.
pub mod activity;
pub mod affine;
pub mod audio;
pub mod batch;
mod ffi;
mod frames;
pub mod geometry;
pub mod hotspots;
mod lines;
pub mod model_asset;
mod motion;
pub mod net;
#[cfg(feature = "ort")]
pub mod onnx;
#[cfg(feature = "ort")]
mod ort_ffi;
pub mod peaks;
pub mod plan;
pub mod play_area;
pub mod play_zone;
pub mod rallies;
pub mod serves;
pub mod session;
mod session_ffi;
pub mod surface;
pub mod table;
pub mod tracking;
pub mod transits;
pub mod validity;
mod yuv;
pub use motion::Monitor;
const N: usize = 32 * 18;
type Thumb = [u8; N];
fn gray(p: &[u8]) -> u32 {
    (3735 * u32::from(p[0]) + 19235 * u32::from(p[1]) + 9798 * u32::from(p[2]) + 16384) >> 15
}
fn candidate(a: &Thumb, b: &Thumb) -> bool {
    let mut cells = [0u32; 12];
    for (i, (&x, &y)) in a.iter().zip(b).enumerate() {
        cells[i / 192 * 4 + i % 32 / 8] += u32::from(x.abs_diff(y));
    }
    let sum = cells.iter().sum::<u32>();
    if sum < 9 * 576 || cells.iter().filter(|&&v| v >= 9 * 48).count() < 10 {
        return false;
    }
    if sum >= 18 * 576 {
        return true;
    }
    let mut hist = [[0u32; 32]; 2];
    for (counts, map) in hist.iter_mut().zip([a, b]) {
        for &v in map {
            counts[usize::from(v >> 3)] += 1;
        }
    }
    // Bhattacharyya coefficient is invariant under L2 normalization.
    let overlap: f64 = hist[0]
        .iter()
        .zip(hist[1])
        .map(|(&x, y)| f64::from(x * y).sqrt())
        .sum();
    overlap <= 576. * (1. - 0.1 * 0.1)
}
/// Returns -1 for unsupported layout, 0 for no candidate, 1 for candidate.
/// # Safety
/// `data` must reference w*h*3 packed BGR bytes. `prev` and `dst` must be
/// disjoint initialized 576-byte arrays, with exclusive access to `dst`.
#[no_mangle]
pub unsafe extern "C" fn rc_probe(
    data: *const u8,
    w: usize,
    h: usize,
    prev: *const Thumb,
    dst: *mut Thumb,
) -> i32 {
    if w == 0 || h == 0 || !w.is_multiple_of(64) || !h.is_multiple_of(36) || w > 32768 || h > 32768
    {
        return -1;
    }
    let (data, prev, dst) = unsafe {
        (
            std::slice::from_raw_parts(data, w * h * 3),
            &*prev,
            &mut *dst,
        )
    };
    let dx = w / 64 * 3;
    let dy = h / 36 * w * 3;
    for (i, p) in dst.iter_mut().enumerate() {
        let k = i / 32 * 2 * dy + i % 32 * 2 * dx;
        *p = ((gray(&data[k..])
            + gray(&data[k + dx..])
            + gray(&data[k + dy..])
            + gray(&data[k + dy + dx..])
            + 2)
            >> 2) as u8;
    }
    i32::from(candidate(prev, dst))
}
#[test]
fn coverage() {
    let a = [0; N];
    let mut b = [18; N];
    assert!(candidate(&a, &b));
    b[..192].fill(0);
    assert!(!candidate(&a, &b));
    assert!(!candidate(&a, &[8; N]));
    assert!(candidate(&a, &[9; N]));
}
