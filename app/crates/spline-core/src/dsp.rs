//! Real PCM DSP chain for the integrated librespot playback sink.
//!
//! The chain works on interleaved stereo `f64` samples at 44.1 kHz:
//! 6-band peaking equalizer, playback speed resampler, and RMS volume
//! normalizer with a peak limiter. It has no librespot dependency so the math
//! is unit tested with synthetic PCM.

use std::f64::consts::PI;

use crate::models::{AudioSettings, EQ_BAND_COUNT, EQ_BAND_FREQS};

/// Sample rate used by the integrated librespot player.
pub const DSP_SAMPLE_RATE: f64 = 44_100.0;
/// Interleaved channel count (stereo).
pub const DSP_CHANNELS: usize = 2;
/// Q factor for the 6-band peaking equalizer.
pub const EQ_Q: f64 = 1.0;

/// One stereo biquad section in direct form II transposed.
#[derive(Clone, Debug)]
pub struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: [f64; DSP_CHANNELS],
    z2: [f64; DSP_CHANNELS],
}

impl Biquad {
    /// Identity filter (unity gain).
    #[must_use]
    pub fn identity() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
            z1: [0.0; DSP_CHANNELS],
            z2: [0.0; DSP_CHANNELS],
        }
    }

    /// RBJ cookbook peaking EQ biquad.
    #[must_use]
    pub fn peaking(center_hz: f64, q: f64, gain_db: f64, sample_rate: f64) -> Self {
        if gain_db.abs() < f64::EPSILON || center_hz <= 0.0 || sample_rate <= 0.0 {
            return Self::identity();
        }
        let center = center_hz.min(sample_rate * 0.49);
        let a = 10.0_f64.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * center / sample_rate;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q.max(0.01));
        let a0 = 1.0 + alpha / a;
        Self {
            b0: (1.0 + alpha * a) / a0,
            b1: (-2.0 * cos_w0) / a0,
            b2: (1.0 - alpha * a) / a0,
            a1: (-2.0 * cos_w0) / a0,
            a2: (1.0 - alpha / a) / a0,
            z1: [0.0; DSP_CHANNELS],
            z2: [0.0; DSP_CHANNELS],
        }
    }

    /// Filter one sample for one channel.
    #[inline]
    pub fn process_sample(&mut self, channel: usize, input: f64) -> f64 {
        let ch = channel % DSP_CHANNELS;
        let output = self.b0 * input + self.z1[ch];
        self.z1[ch] = self.b1 * input - self.a1 * output + self.z2[ch];
        self.z2[ch] = self.b2 * input - self.a2 * output;
        output
    }

    /// Magnitude response `|H(e^jw)|` at a frequency, for tests and diagnostics.
    #[must_use]
    pub fn magnitude_at(&self, freq_hz: f64, sample_rate: f64) -> f64 {
        let w = 2.0 * PI * freq_hz / sample_rate;
        let (sin_w, cos_w) = w.sin_cos();
        let (sin_2w, cos_2w) = (2.0 * w).sin_cos();
        let num_re = self.b0 + self.b1 * cos_w + self.b2 * cos_2w;
        let num_im = -(self.b1 * sin_w + self.b2 * sin_2w);
        let den_re = 1.0 + self.a1 * cos_w + self.a2 * cos_2w;
        let den_im = -(self.a1 * sin_w + self.a2 * sin_2w);
        ((num_re * num_re + num_im * num_im) / (den_re * den_re + den_im * den_im)).sqrt()
    }

    /// Reset filter state.
    pub fn reset(&mut self) {
        self.z1 = [0.0; DSP_CHANNELS];
        self.z2 = [0.0; DSP_CHANNELS];
    }
}

/// 6-band stereo peaking equalizer.
#[derive(Clone, Debug)]
pub struct Equalizer {
    bands: Vec<Biquad>,
}

impl Equalizer {
    /// Build an equalizer from 6 gain values in dB.
    #[must_use]
    pub fn new(gains_db: &[f64], sample_rate: f64) -> Self {
        let mut bands = Vec::with_capacity(EQ_BAND_COUNT);
        for (index, freq) in EQ_BAND_FREQS.iter().enumerate() {
            let gain = gains_db.get(index).copied().unwrap_or(0.0);
            bands.push(Biquad::peaking(*freq, EQ_Q, gain, sample_rate));
        }
        Self { bands }
    }

    /// Process interleaved stereo samples in place.
    pub fn process(&mut self, samples: &mut [f64]) {
        for frame in samples.as_chunks_mut::<DSP_CHANNELS>().0 {
            for (channel, sample) in frame.iter_mut().enumerate() {
                let mut value = *sample;
                for band in &mut self.bands {
                    value = band.process_sample(channel, value);
                }
                *sample = value;
            }
        }
    }

    /// Band filters (tests and diagnostics).
    #[must_use]
    pub fn bands(&self) -> &[Biquad] {
        &self.bands
    }
}

/// RMS volume normalizer with a stereo peak limiter.
#[derive(Clone, Debug)]
pub struct Normalizer {
    target_rms: f64,
    ceiling: f64,
    smoothing: f64,
    gain: f64,
}

impl Normalizer {
    /// Target RMS -20 dBFS, ceiling -1 dBFS, gentle block smoothing.
    #[must_use]
    pub fn new() -> Self {
        Self::with_params(0.1, 0.891_250_938, 0.25, 1.0)
    }

    /// Build a normalizer with explicit linear RMS target, ceiling, smoothing
    /// (0 = instant, close to 1 = slow), and initial gain.
    #[must_use]
    pub fn with_params(target_rms: f64, ceiling: f64, smoothing: f64, initial_gain: f64) -> Self {
        Self {
            target_rms: target_rms.max(1e-6),
            ceiling: ceiling.clamp(1e-4, 1.0),
            smoothing: smoothing.clamp(0.0, 0.99),
            gain: initial_gain.clamp(0.01, 16.0),
        }
    }

    /// Current linear gain applied to the next block.
    #[must_use]
    pub fn gain(&self) -> f64 {
        self.gain
    }

    /// Process interleaved stereo samples in place.
    pub fn process(&mut self, samples: &mut [f64]) {
        if samples.is_empty() {
            return;
        }
        let count = samples.len() as f64;
        let mean_square = samples.iter().map(|s| s * s).sum::<f64>() / count;
        let rms = mean_square.sqrt();
        let desired = if rms > 1e-9 {
            (self.target_rms / rms).clamp(0.05, 16.0)
        } else {
            self.gain
        };
        self.gain = self.gain * self.smoothing + desired * (1.0 - self.smoothing);
        let peak = samples
            .iter()
            .map(|s| (s * self.gain).abs())
            .fold(0.0_f64, f64::max);
        let limiter = if peak > self.ceiling {
            self.ceiling / peak
        } else {
            1.0
        };
        let total = self.gain * limiter;
        for sample in samples.iter_mut() {
            *sample *= total;
        }
    }
}

impl Default for Normalizer {
    fn default() -> Self {
        Self::new()
    }
}

/// Linear-interpolation stereo speed resampler.
///
/// Speed > 1 consumes input faster (more frames per second, higher pitch);
/// speed < 1 consumes input slower. No pitch preservation is attempted.
#[derive(Clone, Debug)]
pub struct SpeedResampler {
    speed: f64,
    pos: f64,
    buffer: Vec<[f64; DSP_CHANNELS]>,
}

impl SpeedResampler {
    /// Create a resampler at 1.0 speed.
    #[must_use]
    pub fn new(speed: f64) -> Self {
        Self {
            speed: speed.clamp(0.1, 8.0),
            pos: 0.0,
            buffer: Vec::new(),
        }
    }

    /// Set a new speed ratio. Buffered interpolation state is kept.
    pub fn set_speed(&mut self, speed: f64) {
        self.speed = speed.clamp(0.1, 8.0);
    }

    /// Process interleaved stereo samples, replacing `samples` with the
    /// resampled output. A non-unity speed changes the sample count.
    pub fn process(&mut self, samples: &mut Vec<f64>) {
        if (self.speed - 1.0).abs() < 1e-9 {
            return;
        }
        for frame in samples.as_chunks::<DSP_CHANNELS>().0 {
            self.buffer.push([frame[0], frame[1]]);
        }
        let mut out: Vec<f64> = Vec::with_capacity(samples.len());
        while self.buffer.len() >= 2 {
            let index = self.pos.floor();
            if index < 0.0 || (index as usize) + 1 >= self.buffer.len() {
                break;
            }
            let i = index as usize;
            let frac = self.pos - index;
            let a = self.buffer[i];
            let b = self.buffer[i + 1];
            out.push(a[0] + (b[0] - a[0]) * frac);
            out.push(a[1] + (b[1] - a[1]) * frac);
            self.pos += self.speed;
        }
        let consume = self
            .pos
            .floor()
            .max(0.0)
            .min(self.buffer.len().saturating_sub(1) as f64) as usize;
        if consume > 0 {
            self.buffer.drain(0..consume);
            self.pos -= consume as f64;
        }
        *samples = out;
    }
}

/// Full DSP chain driven by [`AudioSettings`].
pub struct DspChain {
    settings: AudioSettings,
    sample_rate: f64,
    eq: Option<Equalizer>,
    normalizer: Option<Normalizer>,
    resampler: SpeedResampler,
}

impl DspChain {
    /// Build a chain for the given settings.
    #[must_use]
    pub fn new(settings: AudioSettings, sample_rate: f64) -> Self {
        let settings = settings.validated();
        let eq = settings
            .eq_enabled
            .then(|| Equalizer::new(&settings.eq_bands_db, sample_rate));
        let normalizer = settings.normalize_volume.then(Normalizer::new);
        let resampler = SpeedResampler::new(settings.playback_speed);
        Self {
            settings,
            sample_rate,
            eq,
            normalizer,
            resampler,
        }
    }

    /// Apply new settings without restarting playback.
    pub fn update_settings(&mut self, settings: AudioSettings) {
        let settings = settings.validated();
        if settings.eq_enabled != self.settings.eq_enabled
            || settings.eq_bands_db != self.settings.eq_bands_db
        {
            self.eq = settings
                .eq_enabled
                .then(|| Equalizer::new(&settings.eq_bands_db, self.sample_rate));
        }
        if settings.normalize_volume != self.settings.normalize_volume {
            self.normalizer = settings.normalize_volume.then(Normalizer::new);
        }
        if (settings.playback_speed - self.settings.playback_speed).abs() > 1e-9 {
            self.resampler.set_speed(settings.playback_speed);
        }
        self.settings = settings;
    }

    /// Process interleaved stereo samples in place.
    pub fn process(&mut self, samples: &mut Vec<f64>) {
        if let Some(eq) = self.eq.as_mut() {
            eq.process(samples);
        }
        if (self.settings.playback_speed - 1.0).abs() > 1e-9 {
            self.resampler.process(samples);
        }
        if let Some(normalizer) = self.normalizer.as_mut() {
            normalizer.process(samples);
        }
    }

    /// Current validated settings.
    #[must_use]
    pub fn settings(&self) -> &AudioSettings {
        &self.settings
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine_samples(freq: f64, amp: f64, frames: usize, sample_rate: f64) -> Vec<f64> {
        let mut out = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let t = i as f64 / sample_rate;
            let s = amp * (2.0 * PI * freq * t).sin();
            out.push(s);
            out.push(s);
        }
        out
    }

    fn rms(samples: &[f64]) -> f64 {
        (samples.iter().map(|s| s * s).sum::<f64>() / samples.len() as f64).sqrt()
    }

    #[test]
    fn peaking_biquad_coefficients_match_rbj_and_unity_gain_is_identity() {
        let flat = Biquad::peaking(1000.0, EQ_Q, 0.0, DSP_SAMPLE_RATE);
        assert_eq!(flat.b0, 1.0);
        assert_eq!(flat.b1, 0.0);
        assert_eq!(flat.a1, 0.0);
        assert!((flat.magnitude_at(1000.0, DSP_SAMPLE_RATE) - 1.0).abs() < 1e-9);

        let boost = Biquad::peaking(1000.0, EQ_Q, 6.0, DSP_SAMPLE_RATE);
        // +6 dB at the center frequency.
        let center = boost.magnitude_at(1000.0, DSP_SAMPLE_RATE);
        let expected = 10.0_f64.powf(6.0 / 20.0);
        assert!(
            (center - expected).abs() < 0.02,
            "center gain {center} expected {expected}"
        );
        // Far from center the response is near unity.
        assert!((boost.magnitude_at(100.0, DSP_SAMPLE_RATE) - 1.0).abs() < 0.1);
        // Cut is symmetric in dB.
        let cut = Biquad::peaking(1000.0, EQ_Q, -6.0, DSP_SAMPLE_RATE);
        let cut_center = cut.magnitude_at(1000.0, DSP_SAMPLE_RATE);
        assert!((cut_center - 1.0 / expected).abs() < 0.02);

        // Coefficients satisfy the normalized a0 = 1 contract.
        let a = 10.0_f64.powf(6.0 / 40.0);
        let w0 = 2.0 * PI * 1000.0 / DSP_SAMPLE_RATE;
        let alpha = w0.sin() / (2.0 * EQ_Q);
        let a0 = 1.0 + alpha / a;
        assert!((boost.b0 - (1.0 + alpha * a) / a0).abs() < 1e-12);
        assert!((boost.a1 - (-2.0 * w0.cos()) / a0).abs() < 1e-12);
    }

    #[test]
    fn eq_six_bands_boost_only_selected_band() {
        let gains = [0.0, 0.0, 0.0, 6.0, 0.0, 0.0];
        let mut eq = Equalizer::new(&gains, DSP_SAMPLE_RATE);
        assert_eq!(eq.bands().len(), 6);
        assert_eq!(EQ_BAND_FREQS, [60.0, 150.0, 400.0, 1000.0, 2400.0, 15000.0]);

        let input = sine_samples(1000.0, 0.2, 44_100, DSP_SAMPLE_RATE);
        let mut boosted = input.clone();
        eq.process(&mut boosted);
        // Skip the settling transient.
        let head = 4410 * 2;
        let before = rms(&input[head..]);
        let after = rms(&boosted[head..]);
        let gain_db = 20.0 * (after / before).log10();
        assert!(
            (gain_db - 6.0).abs() < 0.7,
            "expected about +6 dB, got {gain_db} dB"
        );

        let mut eq_other = Equalizer::new(&gains, DSP_SAMPLE_RATE);
        let low = sine_samples(60.0, 0.2, 44_100, DSP_SAMPLE_RATE);
        let mut low_out = low.clone();
        eq_other.process(&mut low_out);
        let low_db = 20.0 * (rms(&low_out[head..]) / rms(&low[head..])).log10();
        assert!(
            low_db.abs() < 0.3,
            "60 Hz band should stay flat: {low_db} dB"
        );
    }

    #[test]
    fn normalizer_raises_quiet_and_limits_loud_samples() {
        let mut quiet = sine_samples(440.0, 0.05, 4096, DSP_SAMPLE_RATE);
        let mut norm = Normalizer::with_params(0.2, 0.9, 0.0, 1.0);
        norm.process(&mut quiet);
        let quiet_rms = rms(&quiet);
        assert!(
            (quiet_rms - 0.2).abs() < 0.03,
            "quiet RMS after normalisation: {quiet_rms}"
        );
        assert!(norm.gain() > 2.0);

        let mut loud = sine_samples(440.0, 1.2, 4096, DSP_SAMPLE_RATE);
        let mut norm = Normalizer::with_params(0.2, 0.8, 0.0, 1.0);
        norm.process(&mut loud);
        let peak = loud.iter().map(|s| s.abs()).fold(0.0_f64, f64::max);
        assert!(peak <= 0.8 + 1e-9, "peak {peak} must stay under ceiling");
        let loud_rms = rms(&loud);
        assert!(loud_rms <= 0.6, "loud block was not tamed: {loud_rms}");
    }

    #[test]
    fn speed_resampler_scales_buffer_length_and_interpolates() {
        // 100 stereo frames of ramp.
        let mut ramp = Vec::new();
        for i in 0..100u32 {
            let v = f64::from(i);
            ramp.push(v);
            ramp.push(v);
        }
        let mut fast = SpeedResampler::new(2.0);
        let mut fast_buf = ramp.clone();
        fast.process(&mut fast_buf);
        // 100 input frames at 2x speed -> about 50 output frames.
        let fast_frames = fast_buf.len() / 2;
        assert!(
            (49..=50).contains(&fast_frames),
            "2x speed frames: {fast_frames}"
        );
        assert!((fast_buf[0] - 0.0).abs() < 1e-9);
        assert!((fast_buf[2] - 2.0).abs() < 1e-9);

        let mut slow = SpeedResampler::new(0.5);
        let mut slow_buf = ramp.clone();
        slow.process(&mut slow_buf);
        let slow_frames = slow_buf.len() / 2;
        assert!(
            (197..=200).contains(&slow_frames),
            "0.5x speed frames: {slow_frames}"
        );
        // Linear interpolation halfway between frame 0 and 1.
        assert!((slow_buf[2] - 0.5).abs() < 1e-9);

        // Chunked processing must stay streamable across blocks.
        let mut chunked = SpeedResampler::new(2.0);
        let mut total = 0usize;
        for chunk in ramp.chunks(20) {
            let mut block = chunk.to_vec();
            chunked.process(&mut block);
            total += block.len() / 2;
        }
        assert!(total >= 48, "chunked 2x frames: {total}");
    }

    #[test]
    fn dsp_chain_applies_eq_speed_and_normalisation_from_settings() {
        let settings = AudioSettings {
            eq_enabled: true,
            eq_bands_db: vec![0.0, 0.0, 0.0, 3.0, 0.0, 0.0],
            normalize_volume: true,
            gapless: true,
            playback_speed: 2.0,
        }
        .validated();
        assert_eq!(settings.eq_bands_db.len(), 6);
        let mut chain = DspChain::new(settings.clone(), DSP_SAMPLE_RATE);
        let mut samples = sine_samples(1000.0, 0.1, 8192, DSP_SAMPLE_RATE);
        chain.process(&mut samples);
        let frames = samples.len() / 2;
        assert!(
            (4000..=4120).contains(&frames),
            "expected ~4096 output frames at 2x, got {frames}"
        );
        let peak = samples.iter().map(|s| s.abs()).fold(0.0_f64, f64::max);
        assert!(peak <= 1.0);

        // Settings validation clamps out-of-range values.
        let clamped = AudioSettings {
            eq_enabled: true,
            eq_bands_db: vec![99.0, -99.0],
            normalize_volume: false,
            gapless: false,
            playback_speed: 20.0,
        }
        .validated();
        assert_eq!(clamped.eq_bands_db.len(), 6);
        assert_eq!(clamped.eq_bands_db[0], 12.0);
        assert_eq!(clamped.eq_bands_db[1], -12.0);
        assert_eq!(clamped.eq_bands_db[2], 0.0);
        assert_eq!(clamped.playback_speed, 3.5);
    }
}
