//! The host supplies trusted local files; no automatic installation or downloads.
use crate::onnx::Model;
use std::{
    ffi::{c_char, CStr},
    panic::{catch_unwind, AssertUnwindSafe},
    ptr, slice,
};

/// # Safety
/// Paths are live NUL-terminated UTF-8 strings. A null library requests hash only.
#[no_mangle]
pub unsafe extern "C" fn rc_ort_verify(library: *const c_char, model: *const c_char) -> i32 {
    if model.is_null() {
        return -1;
    }
    catch_unwind(|| -> Option<i32> {
        let path = std::path::Path::new(CStr::from_ptr(model).to_str().ok()?);
        if !path.is_absolute() {
            return None;
        }
        crate::model_asset::Asset::pinned()
            .ok()?
            .verify(path)
            .ok()?;
        if !library.is_null() {
            let lib = CStr::from_ptr(library).to_str().ok()?;
            let mut out = vec![f32::NAN; 3 * 288 * 512];
            if Model::open(lib.as_ref(), path)
                .and_then(|mut m| m.predict(&vec![0.; 9 * 288 * 512], 1, &mut out))
                .is_err()
            {
                return Some(-2);
            }
        }
        Some(0)
    })
    .ok()
    .flatten()
    .unwrap_or(-1)
}
/// # Safety
/// Both arguments must point to valid NUL-terminated local UTF-8 paths.
#[no_mangle]
pub unsafe extern "C" fn rc_ort_open(library: *const c_char, model: *const c_char) -> *mut Model {
    rc_ort_open_backend(library, model, 0)
}
/// # Safety
/// Paths must be live NUL-terminated UTF-8 strings as for rc_ort_open.
#[no_mangle]
pub unsafe extern "C" fn rc_ort_open_backend(
    library: *const c_char,
    model: *const c_char,
    backend: u32,
) -> *mut Model {
    if backend > 1 || library.is_null() || model.is_null() {
        return ptr::null_mut();
    }
    catch_unwind(|| {
        let library = CStr::from_ptr(library).to_str().ok()?;
        let path = CStr::from_ptr(model).to_str().ok()?;
        Model::open_with_backend(library.as_ref(), path.as_ref(), backend == 1)
            .ok()
            .map(|m| Box::into_raw(Box::new(m)))
    })
    .ok()
    .flatten()
    .unwrap_or(ptr::null_mut())
}
/// # Safety
/// Exclusive handle, buffers as specified by RcPredict, n=1.
#[no_mangle]
pub unsafe extern "C" fn rc_ort_predict(
    model: *mut Model,
    input: *mut f32,
    n: i32,
    output: *mut f32,
) -> i32 {
    let Some(m) = model.as_mut() else {
        return -1;
    };
    if n != 1 || input.is_null() || output.is_null() {
        return -1;
    }
    match catch_unwind(AssertUnwindSafe(|| {
        m.predict(
            slice::from_raw_parts(input, 9 * 288 * 512),
            1,
            slice::from_raw_parts_mut(output, 3 * 288 * 512),
        )
    })) {
        Ok(Ok(())) => 0,
        _ => -1,
    }
}
/// # Safety
/// Close the live exclusive handle once, after all predictions have returned.
#[no_mangle]
pub unsafe extern "C" fn rc_ort_close(model: *mut Model) {
    if !model.is_null() {
        drop(Box::from_raw(model));
    }
}
