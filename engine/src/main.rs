//! Local benchmark only. JSON protocol consumed by scripts/benchmark_rust.py.
use anyhow::{ensure, Context, Result};
use ffmpeg::{codec, format, software::scaling, util::frame::Video, Packet};
use ffmpeg_next as ffmpeg;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::time::Instant;

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let path = args.next().context("expected video path")?;
    let limit: f64 = args.next().context("expected seconds")?.parse()?;
    let mode = args.next().context("expected decode, bgr or small")?;
    let threads: usize = args.next().context("expected thread count")?.parse()?;
    let audit = args.next().as_deref() == Some("audit");
    ensure!(limit.is_finite() && limit > 0. && threads <= 64);
    ffmpeg::init()?;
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
        "decode" | "bgr" => (w, h),
        "small" => {
            ensure!(w * 9 == h * 16, "small benchmark requires 16:9");
            (512, 288)
        }
        _ => anyhow::bail!("unknown mode"),
    };
    let mut scaler = if mode == "decode" {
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
    'packets: loop {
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
            if t > limit {
                break 'packets;
            }
            ensure!(pts.last().is_none_or(|prev| t > *prev), "non-monotonic PTS");
            pts.push(t);
            if let Some(scaler) = &mut scaler {
                let before = Instant::now();
                scaler.run(&frame, &mut output)?;
                conversion += before.elapsed().as_secs_f64();
                if audit {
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
            }
        }
    }
    let seconds = start.elapsed().as_secs_f64();
    ensure!(!pts.is_empty(), "no frames");
    println!(
        "{}",
        json!({"seconds":seconds,"conversion":conversion,"pts":pts,"hashes":hashes,
        "size":[ow,oh],"avcodec":codec::version()})
    );
    Ok(())
}
