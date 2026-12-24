//! Desktop streaming detector and benchmark modes. Portable streams use the
//! installed model adapter instead of linking Apple-only frameworks.
use anyhow::{ensure, Context, Result};
use ffmpeg::{codec, format, software::scaling, util::frame::Video, Packet};
use ffmpeg_next as ffmpeg;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::time::Instant;

use rallycut_core::{affine, audio, batch, Monitor};
#[cfg(any(feature = "coreml", feature = "ort"))]
mod forward;
#[cfg(feature = "coreml")]
mod native;
#[cfg(any(feature = "coreml", feature = "ort"))]
use rallycut_core::peaks;
mod hwdec;
mod pool;

use rallycut_core::affine::rgb_chw;

#[test]
fn channel_order() {
    let mut out = [0; 6];
    rgb_chw(&[1, 2, 3, 4, 5, 6], &mut out);
    assert_eq!(out, [3, 6, 2, 5, 1, 4]);
}

/// Table candidates on frames sampled every 5 s over the first 8 minutes (set-up time and camera
/// adjustment often fill the first seconds). Each frame is probed with the search band shifted down
/// 0/60/120 px so low tables are reachable. Returns the agreed normalized box, if any.
fn seed_table(path: &str, limit: f64) -> Result<Option<[f64; 4]>> {
    let mut input = format::input(&path)?;
    let stream = input
        .streams()
        .best(ffmpeg::media::Type::Video)
        .context("no video stream")?;
    let index = stream.index();
    let time_base = f64::from(stream.time_base());
    let origin = stream.start_time();
    let mut context = codec::context::Context::from_parameters(stream.parameters())?;
    context.set_threading(codec::threading::Config {
        kind: codec::threading::Type::Frame,
        ..codec::threading::Config::count(2)
    });
    hwdec::attach(&mut context);
    let mut decoder = context.decoder().video()?;
    let (dw, dh) = (decoder.width(), decoder.height());
    // Created on the first frame: hardware frames arrive as NV12/P010, not the stream format.
    let mut scaler: Option<scaling::Context> = None;
    let (mut frame, mut out) = (Video::empty(), Video::empty());
    let mut packed = vec![0u8; 960 * 540 * 3];
    let mut samples = vec![];
    let mut target = 0.;
    while target <= limit.min(480.) {
        let ts = (target * 1e6) as i64;
        input.seek(ts, ..ts + 1)?;
        decoder.flush();
        let mut found = None;
        for (s, packet) in input.packets() {
            if s.index() != index {
                continue;
            }
            decoder.send_packet(&packet)?;
            while decoder.receive_frame(&mut frame).is_ok() {
                let t = (frame.timestamp().unwrap_or(origin) - origin) as f64 * time_base;
                if t + 1e-3 >= target {
                    hwdec::download(&mut frame)?;
                    if scaler.is_none() {
                        scaler = Some(scaling::Context::get(
                            frame.format(),
                            dw,
                            dh,
                            format::Pixel::BGR24,
                            960,
                            540,
                            scaling::flag::Flags::AREA,
                        )?);
                    }
                    scaler.as_mut().unwrap().run(&frame, &mut out)?;
                    found = Some(t);
                    break;
                }
            }
            if found.is_some() {
                break;
            }
        }
        let Some(t) = found else { break };
        for (row, dst) in out
            .data(0)
            .chunks(out.stride(0))
            .zip(packed.chunks_exact_mut(960 * 3))
        {
            dst.copy_from_slice(&row[..960 * 3]);
        }
        let mut boxes = vec![];
        for dy in [0usize, 60, 120] {
            let mut shifted = vec![0u8; packed.len()];
            shifted[..(540 - dy) * 2880].copy_from_slice(&packed[dy * 2880..]);
            if let Some(sample) = rallycut_core::table::probe(&shifted, t) {
                boxes.extend(sample.items.iter().map(|c| {
                    let [l, top, r, b] = c.bounds;
                    [l, top + dy as f64, r, b + dy as f64]
                }));
            }
        }
        samples.push((t, boxes));
        target = t.max(target) + 5.;
    }
    Ok(rallycut_core::play_zone::seed(&samples))
}

/// Rebuild the analysis with candidates outside the main-table play zone removed, if the table
/// (per-shot calibration, else the 8-minute seed) contains the long strokes of the unfiltered run.
/// Returns the coverage and, when accepted, the filtered result.
#[cfg(any(feature = "coreml", feature = "ort"))]
fn table_filtered(
    log: &[(f64, usize, f64, Vec<f64>, Vec<[f64; 3]>)],
    seed: Option<[f64; 4]>,
    manual: bool,
    unfiltered: &serde_json::Value,
    finish: impl FnOnce(rallycut_core::session::Session) -> Result<serde_json::Value>,
) -> Result<(Option<f64>, Option<serde_json::Value>)> {
    use rallycut_core::{
        play_zone,
        session::{Geometry, Session},
    };
    let seed = seed.map(Vec::from);
    let table = |i: usize| -> Option<&[f64]> {
        // A user-marked table wins over per-shot calibration.
        let b = &log[i].3;
        if b.len() == 4 && !manual {
            Some(b)
        } else {
            seed.as_deref()
        }
    };
    let at = |t: f64| {
        table(
            log.partition_point(|f| f.0 < t - 1e-6)
                .min(log.len().saturating_sub(1)),
        )
    };
    let tracks: Vec<Vec<[f64; 3]>> = unfiltered["tracks"]
        .as_array()
        .context("tracks")?
        .iter()
        .map(|tr| {
            tr["points"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|p| {
                    [
                        p["t"].as_f64().unwrap_or(0.),
                        p["x"].as_f64().unwrap_or(0.),
                        p["y"].as_f64().unwrap_or(0.),
                    ]
                })
                .collect()
        })
        .collect();
    let coverage = play_zone::coverage(at, &tracks);
    if !coverage.is_some_and(|c| c >= play_zone::MIN_COVERAGE) {
        return Ok((coverage, None));
    }
    let mut session = Session::default();
    for (i, (t, shot, start, _, raw)) in log.iter().enumerate() {
        let g = Geometry {
            shot: *shot,
            start: *start,
            ..Default::default()
        };
        let kept = match table(i) {
            Some(b) => play_zone::filter(b, raw),
            None => raw.clone(),
        };
        session.observe(*t, &g, &kept)?;
    }
    Ok((coverage, Some(finish(session)?)))
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let path = args.next().context("expected video path")?;
    #[cfg(any(feature = "coreml", feature = "ort"))]
    if path == "--check-model" {
        return forward::check(&std::env::var("RC_BENCH_PACKAGE")?);
    }
    if path == "--vote-geometry" {
        use rallycut_core::geometry::{vote, Sample};
        let windows: Vec<Vec<Sample>> = serde_json::from_reader(std::io::stdin().lock())?;
        let results: Vec<_> = windows.iter().map(|samples| vote(samples)).collect();
        serde_json::to_writer(std::io::stdout().lock(), &results)?;
        return Ok(());
    }
    if path == "--plan" {
        let request: rallycut_core::plan::Request =
            serde_json::from_reader(std::io::stdin().lock())?;
        serde_json::to_writer(std::io::stdout().lock(), &request.build()?)?;
        return Ok(());
    }
    if path == "--analyze-points" {
        let input: rallycut_core::session::Input =
            serde_json::from_reader(std::io::stdin().lock())?;
        serde_json::to_writer(std::io::stdout().lock(), &input.analyze()?)?;
        return Ok(());
    }
    if path == "--rallies" {
        let (analysis, tracks): (
            rallycut_core::rallies::Analysis,
            Vec<rallycut_core::tracking::Track>,
        ) = serde_json::from_reader(std::io::stdin().lock())?;
        serde_json::to_writer(std::io::stdout().lock(), &analysis.score(&tracks))?;
        return Ok(());
    }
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
    let desktop = mode == "desktop";
    let standalone = mode == "local" || desktop;
    // CPU-only evaluation: decode, camera cuts and Rust table calibration, one JSON line per geometry change.
    let table_only = mode == "table";
    // Opt-in Rust table calibration for local/desktop (RALLYCUT_TABLE=1); `table` mode always uses it.
    let table = table_only || (standalone && std::env::var("RALLYCUT_TABLE").as_deref() == Ok("1"));
    #[cfg(any(feature = "coreml", feature = "ort"))]
    let job = if desktop {
        Some(std::env::var("RALLYCUT_JOB_ID")?)
    } else {
        None
    };
    let streaming = mode == "stream" || portable || standalone;
    let geometry = (streaming && !standalone) || mode == "geometry";
    let autonomous = mode == "autonomous" || geometry || standalone || table_only;
    let inference = (autonomous && !portable && !table_only)
        || matches!(mode.as_str(), "serial" | "parallel" | "points");
    ensure!(
        !inference || cfg!(any(feature = "coreml", feature = "ort")),
        "requires --features coreml or ort"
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
    // RALLYCUT_TABLE_BOUNDS="l,t,r,b" (normalized) is a user-marked table; it replaces the automatic seed.
    let manual: Option<[f64; 4]> = match std::env::var("RALLYCUT_TABLE_BOUNDS") {
        Ok(v) if !v.is_empty() => {
            let b: Vec<f64> = v
                .split(',')
                .map(|x| x.trim().parse())
                .collect::<Result<_, _>>()?;
            ensure!(
                b.len() == 4
                    && b.iter().all(|x| (0.0..=1.0).contains(x))
                    && b[0] < b[2]
                    && b[1] < b[3],
                "invalid RALLYCUT_TABLE_BOUNDS"
            );
            Some([b[0], b[1], b[2], b[3]])
        }
        _ => None,
    };
    let seed = match manual {
        Some(b) if table => Some(b),
        _ if table => seed_table(&path, limit)?,
        _ => None,
    };
    if table_only {
        println!("{}", json!({"seed": seed}));
    }
    #[cfg(any(feature = "coreml", feature = "ort"))]
    let mut forward = if inference {
        Some(forward::Forward::new(
            std::env::var("RC_BENCH_PACKAGE")?,
            mode == "serial",
            audit,
            mode == "stream",
            job.clone().map(|id| (id, limit)),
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
    let hardware = hwdec::attach(&mut context);
    let mut decoder = context.decoder().video()?;
    let (w, h) = (decoder.width(), decoder.height());
    let (ow, oh) = match mode.as_str() {
        "decode" | "bgr" | "affine" | "chw" | "batch" | "fp32" | "parallel" | "serial"
        | "points" | "autonomous" | "geometry" | "stream" | "portable" | "local" | "desktop"
        | "table" => (w, h),
        "small" => {
            ensure!(w * 9 == h * 16, "small benchmark requires 16:9");
            (512, 288)
        }
        _ => anyhow::bail!("unknown mode"),
    };
    // Pool and scaler are created on the first frame: with VideoToolbox the system-memory
    // format (NV12/P010) is only known after a frame has been downloaded.
    let mut pool: Option<pool::Pool> = None;
    let mut scaler: Option<scaling::Context> = None;
    let mut hw_used = false;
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
    use rallycut_core::session::Geometry;
    use std::sync::Arc;
    let mut snapshot = Arc::new(Geometry::default());
    let shot_ids = std::cell::RefCell::new(Vec::<Arc<Geometry>>::new());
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
            #[cfg(any(feature = "coreml", feature = "ort"))]
            if let Some(f) = &mut forward {
                f.submit(
                    norm,
                    ids.len() / 3,
                    (autonomous || mode == "points").then_some((w, h)),
                    streaming.then(|| {
                        let ts = ordered_pts.borrow();
                        let shots = shot_ids.borrow();
                        ids.iter()
                            .map(|&i| (i, ts[i], Arc::clone(&shots[i])))
                            .collect()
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
            Monitor::new(w as usize, h as usize)
                .context("requires width multiple of 128 and height multiple of 72")?,
        )
    } else {
        None
    };
    let mut due = 0.;
    let mut surface = table.then(rallycut_core::surface::SurfaceMonitor::default);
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
                snapshot = Arc::new(Geometry {
                    shot: cuts.len(),
                    start: t,
                    ..Geometry::default()
                });
            }
            if let Some(s) = &mut surface {
                let g = s.observe(t, cut, &output.data(0)[..len], w as usize, h as usize);
                ensure!(g.shot == cuts.len(), "table calibration lost shot order");
                if *g != *snapshot {
                    snapshot = Arc::new(g.clone());
                    if table_only {
                        println!(
                            "{}",
                            json!({"frame":completed,"t":t,"shot":g.shot,"start":g.start,"bounds":g.bounds,"net":g.net,"method":g.method})
                        );
                    }
                }
            }
            if geometry && (cut || t >= due) {
                use std::io::Write;
                let mut out = std::io::stdout().lock();
                writeln!(out, "{}", json!([completed, t, cut, w, h]))?;
                out.write_all(&output.data(0)[..len])?;
                out.flush()?;
                let mut reply = String::new();
                std::io::stdin().read_line(&mut reply)?;
                if mode == "stream" {
                    let (next, g): (f64, Geometry) = serde_json::from_str(&reply)?;
                    ensure!(g.shot == cuts.len(), "stale geometry");
                    snapshot = Arc::new(g);
                    due = next;
                } else {
                    due = reply.trim().parse::<f64>()?;
                }
                ensure!(due.is_finite() && due > t, "invalid geometry deadline");
            }
        }
        if streaming {
            if !portable {
                shot_ids.borrow_mut().push(snapshot.clone());
            }
            ordered_pts.borrow_mut().push(times[completed]);
        }
        completed += 1;
        conversion += seconds;
        if let Some(transform) = &mut transform {
            let before = Instant::now();
            let pixels = std::hint::black_box(transform.apply(output.data(0), output.stride(0)));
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
            if hardware && hwdec::is_hardware(&frame) {
                hw_used = true;
            }
            if mode != "decode" || hardware {
                hwdec::download(&mut frame)?;
            }
            if mode != "decode" && pool.is_none() && scaler.is_none() {
                if workers > 0 {
                    pool = Some(pool::Pool::new(workers, frame.format(), w, h)?);
                } else {
                    scaler = Some(scaling::Context::get(
                        frame.format(),
                        w,
                        h,
                        format::Pixel::BGR24,
                        ow,
                        oh,
                        scaling::flag::Flags::BICUBIC,
                    )?);
                }
            }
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
    #[cfg(any(feature = "coreml", feature = "ort"))]
    let mut points = vec![];
    #[cfg(not(any(feature = "coreml", feature = "ort")))]
    let points = Vec::<Vec<[f64; 3]>>::new();
    #[cfg(any(feature = "coreml", feature = "ort"))]
    let (forward_seconds, seconds) = if let Some(f) = &mut forward {
        let stats = f.finish()?;
        ensure!(
            stats.count == batches.len() && stats.count > 0,
            "incomplete predictions"
        );
        if streaming {
            ensure!(
                pts.last()
                    .is_some_and(|&t| t >= limit - (limit * 0.002).max(1.0)),
                "incomplete video"
            );
            let impacts = if standalone {
                std::env::var_os("RALLYCUT_AUDIO_WAV")
                    .filter(|p| !p.is_empty())
                    .map(|p| audio::impacts(std::path::Path::new(&p)))
                    .transpose()?
                    .unwrap_or_default()
            } else {
                use std::io::Write;
                println!("{{\"request_impacts\":true}}");
                std::io::stdout().flush()?;
                let mut reply = String::new();
                std::io::stdin().read_line(&mut reply)?;
                serde_json::from_str(&reply)?
            };
            let gap = std::env::var("RALLYCUT_BRIDGE_GAP")
                .unwrap_or_else(|_| "0".into())
                .parse()?;
            let audio_count = impacts.len();
            let cut_times: Vec<f64> = cuts.iter().map(|&i| pts[i]).collect();
            let mut result =
                stats
                    .session
                    .finish(limit, cut_times.clone(), impacts.clone(), gap)?;
            let mut table_used: Vec<f64> = vec![];
            if table {
                let (coverage, filtered) =
                    table_filtered(&stats.log, seed, manual.is_some(), &result, |s| {
                        s.finish(limit, cut_times, impacts, gap)
                    })?;
                let applied = filtered.is_some();
                if applied {
                    table_used = seed
                        .map(Vec::from)
                        .or_else(|| {
                            stats
                                .log
                                .iter()
                                .rev()
                                .find(|f| f.3.len() == 4)
                                .map(|f| f.3.clone())
                        })
                        .unwrap_or_default();
                }
                if let Some(r) = filtered {
                    result = r;
                }
                result["table_filter"] = json!({"seed": seed, "manual": manual.is_some(), "coverage": coverage, "applied": applied});
            }
            if let Some(id) = job {
                let elapsed = start.elapsed().as_secs_f64();
                let model = std::env::var("RALLYCUT_DESKTOP_MODEL")?;
                let weights = std::env::var("RALLYCUT_DESKTOP_WEIGHTS")?;
                let info = json!({"method":model,"weights_sha256":weights,"implementation":"rust-local-v1","device":"coreml","precision":"fp16","batch_size":4,"decoder":"rust-ffmpeg","hardware_decode":hw_used,"decode_format":"rust-ffmpeg-bgr24","elapsed_seconds":elapsed,"decoded_frames":pts.len(),"sampled_frames":result["sampled_frames"],"track_count":result["tracks"].as_array().unwrap().len(),"detection_frames":result["detection_frames"],"camera_cuts":cuts.len(),"scene_changes":cuts.len(),"audio_impacts":audio_count,"table_mode":if table_used.is_empty() {"off"} else {"optional"},"table_bounds":table_used,"geometry_available":false,"rally_events":result["rally_events"],"warnings":["Rust 独立模式未启用桌面几何，不判断触网或出界。"]});
                let response = json!({"protocol_version":1,"model":model,"summary":info,"rallies":result["rallies"].take(),"tracks":result["tracks"].take()});
                println!(
                    "{}",
                    json!({"job_id":id,"protocol_version":1,"type":"result","result":response})
                );
                return Ok(());
            }
            if standalone {
                serde_json::to_writer(std::io::stdout().lock(), &result)?;
                return Ok(());
            }
            println!("{}", json!({"analysis":result}));
        }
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
    #[cfg(not(any(feature = "coreml", feature = "ort")))]
    let (forward_seconds, seconds) = (0., start.elapsed().as_secs_f64());
    ensure!(!stopped.get(), "stream terminated before completion");
    ensure!(!pts.is_empty(), "no frames");
    println!(
        "{}",
        json!({"duplicates":batch.as_ref().map(|b|b.duplicates),"cuts":cuts,"vetoes":monitor.map(|m|m.vetoes),"points":points,"seconds":seconds,"forward_seconds":forward_seconds,"conversion":conversion,"pts":pts,"hashes":hashes,
        "batches":batches,"batch_seconds":batch_seconds-normalize_seconds,"normalize_seconds":normalize_seconds,"workers":workers,"chw_seconds":chw_seconds,"affine_seconds":affine_seconds,"hardware_decode":hw_used,"size":if resize {[affine::WIDTH as u32,affine::HEIGHT as u32]} else {[ow,oh]},"avcodec":codec::version()})
    );
    Ok(())
}
