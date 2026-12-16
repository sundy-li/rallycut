//! Private benchmark helper. The Python driver verifies the derivative sidecar.
use anyhow::{ensure, Context, Result};
use std::{
    ffi::{c_char, c_void, CString},
    io::{self, Read, Write},
    ptr::NonNull,
    time::Instant,
};
const PLANE: usize = 288 * 512;
const INPUT: usize = 9 * PLANE;
const OUTPUT: usize = 3 * PLANE;
extern "C" {
    fn rc_load(path: *const c_char) -> *mut c_void;
    fn rc_close(handle: *mut c_void);
    fn rc_predict(handle: *mut c_void, input: *mut f32, n: i32, output: *mut f32) -> i32;
}
struct Model(NonNull<c_void>);
impl Drop for Model {
    fn drop(&mut self) {
        // SAFETY: owned retained handle returned by rc_load, released exactly once.
        unsafe { rc_close(self.0.as_ptr()) }
    }
}
impl Model {
    fn predict(&self, input: &mut [f32], n: usize, output: &mut [f32]) -> Result<()> {
        ensure!((1..=4).contains(&n) && input.len() == 4 * INPUT && output.len() == 4 * OUTPUT);
        let padded = if n == 1 { 1 } else { 4 };
        for i in n..padded {
            input.copy_within((n - 1) * INPUT..n * INPUT, i * INPUT);
        }
        // SAFETY: arrays have space for four windows. The synchronous call borrows
        // both allocations exclusively and does not retain them after return.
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
fn main() -> Result<()> {
    let path = CString::new(std::env::args().nth(1).context("missing package")?)?;
    let mut reader = io::stdin().lock();
    let mut writer = io::stdout().lock();
    let mut input = vec![0f32; 4 * INPUT];
    let mut output = vec![0f32; 4 * OUTPUT];
    let start = Instant::now();
    // SAFETY: nul-terminated UTF-8 package path valid for this call.
    let model =
        Model(NonNull::new(unsafe { rc_load(path.as_ptr()) }).context("Core ML load failed")?);
    writer.write_all(&start.elapsed().as_secs_f64().to_le_bytes())?;
    writer.flush()?;
    loop {
        let mut header = [0; 2];
        reader.read_exact(&mut header)?;
        let n = header[0] as usize;
        if n == 0 {
            break;
        }
        ensure!(n <= 4);
        // SAFETY: f32 accepts all bit patterns. The payload is native-endian FP32.
        let bytes = unsafe {
            std::slice::from_raw_parts_mut(input.as_mut_ptr().cast::<u8>(), 4 * n * INPUT)
        };
        reader.read_exact(bytes)?;
        let start = Instant::now();
        model.predict(&mut input, n, &mut output)?;
        writer.write_all(&start.elapsed().as_secs_f64().to_le_bytes())?;
        if header[1] != 0 {
            // SAFETY: the synchronous prediction initialized at least n output windows.
            let bytes =
                unsafe { std::slice::from_raw_parts(output.as_ptr().cast::<u8>(), 4 * n * OUTPUT) };
            writer.write_all(bytes)?;
        }
        writer.flush()?;
    }
    Ok(())
}
