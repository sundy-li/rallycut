//! Model is created and destroyed on its owner thread. Two FP32 slots allow
//! CPU preprocessing of the next batch while Core ML reads the previous one.
use crate::{
    batch::Normalizer,
    native::{self, Model, OUTPUT},
};
use anyhow::{ensure, Context, Result};
use sha2::{Digest, Sha256};
use std::{
    sync::mpsc::{sync_channel, Receiver, SyncSender},
    thread,
    time::Instant,
};

type Frames = Vec<(usize, f64, usize)>;
fn tracks(rows: Vec<rallycut_core::tracking::Track>) -> Vec<(u64, Vec<[f64; 4]>)> {
    rows.into_iter().map(|tr| (tr.id, tr.points)).collect()
}
type Job = (Normalizer, usize, Option<(u32, u32)>, Option<Frames>);
#[derive(Default)]
pub struct Stats {
    pub seconds: f64,
    pub hashes: Vec<String>,
    pub points: Vec<Vec<[f64; 3]>>,
    pub count: usize,
    pub ended: Option<Instant>,
}

pub struct Forward {
    jobs: Option<SyncSender<Job>>,
    free: Receiver<Normalizer>,
    handle: Option<thread::JoinHandle<Result<Stats>>>,
    serial: bool,
    spare: Option<Normalizer>,
    pub failed: bool,
}
impl Forward {
    pub fn new(path: String, serial: bool, audit: bool) -> Result<Self> {
        let (send, jobs) = sync_channel::<Job>(1);
        let (recycle, free) = sync_channel(2);
        recycle
            .send(Normalizer::new())
            .ok()
            .context("buffer initialization")?;
        let (ready, wait) = sync_channel(0);
        let handle = thread::Builder::new()
            .name("coreml".into())
            .spawn(move || {
                let model = Model::load(&path)?;
                let mut output = vec![0.; 4 * OUTPUT];
                let mut stats = Stats::default();
                ready.send(())?;
                let mut peaks = crate::peaks::Peaks::default();
                let mut tracker = rallycut_core::tracking::Tracker::default();
                let mut streaming = false;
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
                        streaming = true;
                        let done: Vec<_> = frames
                            .iter()
                            .zip(&stats.points)
                            .map(|(&(_, t, shot), row)| tracks(tracker.observe(t, shot, row)))
                            .collect();
                        let frames: Vec<_> = frames.iter().map(|&(i, t, _)| (i, t)).collect();
                        let mut out = std::io::stdout().lock();
                        writeln!(
                            out,
                            "{}",
                            serde_json::json!({"frames":frames,"points":stats.points,"tracks":done})
                        )?;
                        out.flush()?;
                        stats.points.clear();
                    }
                    if audit {
                        ensure!(valid.iter().all(|v| v.is_finite()), "non-finite heatmap");
                        stats
                            .hashes
                            .push(format!("{:x}", Sha256::digest(native::bytes(valid))));
                    }
                    if recycle.send(slot).is_err() {
                        break;
                    }
                }
                if streaming {
                    println!(
                        "{}",
                        serde_json::json!({"tail_tracks":tracks(tracker.finish())})
                    );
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
