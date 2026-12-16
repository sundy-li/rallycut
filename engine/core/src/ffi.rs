use crate::{
    affine::{rgb_chw, Affine},
    peaks::{Peaks, H, W},
};
use std::slice;

pub struct FrameContext {
    width: usize,
    height: usize,
    affine: Affine,
    peaks: Peaks,
}

#[no_mangle]
pub extern "C" fn rc_frame_new(width: u32, height: u32) -> *mut FrameContext {
    if !(1..=8192).contains(&width) || !(1..=8192).contains(&height) {
        return std::ptr::null_mut();
    }
    Box::into_raw(Box::new(FrameContext {
        width: width as usize,
        height: height as usize,
        affine: Affine::new(width, height),
        peaks: Peaks::default(),
    }))
}

/// # Safety
/// Pass null or a live handle exactly once, with no concurrent calls.
#[no_mangle]
pub unsafe extern "C" fn rc_frame_free(ctx: *mut FrameContext) {
    if !ctx.is_null() {
        drop(Box::from_raw(ctx));
    }
}

/// # Safety
/// Exclusive live handle and disjoint buffers valid for the supplied byte counts.
#[no_mangle]
pub unsafe extern "C" fn rc_prepare_bgr(
    ctx: *mut FrameContext,
    src: *const u8,
    len: usize,
    stride: usize,
    out: *mut u8,
    capacity: usize,
) -> i32 {
    let Some(c) = ctx.as_mut() else { return -1 };
    if src.is_null()
        || out.is_null()
        || stride < c.width * 3
        || len > isize::MAX as usize
        || len / stride < c.height
        || capacity < W * H * 3
    {
        return -1;
    }
    let bgr = c.affine.apply(slice::from_raw_parts(src, len), stride);
    rgb_chw(bgr, slice::from_raw_parts_mut(out, W * H * 3));
    0
}

/// # Safety
/// Exclusive live handle and disjoint, aligned buffers with lengths in elements.
#[no_mangle]
pub unsafe extern "C" fn rc_decode_heatmap(
    ctx: *mut FrameContext,
    map: *const f32,
    len: usize,
    out: *mut f64,
    capacity: usize,
) -> i32 {
    let Some(c) = ctx.as_mut() else { return -1 };
    if map.is_null() || out.is_null() || len != W * H || capacity < 24 {
        return -1;
    }
    let points = c.peaks.run(
        slice::from_raw_parts(map, len),
        c.width as f64,
        c.height as f64,
    );
    slice::from_raw_parts_mut(out, points.len() * 3).copy_from_slice(points.as_flattened());
    points.len() as i32
}

#[test]
fn padded_frame_and_heatmap() {
    let ctx = rc_frame_new(512, 288);
    let stride = W * 3 + 16;
    let mut src = vec![0; stride * H];
    src[stride..stride + 3].copy_from_slice(&[1, 2, 3]);
    let mut out = vec![0; W * H * 3];
    let mut map = vec![0.; W * H];
    map[100 * W + 256] = 1.;
    let mut points = [0.; 24];
    unsafe {
        assert_eq!(
            rc_prepare_bgr(ctx, src.as_ptr(), 1, stride, out.as_mut_ptr(), out.len()),
            -1
        );
        assert_eq!(
            rc_prepare_bgr(
                ctx,
                src.as_ptr(),
                src.len(),
                stride,
                out.as_mut_ptr(),
                out.len()
            ),
            0
        );
        assert_eq!([out[W], out[W * H + W], out[2 * W * H + W]], [3, 2, 1]);
        assert_eq!(
            rc_decode_heatmap(ctx, map.as_ptr(), map.len(), points.as_mut_ptr(), 24),
            1
        );
        assert_eq!(points[0], 0.5);
        rc_frame_free(ctx);
    }
}
