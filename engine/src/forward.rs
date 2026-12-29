//! Model is created and destroyed on its owner thread. Two FP32 slots allow
//! CPU preprocessing of the next batch while Core ML reads the previous one.
use crate::batch::Normalizer;
const OUTPUT: usize = 3 * 288 * 512;
enum Backend {
    #[cfg(feature = "coreml")]
    Apple(crate::native::Model),
    #[cfg(feature = "ort")]
    Onnx(Box<rallycut_core::onnx::Model>),
}
impl Backend {
    fn load(path: &str) -> Result<Self> {
        #[cfg(feature = "ort")]
        if path.ends_with(".onnx") {
            let library =
                std::env::var_os("RALLYCUT_ORT_LIBRARY").context("missing RALLYCUT_ORT_LIBRARY")?;
            return Ok(Self::Onnx(Box::new(rallycut_core::onnx::Model::open(
                std::path::Path::new(&library),
                path.as_ref(),
            )?)));
        }
        #[cfg(feature = "coreml")]
        {
            Ok(Self::Apple(crate::native::Model::load(path)?))
        }
        #[cfg(not(feature = "coreml"))]
        anyhow::bail!("expected .onnx model")
    }
    fn predict(&mut self, input: &mut [f32], n: usize, output: &mut [f32]) -> Result<()> {
        match self {
            #[cfg(feature = "coreml")]
            Self::Apple(m) => m.predict(input, n, output),
            #[cfg(feature = "ort")]
            Self::Onnx(m) => m.predict(input, n, output),
        }
    }
}
use anyhow::{ensure, Context, Result};
use sha2::{Digest, Sha256};
use std::{
    sync::mpsc::{sync_channel, Receiver, SyncSender},
    thread,
    time::Instant,
};

use rallycut_core::session::{Geometry, Session};
use std::sync::Arc;
type Frames = Vec<(usize, f64, Arc<Geometry>)>;
fn tracks(rows: &[rallycut_core::tracking::Track]) -> Vec<(u64, &[[f64; 4]])> {
    rows.iter()
        .map(|tr| (tr.id, tr.points.as_slice()))
        .collect()
}
type Job = (Normalizer, usize, Option<(u32, u32)>, Option<Frames>);
#[derive(Default)]
pub struct Stats {
    pub seconds: f64,
    pub hashes: Vec<String>,
    pub points: Vec<Vec<[f64; 3]>>,
    pub count: usize,
    pub ended: Option<Instant>,
    pub session: Session,
    /// With RALLYCUT_TABLE=1: every scored frame as (time, shot, shot start, table bounds, candidates),
    /// so the final result can be rebuilt with the table filter once the table is validated.
    pub log: Vec<(f64, usize, f64, Vec<f64>, Vec<[f64; 3]>)>,
}

pub struct Forward {
    jobs: Option<SyncSender<Job>>,
    free: Receiver<Normalizer>,
    handle: Option<thread::JoinHandle<Result<Stats>>>,
    serial: bool,
    spare: Option<Normalizer>,
    pub failed: bool,
}
pub fn check(path: &str) -> Result<()> {
    let mut model = Backend::load(path)?;
    let mut input = Normalizer::new();
    let mut out = vec![f32::NAN; 4 * OUTPUT];
    model.predict(input.storage(), 1, &mut out)?;
    ensure!(
        out[..OUTPUT].iter().all(|v| v.is_finite()),
        "invalid model self-test"
    );
    Ok(())
}
impl Forward {
    pub fn new(
        path: String,
        serial: bool,
        audit: bool,
        preview: bool,
        job: Option<(String, f64)>,
    ) -> Result<Self> {
        let (send, jobs) = sync_channel::<Job>(1);
        let (recycle, free) = sync_channel(2);
        recycle
            .send(Normalizer::new())
            .ok()
            .context("buffer initialization")?;
        let (ready, wait) = sync_channel(0);
        let handle = thread::Builder::new()
            .name("inference".into())
            .spawn(move || {
                let mut model = Backend::load(&path)?;
                let mut output = vec![0.; 4 * OUTPUT];
                let mut stats = Stats::default();
                ready.send(())?;
                let mut peaks = crate::peaks::Peaks::default();
                // Evaluation only: RALLYCUT_DUMP_POINTS=<file> writes [t, shot, shot_start, candidates] per scored frame.
                let mut dump = match std::env::var_os("RALLYCUT_DUMP_POINTS").filter(|p| !p.is_empty()) {
                    Some(p) => Some(std::io::BufWriter::new(std::fs::File::create(p)?)),
                    None => None,
                };
                let table = std::env::var("RALLYCUT_TABLE").as_deref() == Ok("1");
                let dump_l0 = std::env::var_os("RALLYCUT_DUMP_L0").filter(|p| !p.is_empty()).is_some();
                // A user-marked table is shown live; automatic tables only after validation.
                let live_table: Vec<f64> = std::env::var("RALLYCUT_TABLE_BOUNDS").ok().filter(|_| table)
                    .and_then(|v| v.split(',').map(|x| x.trim().parse().ok()).collect::<Option<Vec<f64>>>())
                    .filter(|b| b.len() == 4).unwrap_or_default();
                let mut next=0.;let mut sent=0;let mut cuts=vec![];let mut shot=0;
                let mut refresh=Instant::now();let mut rallies=vec![];
                for (mut slot, n, size, frames) in jobs {
                    let start = Instant::now();
                    model.predict(slot.storage(), n, &mut output)?;
                    stats.seconds += start.elapsed().as_secs_f64();
                    stats.count += 1;
                    let valid = &output[..n * OUTPUT];
                    if let Some((w, h)) = size {
                        for map in valid.chunks_exact(OUTPUT / 3) {
                            stats.points.push(peaks.run(map, w.into(), h.into()));
                        }
                    }
                    if let Some(frames) = frames {
                        use std::io::Write;
                        ensure!(
                            frames.len() == stats.points.len()
                                && valid.iter().all(|v| v.is_finite()),
                            "invalid detection batch"
                        );
                        let mut ranges = Vec::new();
                        for ((_,t,g),row) in frames.iter().zip(&stats.points){
                            let from=stats.session.accepted().len();
                            if g.shot!=shot {cuts.push(g.start);shot=g.shot;}
                            if let Some(d)=&mut dump {writeln!(d,"{}",serde_json::json!([t,g.shot,g.start,row]))?;}
                            // Table bounds (RALLYCUT_TABLE=1) are only used to filter candidates after the run.
                            if table || dump_l0 {
                                stats.log.push((*t,g.shot,g.start,g.bounds.clone(),row.clone()));
                            }
                            if table {
                                let plain=Geometry{shot:g.shot,start:g.start,..Default::default()};
                                stats.session.observe(*t,&plain,row)?;
                            } else {
                                stats.session.observe(*t,g,row)?;
                            }
                            ranges.push(from..stats.session.accepted().len());
                        }
                        if let Some((id,duration))=&job {
                            let t=frames.last().context("empty window")?.1;
                            if t>=next {
                                next=t+2.;let now=Instant::now();
                                if now>=refresh {
                                    rallies=stats.session.preview(t,cuts.clone());
                                    refresh=Instant::now()+now.elapsed()*30;
                                }
                                if std::env::var("RALLYCUT_SKILL_PROGRESS").as_deref() == Ok("1") {
                                    // Portable skill: progress on stderr, compact JSON on stdout.
                                    let mut out=std::io::stderr().lock();
                                    writeln!(out,"{}",serde_json::json!({"type":"progress","progress":(t/duration).min(0.99),"message":"Rust 引擎推理"}))?;
                                    out.flush()?;
                                } else {
                                    let rows:Vec<_>=stats.session.accepted()[sent..].iter().map(|r|r.wire(false)).collect();
                                    sent=stats.session.accepted().len();
                                    let mut out=std::io::stdout().lock();
                                    writeln!(out,"{}",serde_json::json!({"protocol_version":1,"job_id":id,"type":"progress","progress":(t/duration).min(0.99),"message":"Rust / Core ML"}))?;
                                    writeln!(out,"{}",serde_json::json!({"protocol_version":1,"job_id":id,"type":"candidates","processed_seconds":t,"rallies":rallies,"tracks":rows,"table_bounds":live_table}))?;out.flush()?;
                                }
                            }
                        }
                        if preview {
                            let frames:Vec<_>=frames.iter().map(|(i,t,_)|(*i,*t)).collect();
                            let wire:Vec<_>=ranges.into_iter().map(|r|tracks(&stats.session.accepted()[r])).collect();
                            let mut out=std::io::stdout().lock();
                            writeln!(out,"{}",serde_json::json!({"frames":frames,"points":stats.points,"tracks":wire}))?;
                            out.flush()?;
                        }
                        stats.points.clear();
                    }
                    if audit {
                        ensure!(valid.iter().all(|v| v.is_finite()), "non-finite heatmap");
                        stats
                            .hashes
                            .push(format!("{:x}", Sha256::digest(crate::batch::bytes(valid))));
                    }
                    if recycle.send(slot).is_err() {
                        break;
                    }
                }
                stats.ended = Some(Instant::now());
                Ok(stats)
            })?;
        let mut f = Self {
            jobs: Some(send),
            free,
            handle: Some(handle),
            serial,
            spare: None,
            failed: false,
        };
        if wait.recv().is_err() {
            f.finish()?;
            anyhow::bail!("model startup failed");
        }
        Ok(f)
    }
    // The producer owns one Normalizer. Swap it with a free buffer and send
    // the filled one. In serial mode wait for completion before returning.
    pub fn submit(
        &mut self,
        slot: &mut Normalizer,
        n: usize,
        size: Option<(u32, u32)>,
        frames: Option<Frames>,
    ) {
        if self.failed {
            return;
        }
        let Some(spare) = self.spare.take().or_else(|| self.free.recv().ok()) else {
            self.failed = true;
            return;
        };
        let full = std::mem::replace(slot, spare);
        if self
            .jobs
            .as_ref()
            .unwrap()
            .send((full, n, size, frames))
            .is_err()
        {
            self.failed = true;
            return;
        }
        if self.serial {
            // Wait for the worker's completion by keeping the spare locally.
            match self.free.recv() {
                Ok(done) => self.spare = Some(done),
                Err(_) => self.failed = true,
            }
        }
    }
    pub fn finish(&mut self) -> Result<Stats> {
        self.jobs.take();
        let stats = self
            .handle
            .take()
            .unwrap()
            .join()
            .map_err(|_| anyhow::anyhow!("Core ML thread panicked"))??;
        ensure!(!self.failed, "Core ML channel closed early");
        Ok(stats)
    }
}
impl Drop for Forward {
    fn drop(&mut self) {
        self.jobs.take();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}
