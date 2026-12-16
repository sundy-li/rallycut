//! 16 kHz PCM transient detector. Each energy sample represents a 10 ms hop.
use anyhow::{ensure, Result};
use realfft::RealFftPlanner;
use std::path::Path;

pub fn impacts(path: &Path) -> Result<Vec<f64>> {
    let mut reader = hound::WavReader::open(path)?;
    let spec = reader.spec();
    ensure!(
        spec.channels == 1
            && spec.sample_rate == 16000
            && spec.bits_per_sample == 16
            && spec.sample_format == hound::SampleFormat::Int,
        "expected mono 16-bit PCM at 16 kHz"
    );
    let fft = RealFftPlanner::<f64>::new().plan_fft_forward(512);
    let mut scratch = fft.make_scratch_vec();
    let mut spectrum = fft.make_output_vec();
    let mut frame = [0.; 512];
    let window: [f32; 512] = std::array::from_fn(|i| {
        (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / 511.).cos()) as f32
    });
    let mut energy = Vec::new();
    let mut samples = [0f32; 512];
    let mut n = 0;
    for sample in reader.samples::<i16>() {
        samples[n] = sample? as f32 / 32768.;
        n += 1;
        if n < 512 {
            continue;
        }
        for i in 0..512 {
            frame[i] = (samples[i] * window[i]) as f64;
        }
        fft.process_with_scratch(&mut frame, &mut spectrum, &mut scratch)?;
        // Strictly between 1200 and 7000 Hz, 31.25 Hz per bin.
        let band = &spectrum[39..224];
        energy.push((band.iter().map(|x| x.norm_sqr()).sum::<f64>() / band.len() as f64) as f32);
        samples.copy_within(160.., 0);
        n -= 160;
    }
    Ok(peaks(&energy))
}

fn peaks(energy: &[f32]) -> Vec<f64> {
    let n = energy.len();
    if n == 0 {
        return vec![];
    }
    let mut sorted = energy.to_vec();
    let rank = (n - 1) as f64 * 0.2;
    let (lower, hi, _) = sorted.select_nth_unstable_by(rank.ceil() as usize, f32::total_cmp);
    let lo = lower.iter().copied().fold(0., f32::max);
    let threshold = 0.01f64.max(2. * (f64::from(*hi) - (rank.ceil() - rank) * f64::from(*hi - lo)));
    let size = n.min(101);
    let mut hits = Vec::<(usize, f64)>::new();
    for (i, &value) in energy.iter().enumerate() {
        if f64::from(value) <= threshold {
            continue;
        }
        // Same zero padding and even-window alignment as numpy.convolve(..., 'same').
        let range = i.saturating_sub(size / 2)..n.min(i + size.div_ceil(2));
        let baseline = energy[range].iter().map(|&x| f64::from(x)).sum::<f64>() / size as f64;
        let strength = f64::from(value) / baseline.max(0.00001);
        if strength <= 3. {
            continue;
        }
        if let Some(last) = hits.last_mut() {
            if i - last.0 < 10 {
                if strength > last.1 {
                    *last = (i, strength);
                }
                continue;
            }
        }
        hits.push((i, strength));
    }
    hits.into_iter().map(|(i, _)| i as f64 / 100.).collect()
}

#[test]
fn transient_spacing() {
    assert!(peaks(&[]).is_empty());
    assert!(peaks(&[0.; 128]).is_empty());
    let mut e = [0.; 200];
    e[60] = 1.;
    e[69] = 2.;
    e[79] = 1.;
    assert_eq!(peaks(&e), [0.69, 0.79]);
}
