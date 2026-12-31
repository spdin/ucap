//! Streaming conversion of microphone audio to TinyASR's sample rate.

/// Windowed-sinc resampler. Filters out what the lower rate cannot carry.
pub struct Resampler {
    step: f64, // input samples per output sample
    cut: f64,  // cutoff, as a fraction of the input's Nyquist frequency
    half: usize,
    buf: Vec<f32>,
    pos: f64,
}

impl Resampler {
    pub fn new(from: u32, to: u32) -> Resampler {
        let step = from as f64 / to as f64;
        let cut = (1.0 / step).min(1.0) * 0.92;
        let half = (16.0 / cut).ceil() as usize;
        Resampler { step, cut, half, buf: vec![0.0; half], pos: half as f64 }
    }

    pub fn push(&mut self, x: &[f32]) -> Vec<f32> {
        if self.step == 1.0 {
            return x.to_vec();
        }
        self.buf.extend_from_slice(x);
        let mut out = Vec::with_capacity((x.len() as f64 / self.step) as usize + 1);
        while self.pos as usize + self.half < self.buf.len() {
            let center = self.pos as usize;
            let sum: f64 = (center + 1 - self.half..=center + self.half).map(|i| self.buf[i] as f64 * self.kernel(i as f64 - self.pos)).sum();
            out.push(sum as f32);
            self.pos += self.step;
        }
        let used = (self.pos as usize + 1).saturating_sub(self.half).min(self.buf.len());
        self.buf.drain(..used);
        self.pos -= used as f64;
        out
    }

    fn kernel(&self, t: f64) -> f64 {
        use std::f64::consts::PI;
        let x = PI * t * self.cut;
        let sinc = if x.abs() < 1e-9 { 1.0 } else { x.sin() / x };
        let window = 0.5 + 0.5 * (PI * t / self.half as f64).cos();
        self.cut * sinc * window
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rms_of_tone(from: u32, hz: f32) -> (usize, f32) {
        let tone: Vec<f32> = (0..from).map(|i| (i as f32 * hz * std::f32::consts::TAU / from as f32).sin()).collect();
        let mut r = Resampler::new(from, 16000);
        // uneven blocks, as sound drivers deliver them
        let out: Vec<f32> = tone.chunks(441).flat_map(|c| r.push(c)).collect();
        let mid = &out[1000..out.len() - 1000];
        (out.len(), (mid.iter().map(|s| s * s).sum::<f32>() / mid.len() as f32).sqrt())
    }

    #[test]
    fn speech_passes_and_high_tones_do_not_alias() {
        for from in [44100, 48000, 96000, 8000] {
            let (n, rms) = rms_of_tone(from, 1000.0);
            assert!((15900..=16000).contains(&n), "{from}: {n} samples");
            assert!((rms - 0.7071).abs() < 0.01, "{from}: {rms}");
        }
        let (_, rms) = rms_of_tone(48000, 12000.0);
        assert!(rms < 0.01, "alias: {rms}");
    }
}
