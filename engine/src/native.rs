//! Private experiment; the Python driver verifies the package sidecar.
use anyhow::{ensure, Context, Result};
use std::{
    ffi::{c_char, c_void, CString},
    ptr::NonNull,
};
pub const INPUT: usize = 9 * 288 * 512;
pub const OUTPUT: usize = 3 * 288 * 512;
extern "C" {
    fn rc_load(path: *const c_char) -> *mut c_void;
    fn rc_close(handle: *mut c_void);
    fn rc_predict(handle: *mut c_void, input: *mut f32, n: i32, output: *mut f32) -> i32;
}
pub struct Model(NonNull<c_void>);
impl Drop for Model {
    fn drop(&mut self) {
        // SAFETY: release the retained handle exactly once.
        unsafe { rc_close(self.0.as_ptr()) }
    }
}
impl Model {
    pub fn load(path: &str) -> Result<Self> {
        let path = CString::new(path)?;
        // SAFETY: nul-terminated UTF-8 path valid through this synchronous call.
        Ok(Self(
            NonNull::new(unsafe { rc_load(path.as_ptr()) }).context("Core ML load failed")?,
        ))
    }
    pub fn predict(&self, input: &mut [f32], n: usize, output: &mut [f32]) -> Result<()> {
        ensure!((1..=4).contains(&n) && input.len() == 4 * INPUT && output.len() == 4 * OUTPUT);
        let padded = if n == 1 { 1 } else { 4 };
        for i in n..padded {
            input.copy_within((n - 1) * INPUT..n * INPUT, i * INPUT);
        }
        // SAFETY: both buffers have room for four windows. The bridge borrows
        // them exclusively and synchronously; it retains neither pointer.
        let status = unsafe {
            rc_predict(
                self.0.as_ptr(),
                input.as_mut_ptr(),
                padded as i32,
                output.as_mut_ptr(),
            )
        };
        ensure!(status == 0, "Core ML prediction error {status}");
        Ok(())
    }
}
pub fn bytes(values: &[f32]) -> &[u8] {
    // SAFETY: initialized f32 has no padding; borrow cannot outlive values.
    unsafe { std::slice::from_raw_parts(values.as_ptr().cast(), std::mem::size_of_val(values)) }
}
