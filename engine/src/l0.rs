//! L0 detection cache: dump scored-frame evidence once, replay tracking / rally
//! rules without another decode or model pass.
use anyhow::{ensure, Context, Result};
use rallycut_core::play_zone::{self, Scored};
use rallycut_core::session::{Geometry, Session};
use serde_json::{json, Value};
use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;

pub const FORMAT: &str = "rallycut-l0";
pub const VERSION: u32 = 2;

pub struct Document {
    pub format: String,
    pub version: u32,
    pub duration: f64,
    pub impacts: Vec<f64>,
    pub cuts: Vec<f64>,
    pub seed: Option<[f64; 4]>,
    pub manual: bool,
    pub table: bool,
    pub gap: f64,
    pub log: Vec<Scored>,
    pub decoded_frames: usize,
    pub hardware_decode: bool,
}

impl Document {
    fn to_value(&self) -> Value {
        json!({
            "format": self.format,
            "version": self.version,
            "duration": self.duration,
            "impacts": self.impacts,
            "cuts": self.cuts,
            "seed": self.seed,
            "manual": self.manual,
            "table": self.table,
            "gap": self.gap,
            "log": self.log,
            "decoded_frames": self.decoded_frames,
            "hardware_decode": self.hardware_decode,
        })
    }

    fn from_value(value: Value) -> Result<Self> {
        let format = value["format"].as_str().unwrap_or_default().to_string();
        let version = value["version"].as_u64().unwrap_or(0) as u32;
        ensure!(format == FORMAT && version == VERSION, "unsupported L0 dump");
        let duration = value["duration"].as_f64().context("L0 duration")?;
        let impacts = serde_json::from_value(value["impacts"].clone()).unwrap_or_default();
        let cuts = serde_json::from_value(value["cuts"].clone()).unwrap_or_default();
        let seed = serde_json::from_value(value["seed"].clone()).ok();
        let log: Vec<Scored> = serde_json::from_value(value["log"].clone()).context("L0 log")?;
        ensure!(duration.is_finite() && duration > 0. && !log.is_empty(), "empty L0 dump");
        Ok(Self {
            format,
            version,
            duration,
            impacts,
            cuts,
            seed,
            manual: value["manual"].as_bool().unwrap_or(false),
            table: value["table"].as_bool().unwrap_or(true),
            gap: value["gap"].as_f64().unwrap_or(0.),
            log,
            decoded_frames: value["decoded_frames"].as_u64().unwrap_or(0) as usize,
            hardware_decode: value["hardware_decode"].as_bool().unwrap_or(false),
        })
    }
}

pub fn write(path: impl AsRef<Path>, document: &Document) -> Result<()> {
    let path = path.as_ref();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file = File::create(path).with_context(|| format!("create L0 dump {}", path.display()))?;
    serde_json::to_writer(BufWriter::new(file), &document.to_value())?;
    Ok(())
}

pub fn load(path: impl AsRef<Path>) -> Result<Document> {
    let path = path.as_ref();
    let value: Value = serde_json::from_reader(BufReader::new(
        File::open(path).with_context(|| format!("open L0 dump {}", path.display()))?,
    ))?;
    Document::from_value(value)
}

fn observe_all(document: &Document, table: bool) -> Result<Session> {
    let mut session = Session::default();
    for (t, shot, start, bounds, raw) in &document.log {
        let geometry = if table {
            Geometry {
                shot: *shot,
                start: *start,
                ..Default::default()
            }
        } else {
            Geometry {
                shot: *shot,
                start: *start,
                bounds: bounds.clone(),
                ..Default::default()
            }
        };
        session.observe(*t, &geometry, raw)?;
    }
    Ok(session)
}

/// Replay L1/L2 on dumped raw candidates. Hotspots and the table filter follow
/// the current process environment, matching a fresh desktop analysis.
pub fn replay(document: Document) -> Result<Value> {
    let table = document.table && std::env::var("RALLYCUT_TABLE").as_deref() != Ok("0");
    let session = observe_all(&document, table)?;
    let mut result = session.finish(
        document.duration,
        document.cuts.clone(),
        document.impacts.clone(),
        document.gap,
    )?;
    if table {
        let (coverage, filtered) = play_zone::table_filtered(
            &document.log,
            document.seed,
            document.manual,
            &result,
            |session| {
                session.finish(
                    document.duration,
                    document.cuts.clone(),
                    document.impacts.clone(),
                    document.gap,
                )
            },
        )?;
        let applied = filtered.is_some();
        if let Some(filtered) = filtered {
            result = filtered;
        }
        result["table_filter"] = json!({
            "seed": document.seed,
            "manual": document.manual,
            "coverage": coverage,
            "applied": applied,
        });
    }
    result["decoded_frames"] = json!(document.decoded_frames);
    result["hardware_decode"] = json!(document.hardware_decode);
    Ok(result)
}

pub fn replay_path(path: &str) -> Result<Value> {
    replay(load(path)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_roundtrip_keeps_empty_scene_empty() {
        let document = Document {
            format: FORMAT.into(),
            version: VERSION,
            duration: 1.0,
            impacts: vec![],
            cuts: vec![],
            seed: None,
            manual: false,
            table: false,
            gap: 0.,
            log: vec![
                (0.0, 0, 0.0, vec![], vec![]),
                (0.4, 0, 0.0, vec![], vec![]),
                (0.8, 0, 0.0, vec![], vec![]),
            ],
            decoded_frames: 3,
            hardware_decode: false,
        };
        let result = replay(document).unwrap();
        assert_eq!(result["rallies"].as_array().unwrap().len(), 0);
        assert_eq!(result["decoded_frames"], 3);
    }
}
