//! Diagnostic: probe tables on sampled frames, at several vertical offsets of the 960x540 search band.
//! stdin: raw BGR24 960x540 frames (e.g. `ffmpeg -vf fps=1/5,scale=960:540:flags=area -f rawvideo -pix_fmt bgr24 -`)
//! args: <seconds between frames> <offset>...   stdout: one JSON line per frame and offset with candidates found.
use std::io::Read;

fn main() {
    let args: Vec<f64> = std::env::args()
        .skip(1)
        .map(|a| a.parse().unwrap())
        .collect();
    let (step, offsets) = (args[0], &args[1..]);
    let mut frame = vec![0u8; 960 * 540 * 3];
    let mut stdin = std::io::stdin().lock();
    let mut k = 0;
    while stdin.read_exact(&mut frame).is_ok() {
        for &dy in offsets {
            let dy = dy as usize;
            let mut shifted = vec![0u8; frame.len()];
            shifted[..(540 - dy) * 2880].copy_from_slice(&frame[dy * 2880..]);
            let items: Vec<_> = rallycut_core::table::probe(&shifted, k as f64 * step)
                .map(|s| s.items)
                .unwrap_or_default()
                .into_iter()
                .map(|c| {
                    let [l, t, r, b] = c.bounds;
                    serde_json::json!({"bounds":[l, t + dy as f64, r, b + dy as f64],"score":c.score,"method":c.method})
                })
                .collect();
            println!(
                "{}",
                serde_json::json!({"t": k as f64 * step, "offset": dy, "items": items})
            );
        }
        k += 1;
    }
}
