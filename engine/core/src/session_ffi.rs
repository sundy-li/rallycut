//! Opaque handles, owned output bytes. Callers retain ownership of all input slices.
use crate::{
    plan,
    session::{Geometry, Session},
};
use serde::Deserialize;
use std::{
    panic::{catch_unwind, AssertUnwindSafe},
    ptr, slice,
};

pub struct Handle {
    session: Option<Session>,
    geometry: Option<Geometry>,
    output: Vec<u8>,
    pipeline: Option<crate::frames::Pipeline>,
    collector: Option<(*mut std::ffi::c_void, crate::frames::Collect)>,
    manual: bool,
    table_bounds: Option<[f64; 4]>,
    audio: Option<crate::audio::Stream>,
}
#[no_mangle]
pub extern "C" fn rc_session_new() -> *mut Handle {
    Box::into_raw(Box::new(Handle {
        session: Some(Session::default()),
        geometry: None,
        output: vec![],
        pipeline: None,
        collector: None,
        manual: false,
        table_bounds: None,
        audio: None,
    }))
}
/// # Safety
/// Register before the first frame. Model and collector must outlive the session.
/// Submit must copy input before returning and retain no borrowed pointers.
#[no_mangle]
pub unsafe extern "C" fn rc_session_collector(
    h: *mut Handle,
    model: *mut std::ffi::c_void,
    collect: Option<crate::frames::Collect>,
) -> i32 {
    let (Some(h), Some(collect)) = (h.as_mut(), collect) else {
        return -1;
    };
    if h.pipeline.is_some() || h.session.is_none() || model.is_null() {
        return -1;
    }
    h.collector = Some((model, collect));
    0
}
/// # Safety
/// Free a live handle once, never concurrently with any other call.
#[no_mangle]
pub unsafe extern "C" fn rc_session_free(h: *mut Handle) {
    if !h.is_null() {
        drop(Box::from_raw(h));
    }
}
/// # Safety
/// Pass an exclusive live handle and a valid UTF-8 JSON buffer. Geometry stays until replaced.
#[no_mangle]
pub unsafe extern "C" fn rc_session_geometry(h: *mut Handle, src: *const u8, len: usize) -> i32 {
    let Some(h) = h.as_mut() else {
        return -1;
    };
    if src.is_null() || len > 65536 || h.session.is_none() || h.pipeline.is_some() {
        return -1;
    }
    match serde_json::from_slice(slice::from_raw_parts(src, len)) {
        Ok(g) => {
            h.geometry = Some(g);
            0
        }
        Err(_) => -1,
    }
}
/// # Safety
/// Pass an exclusive live handle before its first frame and either `count = 4`
/// with aligned normalized bounds [left, top, right, bottom], or `count = 0` to
/// clear a previously marked table.
#[no_mangle]
pub unsafe extern "C" fn rc_session_table_bounds(
    h: *mut Handle,
    bounds: *const f64,
    count: usize,
) -> i32 {
    let Some(h) = h.as_mut() else {
        return -1;
    };
    if h.session.is_none() || h.pipeline.is_some() {
        return -1;
    }
    if count == 0 {
        h.table_bounds = None;
        return 0;
    }
    if count != 4 || bounds.is_null() || !bounds.is_aligned() {
        return -1;
    }
    let b = slice::from_raw_parts(bounds, 4);
    if b.iter().any(|v| !v.is_finite() || !(0.0..=1.0).contains(v))
        || b[0] >= b[2]
        || b[1] >= b[3]
    {
        return -1;
    }
    h.table_bounds = Some([b[0], b[1], b[2], b[3]]);
    0
}
/// # Safety
/// Pass an exclusive live handle and `count` aligned triples (or null when count=0).
#[no_mangle]
pub unsafe extern "C" fn rc_session_push(
    h: *mut Handle,
    t: f64,
    raw: *const f64,
    count: usize,
) -> i32 {
    let Some(h) = h.as_mut() else {
        return -1;
    };
    if h.pipeline.is_some() || count > 8 || count > 0 && (raw.is_null() || !raw.is_aligned()) {
        return -1;
    }
    let points = if count == 0 {
        &[]
    } else {
        slice::from_raw_parts(raw.cast::<[f64; 3]>(), count)
    };
    let Some(s) = h.session.as_mut() else {
        return -1;
    };
    h.manual = true;
    let g = h.geometry.get_or_insert_with(Geometry::default);
    match catch_unwind(AssertUnwindSafe(|| s.observe(t, g, points))) {
        Ok(Ok(())) => 0,
        _ => {
            h.session = None;
            -1
        }
    }
}
/// # Safety
/// Valid exclusive session, padded BGRA rows and a synchronous predictor. The
/// predictor must not retain or alias any buffer, unwind or re-enter this session.
#[no_mangle]
pub unsafe extern "C" fn rc_session_bgra(
    h: *mut Handle,
    t: f64,
    w: u32,
    height: u32,
    src: *const u8,
    len: usize,
    stride: usize,
    model: *mut std::ffi::c_void,
    predict: Option<crate::frames::Predict>,
) -> i32 {
    if src.is_null() || len > isize::MAX as usize {
        return -1;
    }
    push_frame(
        h,
        t,
        w,
        height,
        crate::frames::Pixels::Bgra(slice::from_raw_parts(src, len), stride),
        model,
        predict,
    )
}
/// # Safety
/// Same requirements as rc_session_bgra, with readable planes for the duration of the call.
#[no_mangle]
pub unsafe extern "C" fn rc_session_yuv420(
    h: *mut Handle,
    t: f64,
    w: u32,
    height: u32,
    src: *const crate::yuv::Yuv,
    model: *mut std::ffi::c_void,
    predict: Option<crate::frames::Predict>,
) -> i32 {
    let Some(src) = src.as_ref() else {
        return -1;
    };
    push_frame(
        h,
        t,
        w,
        height,
        crate::frames::Pixels::Yuv(src),
        model,
        predict,
    )
}
unsafe fn push_frame(
    h: *mut Handle,
    t: f64,
    w: u32,
    height: u32,
    pixels: crate::frames::Pixels<'_>,
    model: *mut std::ffi::c_void,
    predict: Option<crate::frames::Predict>,
) -> i32 {
    let (Some(h), Some(predict)) = (h.as_mut(), predict) else {
        return -1;
    };
    if h.manual || h.geometry.is_some() {
        return -1;
    }
    let Some(session) = h.session.as_mut() else {
        return -1;
    };
    if h.pipeline.is_none() {
        h.pipeline = crate::frames::Pipeline::new(w as usize, height as usize);
    }
    let Some(pipeline) = h.pipeline.as_mut() else {
        return -1;
    };
    pipeline.collector = h.collector;
    if h.collector.is_some_and(|(m, _)| m != model) || !pipeline.matches(w, height) {
        return -1;
    }
    match catch_unwind(AssertUnwindSafe(|| {
        pipeline.push(session, t, pixels, model, predict)
    })) {
        Ok(Ok(cut)) => i32::from(cut),
        _ => {
            h.session = None;
            -1
        }
    }
}
/// # Safety
/// Exclusive session; data points to len readable interleaved PCM16LE bytes.
#[no_mangle]
pub unsafe extern "C" fn rc_session_pcm(
    h: *mut Handle,
    pts: f64,
    rate: u32,
    channels: u32,
    data: *const u8,
    len: usize,
) -> i32 {
    let Some(h) = h.as_mut() else {
        return -1;
    };
    if h.session.is_none() || data.is_null() || len == 0 || len > isize::MAX as usize {
        return -1;
    }
    match catch_unwind(AssertUnwindSafe(|| {
        h.audio
            .get_or_insert_with(|| crate::audio::Stream::new(rate, pts))
            .feed(
                pts,
                rate,
                channels as usize,
                slice::from_raw_parts(data, len),
            )
    })) {
        Ok(Ok(())) => 0,
        _ => {
            h.audio = None;
            -1
        }
    }
}
/// Move a completed audio stream without retaining a second session pointer.
/// # Safety
/// Both handles must be live, distinct and exclusively owned after worker join.
#[no_mangle]
pub unsafe extern "C" fn rc_session_take_audio(video: *mut Handle, audio: *mut Handle) -> i32 {
    if video == audio {
        return -1;
    }
    let (Some(dst), Some(src)) = (video.as_mut(), audio.as_mut()) else {
        return -1;
    };
    if dst.session.is_none()
        || dst.audio.is_some()
        || src.session.is_none()
        || src.pipeline.is_some()
    {
        return -1;
    }
    dst.audio = src.audio.take();
    0
}
#[derive(Deserialize)]
struct Final {
    #[serde(default)]
    video_origin: f64,
    #[serde(default)]
    discard_audio: bool,
    duration: f64,
    #[serde(default)]
    cuts: Vec<f64>,
    #[serde(default)]
    impacts: Vec<f64>,
    #[serde(default)]
    gap: f64,
}
/// # Safety
/// Pass a live exclusive handle, valid JSON bytes, and a disjoint writable length pointer.
/// Output is borrowed until the next result call or handle destruction.
#[no_mangle]
pub unsafe extern "C" fn rc_session_result(
    h: *mut Handle,
    operation: u32,
    src: *const u8,
    len: usize,
    out: *mut usize,
) -> *const u8 {
    if out.is_null() || !out.is_aligned() {
        return ptr::null();
    }
    *out = 0;
    let Some(h) = h.as_mut() else {
        return ptr::null();
    };
    if src.is_null() || len > isize::MAX as usize {
        return ptr::null();
    }
    let bytes = slice::from_raw_parts(src, len);
    let result = catch_unwind(AssertUnwindSafe(|| -> Option<Vec<u8>> {
        match operation {
            0 => {
                let mut args: Final = serde_json::from_slice(bytes).ok()?;
                let mut log = None;
                if let Some(mut p) = h.pipeline.take() {
                    p.drain(h.session.as_mut()?).ok()?;
                    args.cuts = p.cuts;
                    log = p.log;
                }
                let audio = h.audio.take().filter(|_| !args.discard_audio);
                let has_audio = audio.is_some();
                if let Some(stream) = audio {
                    args.impacts = stream
                        .finish()
                        .into_iter()
                        .map(|t| t - args.video_origin)
                        .filter(|&t| t >= 0. && t <= args.duration)
                        .collect();
                    args.impacts.sort_by(f64::total_cmp);
                }
                let count = args.impacts.len();
                let finish = |s: Session| {
                    s.finish(
                        args.duration,
                        args.cuts.clone(),
                        args.impacts.clone(),
                        args.gap,
                    )
                };
                let mut result = finish(h.session.take()?).ok()?;
                if let Some(log) = log {
                    let manual = h.table_bounds;
                    let seed = manual.map(Vec::from);
                    let (coverage, filtered) = crate::play_zone::table_filtered(
                        &log,
                        manual,
                        manual.is_some(),
                        &result,
                        finish,
                    )
                    .ok()?;
                    let applied = filtered.is_some();
                    let table_used = if applied {
                        seed.clone().unwrap_or_else(|| {
                            log.iter()
                                .rev()
                                .find(|f| f.3.len() == 4)
                                .map(|f| f.3.clone())
                                .unwrap_or_default()
                        })
                    } else {
                        vec![]
                    };
                    if let Some(filtered) = filtered {
                        result = filtered;
                    }
                    result["table_filter"] = serde_json::json!({
                        "seed": seed.map(|v| serde_json::json!(v)).unwrap_or(serde_json::Value::Null),
                        "manual": manual.is_some(),
                        "coverage": coverage,
                        "applied": applied,
                        "table_used": table_used,
                    });
                }
                if has_audio {
                    result["audio_impacts"] = serde_json::json!(count);
                }
                serde_json::to_vec(&result).ok()
            }
            2 => {
                let cuts = h
                    .pipeline
                    .as_ref()
                    .map(|p| p.cuts.clone())
                    .unwrap_or_default();
                serde_json::to_vec(&h.session.as_ref()?.snapshot(cuts)).ok()
            }
            1 => {
                let request: plan::Request = serde_json::from_slice(bytes).ok()?;
                serde_json::to_vec(&request.build().ok()?).ok()
            }
            _ => None,
        }
    }));
    if let Ok(Some(data)) = result {
        h.output = data;
        *out = h.output.len();
        return h.output.as_ptr();
    }
    ptr::null()
}
#[test]
fn manual_table_bounds_validation() {
    unsafe {
        let h = rc_session_new();
        let good = [0.2, 0.3, 0.8, 0.7];
        assert_eq!(rc_session_table_bounds(h, good.as_ptr(), 4), 0);
        assert_eq!(rc_session_table_bounds(h, ptr::null(), 0), 0);
        assert_eq!(rc_session_table_bounds(h, good.as_ptr(), 3), -1);
        let mut bad = good;
        bad[0] = 0.9;
        assert_eq!(rc_session_table_bounds(h, bad.as_ptr(), 4), -1);
        bad = good;
        bad[2] = f64::NAN;
        assert_eq!(rc_session_table_bounds(h, bad.as_ptr(), 4), -1);
        assert_eq!(rc_session_table_bounds(ptr::null_mut(), good.as_ptr(), 4), -1);
        rc_session_free(h);
    }
}

#[test]
fn no_geometry_no_fault() {
    unsafe {
        let h = rc_session_new();
        let input = br#"{"duration":1}"#;
        let mut len = 0;
        for i in 0..15 {
            let raw = [0.1 + 0.03 * i as f64, 0.5, 0.95];
            assert_eq!(rc_session_push(h, i as f64 * 0.04, raw.as_ptr(), 1), 0);
        }
        let p = rc_session_result(h, 0, input.as_ptr(), input.len(), &mut len);
        assert!(!p.is_null());
        let result: serde_json::Value =
            serde_json::from_slice(slice::from_raw_parts(p, len)).unwrap();
        assert_eq!(result["tracks"].as_array().unwrap().len(), 1);
        assert_eq!(result["rally_events"], serde_json::json!([]));
        assert_eq!(rc_session_push(h, 1., ptr::null(), 0), -1);
        rc_session_free(h);
    }
}
