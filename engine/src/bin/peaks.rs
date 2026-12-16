//! Standalone benchmark: little-endian FP32 heatmaps on stdin, one JSON reply per batch.
use anyhow::{ensure, Result};
use std::{
    io::{self, Read},
    time::Instant,
};
#[path = "../peaks.rs"]
mod peaks;
use peaks::{Peaks, H, W};
fn main() -> Result<()> {
    let mut input = io::stdin().lock();
    let mut peaks = Peaks::default();
    loop {
        let mut header = [0; 12];
        input.read_exact(&mut header)?;
        let mut fields = header
            .chunks_exact(4)
            .map(|x| u32::from_le_bytes(x.try_into().unwrap()) as usize);
        let (n, w, h) = (
            fields.next().unwrap(),
            fields.next().unwrap(),
            fields.next().unwrap(),
        );
        if n == 0 {
            break;
        }
        ensure!(n <= 12 && w > 0 && h > 0);
        let mut bytes = vec![0; n * W * H * 4];
        input.read_exact(&mut bytes)?;
        let data: Vec<_> = bytes
            .chunks_exact(4)
            .map(|x| f32::from_le_bytes(x.try_into().unwrap()))
            .collect();
        let start = Instant::now();
        let result: Vec<_> = data
            .chunks_exact(W * H)
            .map(|m| peaks.run(m, w as f64, h as f64))
            .collect();
        println!(
            "{}",
            serde_json::json!([start.elapsed().as_secs_f64(), result])
        );
    }
    Ok(())
}
