//! VideoToolbox hardware decoding (macOS). Frames are copied back to system memory
//! (NV12 or P010) before the existing BGR conversion, so everything after decoding is unchanged.
use anyhow::Result;
use ffmpeg_next::{codec, ffi, format::Pixel, util::frame::Video};

#[cfg(target_os = "macos")]
unsafe extern "C" fn pick(
    ctx: *mut ffi::AVCodecContext,
    formats: *const ffi::AVPixelFormat,
) -> ffi::AVPixelFormat {
    let mut p = formats;
    while *p != ffi::AVPixelFormat::AV_PIX_FMT_NONE {
        if *p == ffi::AVPixelFormat::AV_PIX_FMT_VIDEOTOOLBOX {
            return *p;
        }
        p = p.add(1);
    }
    // The stream cannot use VideoToolbox (profile, size): FFmpeg's software choice.
    ffi::avcodec_default_get_format(ctx, formats)
}

/// Attach a VideoToolbox device before the decoder is opened. Returns false (software
/// decoding) when disabled, unavailable on this platform, or the device cannot be created.
/// RALLYCUT_HWDECODE: unset = only above 1920x1080 (at 1080p and below software decoding is
/// as fast or faster, measured on the regression videos), "1" = always, "0" = never.
pub fn attach(context: &mut codec::context::Context) -> bool {
    let mode = std::env::var("RALLYCUT_HWDECODE").unwrap_or_default();
    let large = unsafe {
        let c = context.as_ptr();
        (*c).width as i64 * (*c).height as i64 > 1920 * 1080
    };
    if mode == "0" || (mode != "1" && !large) {
        return false;
    }
    #[cfg(target_os = "macos")]
    unsafe {
        let mut device = std::ptr::null_mut();
        if ffi::av_hwdevice_ctx_create(
            &mut device,
            ffi::AVHWDeviceType::AV_HWDEVICE_TYPE_VIDEOTOOLBOX,
            std::ptr::null(),
            std::ptr::null_mut(),
            0,
        ) < 0
        {
            return false;
        }
        let c = context.as_mut_ptr();
        // The codec context owns the reference and releases it when freed.
        (*c).hw_device_ctx = device;
        (*c).get_format = Some(pick);
        true
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = context;
        false
    }
}

pub fn is_hardware(frame: &Video) -> bool {
    unsafe { (*frame.as_ptr()).format == ffi::AVPixelFormat::AV_PIX_FMT_VIDEOTOOLBOX as i32 }
}

/// Replace a hardware frame with its system-memory copy; software frames are left as they are.
/// NV12 is split into planar YUV420P, the software decoder's format, so the BGR conversion
/// takes the same path and output stays bit-identical to software decoding.
pub fn download(frame: &mut Video) -> Result<()> {
    if !is_hardware(frame) {
        return Ok(());
    }
    let mut sw = Video::empty();
    let r = unsafe { ffi::av_hwframe_transfer_data(sw.as_mut_ptr(), frame.as_ptr(), 0) };
    if r < 0 {
        return Err(ffmpeg_next::Error::from(r).into());
    }
    unsafe {
        ffi::av_frame_copy_props(sw.as_mut_ptr(), frame.as_ptr());
    }
    *frame = if sw.format() == Pixel::NV12 { planar(&sw) } else { sw };
    Ok(())
}

fn planar(nv12: &Video) -> Video {
    let (w, h) = (nv12.width() as usize, nv12.height() as usize);
    let mut out = Video::new(Pixel::YUV420P, w as u32, h as u32);
    unsafe {
        ffi::av_frame_copy_props(out.as_mut_ptr(), nv12.as_ptr());
    }
    let (ys, uvs) = (nv12.stride(0), nv12.stride(1));
    let (oy, ou, ov) = (out.stride(0), out.stride(1), out.stride(2));
    for r in 0..h {
        let src = &nv12.data(0)[r * ys..r * ys + w];
        out.data_mut(0)[r * oy..r * oy + w].copy_from_slice(src);
    }
    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
    for r in 0..ch {
        let src = nv12.data(1)[r * uvs..r * uvs + 2 * cw].to_vec();
        let u = &mut out.data_mut(1)[r * ou..r * ou + cw];
        for (d, s) in u.iter_mut().zip(src.chunks_exact(2)) {
            *d = s[0];
        }
        let v = &mut out.data_mut(2)[r * ov..r * ov + cw];
        for (d, s) in v.iter_mut().zip(src.chunks_exact(2)) {
            *d = s[1];
        }
    }
    out
}
