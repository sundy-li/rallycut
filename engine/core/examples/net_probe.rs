//! Read one JSON rectangle per line followed by 960x540 BGR24 bytes.
use std::io::{self, BufRead, Read};
fn main() -> anyhow::Result<()> {
    let mut input = io::stdin().lock();
    let mut frame = vec![0; 960 * 540 * 3];
    loop {
        let mut line = String::new();
        if input.read_line(&mut line)? == 0 {
            return Ok(());
        }
        input.read_exact(&mut frame)?;
        if line.trim() == "table" {
            let sample = rallycut_core::table::probe(&frame, 0.).unwrap();
            println!("{}", serde_json::to_string(&sample.items)?);
            continue;
        }
        let bounds = serde_json::from_str(&line)?;
        let result = rallycut_core::net::side_net(&frame, bounds, "side-color-rim");
        println!("{}", serde_json::to_string(&result)?);
    }
}
