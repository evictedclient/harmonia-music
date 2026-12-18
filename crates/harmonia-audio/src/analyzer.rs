//! Real-time spectrum, waveform and beat analysis.
//!
//! The analyser keeps a 2048-sample ring buffer, applies a Hann window, runs a
//! forward FFT with `rustfft`, and folds the result into log-spaced bands.
//! Bands use fast attack / slow release smoothing so 30 fps emission looks
//! fluid without noticeable lag. All state transitions are driven by samples,
//! not wall-clock time, which keeps the analyzer deterministic in tests.

use crate::AudioError;
use rustfft::{num_complex::Complex32, Fft, FftPlanner};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// FFT window size in samples (43 ms at 48 kHz). Fixed so band edges stay
/// comparable across devices.
pub const FFT_SIZE: usize = 2048;

const MIN_BAND_HZ: f32 = 30.0;
const MAX_BAND_HZ: f32 = 16_000.0;
const MAX_ANALYSIS_HZ_RATIO: f32 = 0.45;

// Loudness normalisation: gain each window toward a fixed RMS target before
// the FFT and waveform, so the same song maps to the same bars at low or high
// Soloist volume. Raw `rms` and `peak` stay unscaled for the UI silence gate.
const AGC_TARGET_RMS: f32 = 0.10;
const AGC_MIN_GAIN: f32 = 0.05;
const AGC_MAX_GAIN: f32 = 400.0;
// Signal gets louder (gain falls) / quieter (gain rises), per FFT window.
const AGC_ATTACK: f32 = 0.35;
const AGC_RELEASE: f32 = 0.18;
// Digital near-silence: hold gain and feed zeros, so nothing is amplified.
const AGC_GATE_RMS: f32 = 0.00006;
const AGC_GATE_PEAK: f32 = 0.0002;

// Display mapping: lift quiet detail above a small noise floor, then compress
// with a power curve so both quiet and loud passages move visibly.
const BAND_GAIN: f32 = 2.2;
const BAND_NOISE_FLOOR: f32 = 0.012;
const BAND_CURVE: f32 = 0.65;

// Per-window smoothing coefficients (one FFT window ~43 ms at 48 kHz).
const ATTACK: f32 = 0.55;
const RELEASE: f32 = 0.12;

// Beat detection (low-band energy gate).
const LOW_AVG_ALPHA: f32 = 0.10;
const BEAT_RELATIVE: f32 = 1.28;
const BEAT_MARGIN: f32 = 0.035;
const BEAT_MIN_ENERGY: f32 = 0.055;
const BEAT_COOLDOWN_SECS: f32 = 0.15;
const BEAT_LOW_MIN_HZ: f32 = 30.0;
const BEAT_LOW_MAX_HZ: f32 = 180.0;

/// Number of spectrum bands and waveform points produced by an [`Analyzer`].
///
/// `bands` must be in `8..=256`, `waveform_points` in `16..=1024`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnalyzerConfig {
    pub bands: usize,
    pub waveform_points: usize,
}

impl Default for AnalyzerConfig {
    fn default() -> Self {
        Self {
            bands: 64,
            waveform_points: 128,
        }
    }
}

impl AnalyzerConfig {
    /// Create and validate a configuration.
    pub fn new(bands: usize, waveform_points: usize) -> Result<Self, AudioError> {
        let config = Self {
            bands,
            waveform_points,
        };
        config.validate()?;
        Ok(config)
    }

    /// Check that both dimensions are within the supported range.
    pub fn validate(&self) -> Result<(), AudioError> {
        if !(8..=256).contains(&self.bands) {
            return Err(AudioError::InvalidConfig(format!(
                "bands must be between 8 and 256, got {}",
                self.bands
            )));
        }
        if !(16..=1024).contains(&self.waveform_points) {
            return Err(AudioError::InvalidConfig(format!(
                "waveform_points must be between 16 and 1024, got {}",
                self.waveform_points
            )));
        }
        Ok(())
    }
}

/// One analysis frame, serialized directly to the UI bridge and FFI callers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpectrumFrame {
    /// Log-spaced band levels in `0.0..=1.0` (length = `config.bands`).
    pub bands: Vec<f32>,
    /// Most recent PCM window, downsampled to `-1.0..=1.0`
    /// (length = `config.waveform_points`).
    pub waveform: Vec<f32>,
    /// Root-mean-square level of the analysis window, `0.0..=1.0`.
    pub rms: f32,
    /// Absolute peak sample of the analysis window, `0.0..=1.0`.
    pub peak: f32,
    /// Overall spectral energy, `0.0..=1.0`.
    pub energy: f32,
    /// True on the frame where a low-frequency transient crossed the beat gate.
    pub beat: bool,
    /// Sample rate of the audio that produced this frame.
    pub sample_rate: u32,
}

/// Stateful real-time analyzer. Not internally locked; use from one thread at
/// a time (or wrap in a mutex).
pub struct Analyzer {
    config: AnalyzerConfig,
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    ring: Vec<f32>,
    ring_pos: usize,
    ring_filled: usize,
    fft_buf: Vec<Complex32>,
    scratch: Vec<Complex32>,
    bands: Vec<f32>,
    waveform: Vec<f32>,
    ranges: Vec<(usize, usize)>,
    low_range: (usize, usize),
    sample_rate: u32,
    low_avg: f32,
    samples_since_beat: u64,
    rms: f32,
    peak: f32,
    energy: f32,
    last_beat: bool,
    agc_gain: f32,
}

impl Analyzer {
    /// Create an analyser with the given validated configuration.
    pub fn new(config: AnalyzerConfig) -> Result<Self, AudioError> {
        config.validate()?;

        let mut planner = FftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(FFT_SIZE);
        let window = (0..FFT_SIZE)
            .map(|i| {
                let t = i as f32 / (FFT_SIZE - 1) as f32;
                0.5 - 0.5 * (std::f32::consts::TAU * t).cos()
            })
            .collect();

        Ok(Self {
            config,
            fft,
            window,
            ring: vec![0.0; FFT_SIZE],
            ring_pos: 0,
            ring_filled: 0,
            fft_buf: vec![Complex32::new(0.0, 0.0); FFT_SIZE],
            scratch: vec![Complex32::new(0.0, 0.0); FFT_SIZE],
            bands: vec![0.0; config.bands],
            waveform: vec![0.0; config.waveform_points],
            ranges: Vec::with_capacity(config.bands),
            low_range: (1, 2),
            sample_rate: 0,
            low_avg: 0.0,
            samples_since_beat: u64::MAX / 4,
            rms: 0.0,
            peak: 0.0,
            energy: 0.0,
            last_beat: false,
            agc_gain: 1.0,
        })
    }

    /// The configuration this analyser was created with.
    pub fn config(&self) -> AnalyzerConfig {
        self.config
    }

    /// Last sample rate seen by the analyser (0 before the first call).
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Clear all audio history, smoothing and beat state. Configuration and
    /// sample rate are kept. Use when playback stops or seeks.
    pub fn reset(&mut self) {
        self.ring.fill(0.0);
        self.ring_pos = 0;
        self.ring_filled = 0;
        self.bands.fill(0.0);
        self.waveform.fill(0.0);
        self.rms = 0.0;
        self.peak = 0.0;
        self.energy = 0.0;
        self.agc_gain = 1.0;
        self.low_avg = 0.0;
        self.samples_since_beat = u64::MAX / 4;
        self.last_beat = false;
    }

    /// Feed mono PCM samples (nominally `-1.0..=1.0`) at `sample_rate` Hz and
    /// return the latest frame.
    ///
    /// * Non-finite and out-of-range samples are clamped to `-1.0..=1.0`.
    /// * Empty slices return the current frame without changing history.
    /// * Invalid sample rates (`< 8000` or `> 192000`) return a silent frame
    ///   for that rate and leave state untouched.
    /// * Changing the sample rate resets history and band edges.
    /// * Frames are produced once a full 2048-sample window is available;
    ///   before that the returned frame is silent with correct dimensions.
    pub fn process(&mut self, samples: &[f32], sample_rate: u32) -> SpectrumFrame {
        if !is_supported_rate(sample_rate) {
            return self.silent_frame(sample_rate);
        }

        if self.sample_rate != sample_rate {
            self.sample_rate = sample_rate;
            self.configure_band_edges();
            self.reset();
        }

        if samples.is_empty() {
            return self.frame(false);
        }

        // Only the newest FFT_SIZE samples can affect the FFT. Keep the ring
        // update simple and branch-light.
        let incoming = if samples.len() > FFT_SIZE {
            &samples[samples.len() - FFT_SIZE..]
        } else {
            samples
        };
        for &raw in incoming {
            let sample = if raw.is_finite() {
                raw.clamp(-1.0, 1.0)
            } else {
                0.0
            };
            self.ring[self.ring_pos] = sample;
            self.ring_pos += 1;
            if self.ring_pos == FFT_SIZE {
                self.ring_pos = 0;
            }
            if self.ring_filled < FFT_SIZE {
                self.ring_filled += 1;
            }
        }
        self.samples_since_beat = self
            .samples_since_beat
            .saturating_add(samples.len() as u64);

        let analyzed = self.ring_filled == FFT_SIZE;
        if analyzed {
            self.analyze_window();
        }
        let beat = analyzed && self.last_beat;
        self.last_beat = false;
        self.frame(beat)
    }

    fn silent_frame(&self, sample_rate: u32) -> SpectrumFrame {
        SpectrumFrame {
            bands: vec![0.0; self.config.bands],
            waveform: vec![0.0; self.config.waveform_points],
            rms: 0.0,
            peak: 0.0,
            energy: 0.0,
            beat: false,
            sample_rate,
        }
    }

    fn frame(&self, beat: bool) -> SpectrumFrame {
        SpectrumFrame {
            bands: self.bands.clone(),
            waveform: self.waveform.clone(),
            rms: self.rms,
            peak: self.peak,
            energy: self.energy,
            beat,
            sample_rate: self.sample_rate,
        }
    }

    /// Choose log-spaced band edges from 30 Hz up to 16 kHz or 45% of Nyquist,
    /// whichever is lower. Each band covers at least one FFT bin.
    fn configure_band_edges(&mut self) {
        let sr = self.sample_rate as f32;
        let max_hz = (sr * MAX_ANALYSIS_HZ_RATIO).clamp(MIN_BAND_HZ * 1.5, MAX_BAND_HZ);
        let bins = FFT_SIZE;
        let half = FFT_SIZE / 2;
        let log_span = (max_hz / MIN_BAND_HZ).ln();

        self.ranges.clear();
        for i in 0..self.config.bands {
            let f0 = MIN_BAND_HZ * (log_span * i as f32 / self.config.bands as f32).exp();
            let f1 = MIN_BAND_HZ * (log_span * (i + 1) as f32 / self.config.bands as f32).exp();
            let b0 = ((f0 * bins as f32 / sr).floor() as usize).clamp(1, half - 1);
            let b1 = ((f1 * bins as f32 / sr).ceil() as usize).clamp(b0 + 1, half + 1);
            self.ranges.push((b0, b1));
        }

        let low0 = ((BEAT_LOW_MIN_HZ * bins as f32 / sr).floor() as usize).clamp(1, half - 1);
        let low1 = ((BEAT_LOW_MAX_HZ * bins as f32 / sr).ceil() as usize).clamp(low0 + 1, half + 1);
        self.low_range = (low0, low1);
    }

    fn analyze_window(&mut self) {
        let inv_n = 1.0 / FFT_SIZE as f32;
        let mut sum_sq = 0.0f32;
        let mut peak = 0.0f32;

        for i in 0..FFT_SIZE {
            let sample = self.ring[(self.ring_pos + i) % FFT_SIZE];
            sum_sq += sample * sample;
            peak = peak.max(sample.abs());
        }

        self.rms = (sum_sq * inv_n).sqrt().clamp(0.0, 1.0);
        self.peak = peak.clamp(0.0, 1.0);

        // Normalise each window to a fixed RMS target. Silence holds the gain
        // and contributes zeros, so silence stays silent.
        let active = self.rms >= AGC_GATE_RMS && self.peak >= AGC_GATE_PEAK;
        let window_gain = if active {
            let desired = (AGC_TARGET_RMS / self.rms).clamp(AGC_MIN_GAIN, AGC_MAX_GAIN);
            let coefficient = if desired < self.agc_gain {
                AGC_ATTACK
            } else {
                AGC_RELEASE
            };
            self.agc_gain += (desired - self.agc_gain) * coefficient;
            self.agc_gain
        } else {
            0.0
        };

        for i in 0..FFT_SIZE {
            let sample = (self.ring[(self.ring_pos + i) % FFT_SIZE] * window_gain).clamp(-1.0, 1.0);
            self.fft_buf[i] = Complex32::new(sample * self.window[i], 0.0);
        }

        self.fft.process_with_scratch(&mut self.fft_buf, &mut self.scratch);

        // A full-scale sine on an exact bin has magnitude N/4 after a Hann
        // window. Scaling by 4/N maps its amplitude to ~1.0.
        let magnitude_scale = 4.0 * inv_n;
        let half = FFT_SIZE / 2;

        // Low-band energy is measured from the raw spectrum, before the
        // visual smoothing curve, so beats stay punchy.
        let (low0, low1) = self.low_range;
        let mut low_energy = 0.0f32;
        for bin in low0..low1.min(half + 1) {
            let mag = self.fft_buf[bin].norm() * magnitude_scale;
            if mag > low_energy {
                low_energy = mag;
            }
        }

        let mut band_sq_sum = 0.0f32;
        for (index, &(b0, b1)) in self.ranges.iter().enumerate() {
            let mut max_mag = 0.0f32;
            for bin in b0..b1.min(half + 1) {
                let mag = self.fft_buf[bin].norm() * magnitude_scale;
                if mag > max_mag {
                    max_mag = mag;
                }
            }
            let lifted = (max_mag * BAND_GAIN - BAND_NOISE_FLOOR).max(0.0);
            let target = lifted.powf(BAND_CURVE).clamp(0.0, 1.0);
            let previous = self.bands[index];
            let coefficient = if target > previous { ATTACK } else { RELEASE };
            let next = (previous + (target - previous) * coefficient).clamp(0.0, 1.0);
            self.bands[index] = next;
            band_sq_sum += next * next;
        }
        self.energy = (band_sq_sum / self.bands.len() as f32)
            .sqrt()
            .clamp(0.0, 1.0);

        // Beat gate: a low-band transient must clear both an adaptive average
        // and an absolute floor, with a sample-counted refractory period.
        let cooldown_samples = (self.sample_rate as f32 * BEAT_COOLDOWN_SECS) as u64;
        let threshold = (self.low_avg * BEAT_RELATIVE + BEAT_MARGIN).max(BEAT_MIN_ENERGY);
        let is_beat =
            low_energy > threshold && self.samples_since_beat >= cooldown_samples;
        self.low_avg += (low_energy - self.low_avg) * LOW_AVG_ALPHA;
        self.last_beat = is_beat;
        if is_beat {
            self.samples_since_beat = 0;
        }

        self.compute_waveform(window_gain);
    }

    /// Downsample the newest full window into `waveform_points` block averages.
    fn compute_waveform(&mut self, gain: f32) {
        let points = self.config.waveform_points;
        for (i, slot) in self.waveform.iter_mut().enumerate() {
            let start = i * FFT_SIZE / points;
            let end = ((i + 1) * FFT_SIZE / points).max(start + 1).min(FFT_SIZE);
            let mut sum = 0.0f32;
            for n in start..end {
                sum += self.ring[(self.ring_pos + n) % FFT_SIZE];
            }
            let value = (sum / (end - start) as f32) * gain;
            *slot = if value.is_finite() {
                value.clamp(-1.0, 1.0)
            } else {
                0.0
            };
        }
    }
}

fn is_supported_rate(sample_rate: u32) -> bool {
    (8_000..=192_000).contains(&sample_rate)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: u32 = 48_000;

    fn sine(freq_hz: f32, amplitude: f32, sample_rate: u32, count: usize, phase_offset: f32) -> Vec<f32> {
        (0..count)
            .map(|i| {
                let phase = std::f32::consts::TAU * freq_hz * (i as f32 + phase_offset) / sample_rate as f32;
                amplitude * phase.sin()
            })
            .collect()
    }

    fn feed(analyzer: &mut Analyzer, samples: &[f32], rate: u32, chunk: usize) -> SpectrumFrame {
        let mut last = analyzer.process(&[], rate);
        for part in samples.chunks(chunk) {
            last = analyzer.process(part, rate);
        }
        last
    }

    fn peak_band(frame: &SpectrumFrame) -> usize {
        frame
            .bands
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.partial_cmp(b.1).unwrap())
            .map(|(i, _)| i)
            .unwrap_or(0)
    }

    #[test]
    fn config_validation_and_defaults() {
        let defaults = AnalyzerConfig::default();
        assert_eq!(defaults.bands, 64);
        assert_eq!(defaults.waveform_points, 128);
        assert!(AnalyzerConfig::new(8, 16).is_ok());
        assert!(AnalyzerConfig::new(256, 1024).is_ok());
        assert!(AnalyzerConfig::new(7, 16).is_err());
        assert!(AnalyzerConfig::new(257, 16).is_err());
        assert!(AnalyzerConfig::new(64, 15).is_err());
        assert!(AnalyzerConfig::new(64, 1025).is_err());
        assert!(Analyzer::new(AnalyzerConfig { bands: 0, waveform_points: 128 }).is_err());
    }

    #[test]
    fn frame_dimensions_follow_config() {
        let mut analyzer = Analyzer::new(AnalyzerConfig::new(32, 64).unwrap()).unwrap();
        let frame = analyzer.process(&[0.0; 256], SR);
        assert_eq!(frame.bands.len(), 32);
        assert_eq!(frame.waveform.len(), 64);
        assert_eq!(frame.sample_rate, SR);
    }

    #[test]
    fn sine_wave_concentrates_energy_in_expected_band() {
        let mut analyzer = Analyzer::new(AnalyzerConfig::default()).unwrap();
        let samples = sine(1000.0, 0.8, SR, FFT_SIZE * 12, 0.0);
        let frame = feed(&mut analyzer, &samples, SR, FFT_SIZE);
        let expected = ((1000.0f32 / 30.0).ln() / (16_000.0f32 / 30.0).ln() * 64.0) as usize;
        let peak = peak_band(&frame);
        assert!(
            (peak as isize - expected as isize).abs() <= 2,
            "peak band {peak}, expected near {expected}, bands={:?}",
            frame.bands
        );
        assert!(frame.bands[peak] > 0.25, "peak band too quiet: {}", frame.bands[peak]);
        assert!(frame.peak > 0.7 && frame.peak <= 1.0);
        assert!(frame.rms > 0.4 && frame.rms <= 1.0);
        assert!(frame.energy > 0.02);
        // Far-away bands should not light up from a clean tone.
        assert!(frame.bands[4] < 0.15);
        assert!(frame.bands[60] < 0.15);
    }

    #[test]
    fn silence_produces_near_zero_values_and_no_beat() {
        let mut analyzer = Analyzer::new(AnalyzerConfig::default()).unwrap();
        let samples = vec![0.0f32; FFT_SIZE * 8];
        let frame = feed(&mut analyzer, &samples, SR, FFT_SIZE);
        assert!(frame.bands.iter().all(|v| *v < 1e-4), "{:?}", frame.bands);
        assert!(frame.waveform.iter().all(|v| v.abs() < 1e-6));
        assert_eq!(frame.rms, 0.0);
        assert_eq!(frame.peak, 0.0);
        assert_eq!(frame.energy, 0.0);
        assert!(!frame.beat);
    }

    #[test]
    fn waveform_is_bounded_and_uses_recent_samples() {
        let mut analyzer = Analyzer::new(AnalyzerConfig::default()).unwrap();
        let samples = sine(440.0, 0.9, SR, FFT_SIZE * 4, 0.0);
        let frame = feed(&mut analyzer, &samples, SR, 512);
        assert_eq!(frame.waveform.len(), 128);
        assert!(frame.waveform.iter().all(|v| (-1.0..=1.0).contains(v)));
        let max_abs = frame.waveform.iter().fold(0.0f32, |acc, v| acc.max(v.abs()));
        assert!(max_abs > 0.05, "waveform looks flat: {max_abs}");

        // A constant +1 signal levels out at the normalisation target.
        let mut constant = Analyzer::new(AnalyzerConfig::default()).unwrap();
        let frame = feed(&mut constant, &vec![1.0f32; FFT_SIZE * 60], SR, FFT_SIZE);
        assert!(frame
            .waveform
            .iter()
            .all(|v| (*v - AGC_TARGET_RMS).abs() < 0.01));
    }

    #[test]
    fn quiet_and_loud_playback_produce_the_same_bars() {
        let mut quiet = Analyzer::new(AnalyzerConfig::default()).unwrap();
        let mut loud = Analyzer::new(AnalyzerConfig::default()).unwrap();
        let quiet_samples = sine(440.0, 0.008, SR, FFT_SIZE * 60, 0.0);
        let loud_samples = sine(440.0, 0.8, SR, FFT_SIZE * 60, 0.0);
        let mut qf = quiet.process(&[], SR);
        let mut lf = loud.process(&[], SR);
        for (q, l) in quiet_samples.chunks(FFT_SIZE).zip(loud_samples.chunks(FFT_SIZE)) {
            qf = quiet.process(q, SR);
            lf = loud.process(l, SR);
        }
        // Raw levels still show the 100x input difference.
        assert!(qf.peak > 0.005 && qf.peak < 0.02, "quiet peak {}", qf.peak);
        assert!(lf.peak > 0.7, "loud peak {}", lf.peak);
        // Bands, energy and waveform converge to the same picture.
        let band_diff = qf
            .bands
            .iter()
            .zip(&lf.bands)
            .fold(0.0f32, |acc, (a, b)| acc.max((a - b).abs()));
        assert!(band_diff < 0.005, "bands differ at different volumes: {band_diff}");
        let wave_diff = qf
            .waveform
            .iter()
            .zip(&lf.waveform)
            .fold(0.0f32, |acc, (a, b)| acc.max((a - b).abs()));
        assert!(wave_diff < 0.005, "waveform differs at different volumes: {wave_diff}");
        assert!((qf.energy - lf.energy).abs() < 0.005);
    }

    #[test]
    fn very_quiet_playback_still_drives_bars() {
        let mut analyzer = Analyzer::new(AnalyzerConfig::default()).unwrap();
        let samples = sine(440.0, 0.0015, SR, FFT_SIZE * 60, 0.0);
        let frame = feed(&mut analyzer, &samples, SR, FFT_SIZE);
        assert!(frame.peak < 0.003 && frame.peak > 0.0005);
        assert!(frame.bands[peak_band(&frame)] > 0.3, "bands={:?}", frame.bands);
        assert!(frame.energy > 0.05, "energy {}", frame.energy);
        let max_wave = frame.waveform.iter().fold(0.0f32, |acc, v| acc.max(v.abs()));
        assert!(max_wave > 0.08, "waveform too quiet: {max_wave}");
    }

    #[test]
    fn below_gate_noise_stays_silent() {
        let mut analyzer = Analyzer::new(AnalyzerConfig::default()).unwrap();
        let samples = sine(440.0, 0.0001, SR, FFT_SIZE * 30, 0.0);
        let frame = feed(&mut analyzer, &samples, SR, FFT_SIZE);
        assert!(frame.peak > 0.0 && frame.peak < 0.0002);
        assert!(frame.bands.iter().all(|v| *v == 0.0), "{:?}", frame.bands);
        assert!(frame.waveform.iter().all(|v| *v == 0.0));
        assert_eq!(frame.energy, 0.0);
        assert!(!frame.beat);
    }

    #[test]
    fn maximized_and_garbage_input_stays_normalized() {
        let mut analyzer = Analyzer::new(AnalyzerConfig::default()).unwrap();
        let mut samples = vec![1.0f32; FFT_SIZE * 3];
        for (i, s) in samples.iter_mut().enumerate() {
            if i % 3 == 0 {
                *s = -1.0;
            }
            if i % 101 == 0 {
                *s = f32::NAN;
            }
            if i % 211 == 0 {
                *s = f32::INFINITY;
            }
            if i % 307 == 0 {
                *s = -12.0;
            }
        }
        let frame = feed(&mut analyzer, &samples, SR, 777);
        assert!(frame.bands.iter().all(|v| (0.0..=1.0).contains(v)));
        assert!(frame.waveform.iter().all(|v| (-1.0..=1.0).contains(v)));
        for value in [frame.rms, frame.peak, frame.energy] {
            assert!(value.is_finite(), "non-finite level");
            assert!((0.0..=1.0).contains(&value), "level out of range: {value}");
        }
    }

    #[test]
    fn continuous_tone_does_not_keep_triggering_beats_after_adaptation() {
        let mut analyzer = Analyzer::new(AnalyzerConfig::default()).unwrap();
        // Warm up with silence so the first low tone is a clear transient.
        for _ in 0..8 {
            analyzer.process(&[0.0; FFT_SIZE], SR);
        }
        let tone = sine(120.0, 0.9, SR, FFT_SIZE * 4, 0.0);
        let mut burst_beats = 0;
        for chunk in tone.chunks(FFT_SIZE) {
            if analyzer.process(chunk, SR).beat {
                burst_beats += 1;
            }
        }
        assert!(burst_beats >= 1, "low-frequency burst did not trigger a beat");

        // Let the adaptive average settle, then verify a steady tone is quiet.
        let steady = sine(120.0, 0.9, SR, FFT_SIZE * 48, 1234.0);
        let chunks: Vec<&[f32]> = steady.chunks(FFT_SIZE).collect();
        for chunk in &chunks[..chunks.len() - 12] {
            analyzer.process(chunk, SR);
        }
        let late_beats = chunks[chunks.len() - 12..]
            .iter()
            .filter(|chunk| analyzer.process(chunk, SR).beat)
            .count();
        assert_eq!(late_beats, 0, "steady tone kept triggering beats");
    }

    #[test]
    fn beats_require_cooldown() {
        let mut analyzer = Analyzer::new(AnalyzerConfig::default()).unwrap();
        // Alternate silence and a 120 Hz burst every 3 windows (~128 ms).
        // Cooldown is 150 ms, so beats cannot occur on every burst.
        let burst = sine(120.0, 0.95, SR, FFT_SIZE, 0.0);
        let silence = vec![0.0f32; FFT_SIZE];
        let mut beats = 0;
        for i in 0..16 {
            // Reset the beat average with a long quiet gap, then burst.
            for _ in 0..12 {
                analyzer.process(&silence, SR);
            }
            if i % 2 == 0 {
                let mut triggered = false;
                for chunk in burst.chunks(FFT_SIZE) {
                    triggered |= analyzer.process(chunk, SR).beat;
                }
                if triggered {
                    beats += 1;
                }
            }
        }
        assert!(beats >= 4, "expected bursts to beat, got {beats}");
        assert!(beats <= 8);
    }

    #[test]
    fn smoothing_decays_after_the_tone_stops() {
        let mut analyzer = Analyzer::new(AnalyzerConfig::default()).unwrap();
        let tone = sine(1000.0, 0.8, SR, FFT_SIZE * 10, 0.0);
        let loud = feed(&mut analyzer, &tone, SR, FFT_SIZE);
        let peak = peak_band(&loud);
        let after_one = analyzer.process(&[0.0; FFT_SIZE], SR);
        let after_many = feed(&mut analyzer, &vec![0.0; FFT_SIZE * 60], SR, FFT_SIZE);
        assert!(after_one.bands[peak] > 0.05);
        assert!(after_many.bands[peak] < after_one.bands[peak] * 0.25);
        assert!(after_many.bands[peak] < 0.02);
    }

    #[test]
    fn chunking_does_not_change_waveform_or_levels() {
        let samples = sine(330.0, 0.5, SR, FFT_SIZE * 40, 0.0);
        let mut a = Analyzer::new(AnalyzerConfig::default()).unwrap();
        let mut b = Analyzer::new(AnalyzerConfig::default()).unwrap();
        // Long enough for both gain histories to settle on the same RMS target.
        let mut frame_a = a.process(&[], SR);
        for chunk in samples.chunks(512) {
            frame_a = a.process(chunk, SR);
        }
        let mut frame_b = b.process(&[], SR);
        for chunk in samples.chunks(2048) {
            frame_b = b.process(chunk, SR);
        }
        assert_eq!(frame_a.bands.len(), frame_b.bands.len());
        // Both analysers have seen the same last 2048 samples and settled gain,
        // so verify the raw and normalised window representations match.
        let wf_max = frame_a
            .waveform
            .iter()
            .zip(&frame_b.waveform)
            .fold(0.0f32, |acc, (x, y)| acc.max((x - y).abs()));
        assert!(wf_max < 1e-3, "waveform mismatch: {wf_max}");
        assert!((frame_a.peak - frame_b.peak).abs() < 1e-4);
        assert!((frame_a.rms - frame_b.rms).abs() < 1e-3);
    }

    #[test]
    fn empty_invalid_and_mixed_rate_chunks_are_safe() {
        let mut analyzer = Analyzer::new(AnalyzerConfig::default()).unwrap();
        let empty = analyzer.process(&[], SR);
        assert_eq!(empty.bands.len(), 64);
        assert!(!empty.beat);

        let bad = analyzer.process(&[0.5; 128], 0);
        assert_eq!(bad.rms, 0.0);
        assert_eq!(bad.sample_rate, 0);
        let too_fast = analyzer.process(&[0.5; 128], 400_000);
        assert_eq!(too_fast.sample_rate, 400_000);
        assert_eq!(too_fast.rms, 0.0);

        let tone = sine(440.0, 0.6, SR, FFT_SIZE * 3, 0.0);
        let before = feed(&mut analyzer, &tone, SR, FFT_SIZE);
        assert!(before.rms > 0.2);
        assert_eq!(analyzer.sample_rate(), SR);

        // Switching rate clears history and uses new band edges.
        let switched = analyzer.process(&[0.0; 128], 44_100);
        assert_eq!(switched.sample_rate, 44_100);
        assert!(switched.bands.iter().all(|v| *v < 1e-5));
        let tone44 = sine(1000.0, 0.8, 44_100, 2048 * 8, 0.0);
        let frame44 = feed(&mut analyzer, &tone44, 44_100, 2048);
        assert!(peak_band(&frame44) > 25);

        // Oversized chunks are accepted (only the newest window matters).
        let huge = vec![0.25f32; 10_000];
        let frame = analyzer.process(&huge, 44_100);
        assert!(frame.rms > 0.2 && frame.rms <= 1.0);
    }

    #[test]
    fn analyzers_are_deterministic() {
        let samples = sine(880.0, 0.7, SR, FFT_SIZE * 7, 0.0);
        let mut a = Analyzer::new(AnalyzerConfig::default()).unwrap();
        let mut b = Analyzer::new(AnalyzerConfig::default()).unwrap();
        let mut fa = a.process(&[], SR);
        let mut fb = b.process(&[], SR);
        for chunk in samples.chunks(1024) {
            fa = a.process(chunk, SR);
            fb = b.process(chunk, SR);
        }
        assert_eq!(fa, fb);
    }

    #[test]
    fn reset_clears_history() {
        let mut analyzer = Analyzer::new(AnalyzerConfig::default()).unwrap();
        let tone = sine(1000.0, 0.8, SR, FFT_SIZE * 5, 0.0);
        let _ = feed(&mut analyzer, &tone, SR, FFT_SIZE);
        analyzer.reset();
        let frame = analyzer.process(&[], SR);
        assert!(frame.bands.iter().all(|v| *v == 0.0));
        assert_eq!(frame.rms, 0.0);
        assert_eq!(frame.sample_rate, SR);
        assert_eq!(analyzer.sample_rate(), SR);
    }
}
