//! Desktop streaming detector and benchmark modes. Portable streams use the
//! installed model adapter instead of linking Apple-only frameworks.
use anyhow::{ensure, Context, Result};
use ffmpeg::{codec, format, software::scaling, util::frame::Video, Packet};
use ffmpeg_next as ffmpeg;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::time::Instant;

mod affine;
mod audio;
mod batch;
#[cfg(feature = "coreml")]
mod forward;
#[cfg(feature = "coreml")]
mod native;
#[cfg(feature = "coreml")]
mod peaks;
mod pool;

fn rgb_chw(bgr: &[u8], out: &mut [u8]) {
    let n = bgr.len() / 3;
    let (red, rest) = out.split_at_mut(n);
    let (green, blue) = rest.split_at_mut(n);
    for (((r, g), b), p) in red.iter_mut().zip(green).zip(blue).zip(bgr.chunks_exact(3)) {
        *r = p[2];
        *g = p[1];
        *b = p[0];
    }
}

#[test]
fn channel_order() {
    let mut out = [0; 6];
    rgb_chw(&[1, 2, 3, 4, 5, 6], &mut out);
    assert_eq!(out, [3, 6, 2, 5, 1, 4]);
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let path = args.next().context("expected video path")?;
    if path == "--audio-impacts" {
        let wav = args.next().context("expected WAV path")?;
        println!("{:?}", audio::impacts(wav.as_ref())?);
        return Ok(());
    }
    let limit: f64 = args.next().context("expected seconds")?.parse()?;
    let mode = args
        .next()
        .context("expected decode, bgr, small, affine, chw, batch or fp32")?;
    let threads: usize = args.next().context("expected thread count")?.parse()?;
    let mut audit = false;
    let mut workers = 0usize;
    for arg in args {
        if arg == "audit" {
            audit = true;
        } else {
            workers = arg.parse()?;
        }
    }
    let portable = mode == "portable";
    let streaming = mode == "stream" || portable;
    let geometry = streaming || mode == "geometry";
    let autonomous = mode == "autonomous" || geometry;
    let inference =
        (autonomous && !portable) || matches!(mode.as_str(), "serial" | "parallel" | "points");
    ensure!(
        !inference || cfg!(feature = "coreml"),
        "requires --features coreml"
    );
    let batching = inference || portable || matches!(mode.as_str(), "batch" | "fp32");
    let mut cuts: Vec<usize> = if batching && !autonomous {
        serde_json::from_reader(std::io::stdin().lock())
            .context("batch expects JSON cut indices on stdin")?
    } else {
        vec![]
    };
    ensure!(cuts.windows(2).all(|p| p[0] < p[1]), "unordered cuts");
    let resize = batching || matches!(mode.as_str(), "affine" | "chw");
    ensure!(
        workers == 0 || mode == "bgr" || resize,
        "workers require full BGR conversion"
    );
    ensure!(limit.is_finite() && limit > 0. && threads <= 64);
    ffmpeg::init()?;
    #[cfg(feature = "coreml")]
    let mut forward = if inference {
        Some(forward::Forward::new(
            std::env::var("RC_BENCH_PACKAGE")?,
            mode == "serial",
            audit,
        )?)
    } else {
        None
    };
    let start = Instant::now();
    let mut input = format::input(&path)?;
    let stream = input
        .streams()
        .best(ffmpeg::media::Type::Video)
        .context("no video stream")?;
    let index = stream.index();
    let time_base = f64::from(stream.time_base());
    let origin = stream.start_time();
    ensure!(origin != i64::MIN, "missing stream start timestamp");
    let mut context = codec::context::Context::from_parameters(stream.parameters())?;
    context.set_threading(codec::threading::Config {
        kind: codec::threading::Type::Frame,
        ..codec::threading::Config::count(threads)
    });
    let mut decoder = context.decoder().video()?;
    let (w, h) = (decoder.width(), decoder.height());
    let (ow, oh) = match mode.as_str() {
        "decode" | "bgr" | "affine" | "chw" | "batch" | "fp32" | "parallel" | "serial"
        | "points" | "autonomous" | "geometry" | "stream" | "portable" => (w, h),
        "small" => {
            ensure!(w * 9 == h * 16, "small benchmark requires 16:9");
            (512, 288)
        }
        _ => anyhow::bail!("unknown mode"),
    };
    let mut pool = if workers > 0 {
        Some(pool::Pool::new(workers, decoder.format(), w, h)?)
    } else {
        None
    };
    let mut scaler = if mode == "decode" || pool.is_some() {
        None
    } else {
        Some(scaling::Context::get(
            decoder.format(),
            w,
            h,
            format::Pixel::BGR24,
            ow,
            oh,
            scaling::flag::Flags::BICUBIC,
        )?)
    };
    let mut output = Video::empty();
    let mut frame = Video::empty();
    let mut pts = vec![];
    let mut hashes = vec![];
    let mut conversion = 0.;
    let mut completed = 0;
    let mut transform = resize.then(|| affine::Affine::new(w, h));
    let mut affine_seconds = 0.;
    let mut batch = batching.then(batch::Batch::new);
    let mut batches = vec![];
    let mut batch_seconds = 0.;
    let mut normalizer = (inference || mode == "fp32").then(batch::Normalizer::new);
    let mut normalize_seconds = 0.;
    let stopped = std::cell::Cell::new(false);
    let ordered_pts = std::cell::RefCell::new(Vec::<f64>::new());
    let mut emit = |ids: &[usize], data: &[u8]| {
        if portable {
            use std::io::Write;
            let ts = ordered_pts.borrow();
            let frames: Vec<_> = ids.iter().map(|&i| (i, ts[i])).collect();
            let mut out = std::io::stdout().lock();
            if writeln!(out, "{}", json!({"inputs":frames}))
                .and_then(|_| out.write_all(data))
                .and_then(|_| out.flush())
                .is_err()
            {
                stopped.set(true);
                return;
            }
        }
        let hash = if let Some(norm) = &mut normalizer {
            let start = Instant::now();
            let floats = std::hint::black_box(norm.apply(data));
            normalize_seconds += start.elapsed().as_secs_f64();
            let hash = (audit && !inference).then(|| {
                let mut digest = Sha256::new();
                let mut bytes = [0u8; 4096];
                for block in floats.chunks(1024) {
                    for (v, dst) in block.iter().zip(bytes.chunks_exact_mut(4)) {
                        dst.copy_from_slice(&v.to_le_bytes());
                    }
                    digest.update(&bytes[..4 * block.len()]);
                }
                format!("{:x}", digest.finalize())
            });
            #[cfg(feature = "coreml")]
            if let Some(f) = &mut forward {
                f.submit(
                    norm,
                    ids.len() / 3,
                    (autonomous || mode == "points").then_some((w, h)),
                    streaming.then(|| {
                        let ts = ordered_pts.borrow();
                        ids.iter().map(|&i| (i, ts[i])).collect()
                    }),
                );
                stopped.set(f.failed);
            }
            hash
        } else {
            std::hint::black_box(data);
            audit.then(|| format!("{:x}", Sha256::digest(data)))
        };
        batches.push((ids.to_vec(), hash));
    };
    let mut chw = (mode == "chw" || batching).then(|| vec![0; 3 * affine::WIDTH * affine::HEIGHT]);
    let mut chw_seconds = 0.;
    let mut monitor = if autonomous {
        Some(
            shot_probe::Monitor::new(w as usize, h as usize)
                .context("requires width multiple of 128 and height multiple of 72")?,
        )
    } else {
        None
    };
    let mut due = 0.;
    let mut consume = |output: &Video, seconds: f64, times: &[f64]| -> Result<()> {
        if let Some(m) = &mut monitor {
            let len = w as usize * h as usize * 3;
            ensure!(
                output.stride(0) == w as usize * 3,
                "expected tightly packed BGR"
            );
            let t = times[completed];
            let cut = m.push(t, &output.data(0)[..len]);
            if cut {
                cuts.push(completed);
            }
            if geometry && (cut || t >= due) {
                use std::io::Write;
                let mut out = std::io::stdout().lock();
                writeln!(out, "{}", json!([completed, t, cut, w, h]))?;
                out.write_all(&output.data(0)[..len])?;
                out.flush()?;
                let mut reply = String::new();
                std::io::stdin().read_line(&mut reply)?;
                due = reply.trim().parse::<f64>()?;
                ensure!(due.is_finite() && due > t, "invalid geometry deadline");
            }
        }
        if streaming {
            ordered_pts.borrow_mut().push(times[completed]);
        }
        completed += 1;
        conversion += seconds;
        if let Some(transform) = &mut transform {
            let before = Instant::now();
            let pixels = std::hint::black_box(transform.apply(output));
            affine_seconds += before.elapsed().as_secs_f64();
            let pixels = if let Some(out) = &mut chw {
                let start = Instant::now();
                rgb_chw(pixels, out);
                let data = std::hint::black_box(out.as_slice());
                chw_seconds += start.elapsed().as_secs_f64();
                data
            } else {
                pixels
            };
            if let Some(batch) = &mut batch {
                let start = Instant::now();
                let index = completed - 1;
                batch.push(index, cuts.binary_search(&index).is_ok(), pixels, &mut emit);
                batch_seconds += start.elapsed().as_secs_f64();
            } else if audit {
                hashes.push(format!("{:x}", Sha256::digest(pixels)));
            }
        } else if audit {
            let mut hash = Sha256::new();
            for row in output
                .data(0)
                .chunks_exact(output.stride(0))
                .take(oh as usize)
            {
                hash.update(&row[..ow as usize * 3]);
            }
            hashes.push(format!("{:x}", hash.finalize()));
        }
        Ok(())
    };
    'packets: while !stopped.get() {
        let mut packet = Packet::empty();
        match packet.read(&mut input) {
            Ok(()) if packet.stream() != index => continue,
            Ok(()) => decoder.send_packet(&packet)?,
            Err(ffmpeg::Error::Eof) => decoder.send_eof()?,
            Err(e) => return Err(e.into()),
        }
        loop {
            match decoder.receive_frame(&mut frame) {
                Ok(()) => (),
                Err(ffmpeg::Error::Other {
                    errno: ffmpeg::error::EAGAIN,
                }) => break,
                Err(ffmpeg::Error::Eof) => break 'packets,
                Err(e) => return Err(e.into()),
            }
            let t =
                (frame.timestamp().context("missing frame timestamp")? - origin) as f64 * time_base;
            // Match CAP_PROP_POS_MSEC followed by DetectionRun's /1000.
            // An ulp can move a >=1s geometry probe to the following frame.
            let t = if autonomous { t * 1000.0 / 1000.0 } else { t };
            if t > limit {
                break 'packets;
            }
            ensure!(pts.last().is_none_or(|prev| t > *prev), "non-monotonic PTS");
            pts.push(t);
            if let Some(scaler) = &mut scaler {
                let before = Instant::now();
                scaler.run(&frame, &mut output)?;
                consume(&output, before.elapsed().as_secs_f64(), &pts)?;
            } else if let Some(pool) = &mut pool {
                let buffer = if pool.full() {
                    let (ready, seconds) = pool.next()?.context("missing output")?;
                    consume(&ready, seconds, &pts)?;
                    ready
                } else {
                    Video::empty()
                };
                pool.submit(std::mem::replace(&mut frame, Video::empty()), buffer)?;
            }
        }
    }
    if let Some(mut pool) = pool {
        while let Some((ready, seconds)) = pool.next()? {
            consume(&ready, seconds, &pts)?;
        }
    }
    ensure!(mode == "decode" || completed == pts.len(), "lost output");
    ensure!(
        cuts.last().is_none_or(|&i| i < completed),
        "cut outside video"
    );
    if let Some(batch) = &mut batch {
        let start = Instant::now();
        batch.flush(&mut emit);
        batch_seconds += start.elapsed().as_secs_f64();
    }
    #[cfg(feature = "coreml")]
    let mut points = vec![];
    #[cfg(not(feature = "coreml"))]
    let points = Vec::<Vec<[f64; 3]>>::new();
    #[cfg(feature = "coreml")]
    let (forward_seconds, seconds) = if let Some(f) = &mut forward {
        let stats = f.finish()?;
        ensure!(
            stats.count == batches.len() && stats.count > 0,
            "incomplete predictions"
        );
        hashes = stats.hashes;
        points = stats.points;
        (
            stats.seconds,
            stats
                .ended
                .context("missing completion time")?
                .duration_since(start)
                .as_secs_f64(),
        )
    } else {
        (0., start.elapsed().as_secs_f64())
    };
    #[cfg(not(feature = "coreml"))]
    let (forward_seconds, seconds) = (0., start.elapsed().as_secs_f64());
    ensure!(!stopped.get(), "stream terminated before completion");
    ensure!(!pts.is_empty(), "no frames");
    println!(
        "{}",
        json!({"duplicates":batch.as_ref().map(|b|b.duplicates),"cuts":cuts,"vetoes":monitor.map(|m|m.vetoes),"points":points,"seconds":seconds,"forward_seconds":forward_seconds,"conversion":conversion,"pts":pts,"hashes":hashes,
        "batches":batches,"batch_seconds":batch_seconds-normalize_seconds,"normalize_seconds":normalize_seconds,"workers":workers,"chw_seconds":chw_seconds,"affine_seconds":affine_seconds,"size":if resize {[affine::WIDTH as u32,affine::HEIGHT as u32]} else {[ow,oh]},"avcodec":codec::version()})
    );
    Ok(())
}
