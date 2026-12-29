//! Portable skill output: the same compact `rallycut.segments` document the
//! Python headless entry used to build, now produced by the Rust engine itself.
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};

/// `HH:MM:SS.mmm`, matching the skill's timecode contract.
fn timecode(seconds: f64) -> String {
    let millis = (seconds * 1000.0).round() as u64;
    let (hours, millis) = (millis / 3_600_000, millis % 3_600_000);
    let (minutes, millis) = (millis / 60_000, millis % 60_000);
    let (secs, millis) = (millis / 1000, millis % 1000);
    format!("{hours:02}:{minutes:02}:{secs:02}.{millis:03}")
}

fn number(value: Option<&Value>) -> f64 {
    value.and_then(Value::as_f64).unwrap_or(0.0)
}

/// Build the skill document. `source` is the ffprobe/fingerprint metadata the
/// launcher supplies; `result` is the finished Rust session result.
pub fn document(
    source: Value,
    result: &Value,
    model: &str,
    weights: &str,
    elapsed: f64,
    frames: usize,
    hardware: bool,
    audio_count: usize,
    cuts: usize,
    table_used: Vec<f64>,
    min_duration: f64,
    include_tracks: bool,
) -> Result<Value> {
    ensure!(min_duration.is_finite() && min_duration >= 0., "min-duration must be finite and nonnegative");
    let rallies = result["rallies"].as_array().context("missing rallies")?;
    let tracks = result["tracks"].as_array().context("missing tracks")?;
    let mut segments = Vec::new();
    let mut ordered: Vec<&Value> = rallies.iter().collect();
    ordered.sort_by(|a, b| number(a.get("start")).total_cmp(&number(b.get("start"))));
    for rally in ordered {
        let start = number(rally.get("start"));
        let duration = number(rally.get("end")) - start;
        if duration < min_duration {
            continue;
        }
        let mut item = rally.clone();
        let object = item.as_object_mut().context("rally must be an object")?;
        object.insert("duration".into(), json!((duration * 1e6).round() / 1e6));
        object.insert("start_timecode".into(), json!(timecode(start)));
        object.insert("end_timecode".into(), json!(timecode(number(rally.get("end")))));
        object.insert("review_required".into(), json!(true));
        segments.push(item);
    }
    let summary = json!({
        "method": model, "weights_sha256": weights,
        "implementation": "rust-local-v1", "device": device_label(),
        "precision": precision_label(), "batch_size": 4,
        "decoder": "rust-ffmpeg", "decode_format": "rust-ffmpeg-bgr24",
        "hardware_decode": hardware, "elapsed_seconds": elapsed,
        "decoded_frames": frames,
        "sampled_frames": result["sampled_frames"],
        "detection_frames": result["detection_frames"],
        "track_count": tracks.len(), "camera_cuts": cuts, "scene_changes": cuts,
        "audio_impacts": audio_count,
        "processing_fps": if elapsed > 0. { frames as f64 / elapsed } else { 0. },
        "analysis_fps": if elapsed > 0. { frames as f64 / elapsed } else { 0. },
        "table_mode": if table_used.is_empty() { "off" } else { "optional" },
        "table_bounds": table_used, "geometry_available": false,
        "table_segments": [], "net_region": serde_json::Value::Null,
        "calibration_jump_budget": 0, "calibration_jump_samples": 0,
        "calibration_jump_windows": 0, "calibration_search_extent_seconds": 0,
        "rally_events": result["rally_events"],
        "warnings": ["Rust 独立模式未启用桌面几何，不判断触网或出界。"],
        "candidate_count": rallies.len(), "output_count": segments.len(),
        "min_duration": min_duration,
    });
    let mut document = json!({
        "schema_version": 1, "kind": "rallycut.segments", "origin": "fresh_analysis",
        "source": source, "model": model, "review_required": true,
        "segments": segments, "summary": summary,
        "runtime_digest": std::env::var("RALLYCUT_SKILL_RUNTIME_DIGEST").ok(),
    });
    if include_tracks {
        document["tracks"] = json!(tracks);
    }
    Ok(document)
}

fn device_label() -> &'static str {
    if cfg!(feature = "coreml") { "coreml" } else { "onnx" }
}

fn precision_label() -> &'static str {
    if cfg!(feature = "coreml") { "fp16" } else { "fp32" }
}

pub fn min_duration() -> Result<f64> {
    Ok(std::env::var("RALLYCUT_SKILL_MIN_DURATION")
        .unwrap_or_default()
        .parse()
        .unwrap_or(0.0))
}

pub fn include_tracks() -> bool {
    std::env::var("RALLYCUT_SKILL_INCLUDE_TRACKS").as_deref() == Ok("1")
}

pub fn source() -> Result<Value> {
    let raw = std::env::var("RALLYCUT_SKILL_SOURCE").context("missing RALLYCUT_SKILL_SOURCE")?;
    serde_json::from_str(&raw).context("invalid RALLYCUT_SKILL_SOURCE")
}

#[test]
fn timecode_rounds_up() {
    assert_eq!(timecode(59.9999), "00:01:00.000");
    assert_eq!(timecode(0.1), "00:00:00.100");
}
