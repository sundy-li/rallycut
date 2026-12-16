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
    let mut detector = Detector::new();
    for sample in reader.samples::<i16>() {
        detector.push(sample? as f32 / 32768.)?;
    }
    Ok(peaks(&detector.energy))
}
struct Detector {
    fft: std::sync::Arc<dyn realfft::RealToComplex<f64>>,
    scratch: Vec<rustfft::num_complex::Complex64>,
    spectrum: Vec<rustfft::num_complex::Complex64>,
    window: [f32; 512],
    samples: [f32; 512],
    n: usize,
    energy: Vec<f32>,
}
impl Detector {
    fn new() -> Self {
        let fft = RealFftPlanner::<f64>::new().plan_fft_forward(512);
        let scratch = fft.make_scratch_vec();
        let spectrum = fft.make_output_vec();
        let window: [f32; 512] = std::array::from_fn(|i| {
            (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / 511.).cos()) as f32
        });
        Self {
            fft,
            scratch,
            spectrum,
            window,
            samples: [0.; 512],
            n: 0,
            energy: vec![],
        }
    }
    fn push(&mut self, value: f32) -> Result<()> {
        self.samples[self.n] = value;
        self.n += 1;
        if self.n < 512 {
            return Ok(());
        }
        let mut frame =
            std::array::from_fn::<_, 512, _>(|i| (self.samples[i] * self.window[i]) as f64);
        self.fft
            .process_with_scratch(&mut frame, &mut self.spectrum, &mut self.scratch)?;
        // Strictly between 1200 and 7000 Hz, 31.25 Hz per bin.
        let band = &self.spectrum[39..224];
        self.energy
            .push((band.iter().map(|x| x.norm_sqr()).sum::<f64>() / band.len() as f64) as f32);
        self.samples.copy_within(160.., 0);
        self.n -= 160;
        Ok(())
    }
}

// A box filter integrates input PCM over each 16 kHz sample interval. Keep
// fractional phase across codec buffers and re-anchor after PTS discontinuities.
pub(crate) struct Stream {
    detector: Detector,
    rate: u32,
    phase: u32,
    sum: f64,
    origin: f64,
    frames: u64,
    completed: Vec<f64>,
}
impl Stream {
    pub fn new(rate: u32, pts: f64) -> Self {
        Self {
            detector: Detector::new(),
            rate,
            phase: 0,
            sum: 0.,
            origin: pts,
            frames: 0,
            completed: vec![],
        }
    }
    fn flush(&mut self) {
        self.completed.extend(
            peaks(&self.detector.energy)
                .into_iter()
                .map(|t| self.origin + t),
        );
    }
    pub fn feed(&mut self, pts: f64, rate: u32, channels: usize, bytes: &[u8]) -> Result<()> {
        ensure!(
            (8000..=192000).contains(&rate)
                && (1..=8).contains(&channels)
                && bytes.len().is_multiple_of(2 * channels)
                && pts.is_finite(),
            "invalid PCM"
        );
        if self.rate != rate || (pts - self.origin - self.frames as f64 / rate as f64).abs() > 0.005
        {
            self.flush();
            let previous = std::mem::take(&mut self.completed);
            *self = Self::new(rate, pts);
            self.completed = previous;
        }
        for frame in bytes.chunks_exact(2 * channels) {
            let mono = frame
                .chunks_exact(2)
                .map(|s| i16::from_le_bytes([s[0], s[1]]) as f64)
                .sum::<f64>()
                / (channels as f64 * 32768.);
            let mut left = 16000;
            while left > 0 {
                let take = left.min(rate - self.phase);
                self.sum += mono * take as f64;
                self.phase += take;
                left -= take;
                if self.phase == rate {
                    self.detector.push((self.sum / rate as f64) as f32)?;
                    self.phase = 0;
                    self.sum = 0.;
                }
            }
            self.frames += 1;
        }
        Ok(())
    }
    pub fn finish(mut self) -> Vec<f64> {
        self.flush();
        self.completed
    }
}

#[test]
fn pcm_chunks_preserve_pts() {
    let mut pcm = vec![0u8; 44100 * 4];
    pcm[44100 * 2..44100 * 2 + 4].fill(127);
    let mut stream = Stream::new(44100, 0.25);
    for (i, chunk) in pcm.chunks(4096).enumerate() {
        stream
            .feed(0.25 + i as f64 * 1024. / 44100., 44100, 2, chunk)
            .unwrap();
    }
    let times = stream.finish();
    assert_eq!(times.len(), 1);
    assert!((times[0] - 0.75).abs() < 0.04);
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
