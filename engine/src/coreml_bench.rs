// Link the package library carrying build.rs native Core ML link directives.
use shot_probe as _;
mod native;
use anyhow::{ensure, Context, Result};
use native::{Model, INPUT, OUTPUT};
use std::{
    io::{self, Read, Write},
    time::Instant,
};
fn main() -> Result<()> {
    let path = std::env::args().nth(1).context("missing package")?;
    let mut reader = io::stdin().lock();
    let mut writer = io::stdout().lock();
    let mut input = vec![0f32; 4 * INPUT];
    let mut output = vec![0f32; 4 * OUTPUT];
    let start = Instant::now();
    let model = Model::load(&path)?;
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
        // SAFETY: f32 accepts all bit patterns. Payload is native-endian FP32.
        let bytes = unsafe {
            std::slice::from_raw_parts_mut(input.as_mut_ptr().cast::<u8>(), 4 * n * INPUT)
        };
        reader.read_exact(bytes)?;
        let start = Instant::now();
        model.predict(&mut input, n, &mut output)?;
        writer.write_all(&start.elapsed().as_secs_f64().to_le_bytes())?;
        if header[1] != 0 {
            writer.write_all(native::bytes(&output[..n * OUTPUT]))?;
        }
        writer.flush()?;
    }
    Ok(())
}
