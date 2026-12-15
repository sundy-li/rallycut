use anyhow::{ensure, Context, Result};
use ffmpeg_next::{format::Pixel, software::scaling, util::frame::Video};
use std::{
    sync::mpsc::{sync_channel, Receiver, SyncSender},
    thread,
    time::Instant,
};

type Job = (usize, Video, Video);
struct Lane {
    jobs: SyncSender<Job>,
    results: Receiver<Result<(usize, Video, f64)>>,
}

// Two credits per lane, including queued, running and completed jobs. A worker
// never waits for output space while the producer waits for an earlier lane.
pub struct Pool {
    lanes: Vec<Lane>,
    handles: Vec<thread::JoinHandle<()>>,
    sent: usize,
    received: usize,
}

impl Pool {
    pub fn new(count: usize, pixel: Pixel, w: u32, h: u32) -> Result<Self> {
        ensure!((1..=8).contains(&count));
        let mut pool = Self {
            lanes: vec![],
            handles: vec![],
            sent: 0,
            received: 0,
        };
        for i in 0..count {
            let (jobs, rx) = sync_channel::<Job>(2);
            let (tx, results) = sync_channel(2);
            let handle = thread::Builder::new()
                .name(format!("bgr-{i}"))
                .spawn(move || {
                    let mut scaler = match scaling::Context::get(
                        pixel,
                        w,
                        h,
                        Pixel::BGR24,
                        w,
                        h,
                        scaling::flag::Flags::BICUBIC,
                    ) {
                        Ok(s) => s,
                        Err(e) => {
                            let _ = tx.send(Err(e.into()));
                            return;
                        }
                    };
                    for (index, frame, mut output) in rx {
                        let start = Instant::now();
                        if let Err(e) = scaler.run(&frame, &mut output) {
                            let _ = tx.send(Err(e.into()));
                            break;
                        }
                        if tx
                            .send(Ok((index, output, start.elapsed().as_secs_f64())))
                            .is_err()
                        {
                            break;
                        }
                    }
                })?;
            pool.handles.push(handle);
            pool.lanes.push(Lane { jobs, results });
        }
        Ok(pool)
    }

    pub fn full(&self) -> bool {
        self.sent - self.received == 2 * self.lanes.len()
    }

    pub fn submit(&mut self, frame: Video, buffer: Video) -> Result<()> {
        ensure!(!self.full(), "conversion queue full");
        let lane = &self.lanes[self.sent % self.lanes.len()];
        if lane.jobs.send((self.sent, frame, buffer)).is_err() {
            if let Ok(Err(error)) = lane.results.try_recv() {
                return Err(error);
            }
            anyhow::bail!("conversion worker stopped");
        }
        self.sent += 1;
        Ok(())
    }

    pub fn next(&mut self) -> Result<Option<(Video, f64)>> {
        if self.received == self.sent {
            return Ok(None);
        }
        let lane = &self.lanes[self.received % self.lanes.len()];
        let (index, output, seconds) =
            lane.results.recv().context("conversion worker stopped")??;
        ensure!(index == self.received, "out-of-order conversion");
        self.received += 1;
        Ok(Some((output, seconds)))
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        self.lanes.clear();
        for handle in self.handles.drain(..) {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(value: u8) -> Video {
        let mut frame = Video::new(Pixel::BGR24, 32, 16);
        frame.data_mut(0).fill(value);
        frame
    }

    #[test]
    fn bounded_order_and_partial_drain() -> Result<()> {
        let mut pool = Pool::new(3, Pixel::BGR24, 32, 16)?;
        for i in 0..6 {
            pool.submit(frame(i), Video::empty())?;
        }
        assert!(pool.full());
        assert!(pool.submit(frame(99), Video::empty()).is_err());
        let (first, _) = pool.next()?.unwrap();
        assert_eq!(first.data(0)[0], 0);
        pool.submit(frame(6), first)?;
        for i in 1..7 {
            assert_eq!(pool.next()?.unwrap().0.data(0)[0], i);
        }
        assert!(pool.next()?.is_none());
        Ok(())
    }

    #[test]
    fn mismatched_input_propagates_and_closes() -> Result<()> {
        let mut pool = Pool::new(2, Pixel::BGR24, 32, 16)?;
        pool.submit(Video::empty(), Video::empty())?;
        pool.submit(frame(1), Video::empty())?;
        assert!(pool.next().is_err());
        Ok(())
    }
}
