//! 音声バッファ、RMS、リサンプリング、WAV エンコード。
//!
//! 移植元: scratch-gui `src/lib/audio/audio-util.js`（Scratch Foundation / TurboWarp contributors,
//! GPL-3.0）。数値・丸め・ヘッダは wav-encoder 1.3.0 の `encodeSync` と同一。

/// scratch-gui の `SOUND_BYTE_LIMIT`（10MB）。
pub const SOUND_BYTE_LIMIT: usize = 10 * 1000 * 1000;

/// ダウンサンプリング先のサンプルレート（scratch-gui は常に 22050）。
pub const DOWNSAMPLE_RATE: u32 = 22050;

/// モノラルの PCM バッファ。
#[derive(Clone, Debug, PartialEq)]
pub struct AudioBuffer {
    pub samples: Vec<f32>,
    pub sample_rate: u32,
}

impl AudioBuffer {
    pub fn new(samples: Vec<f32>, sample_rate: u32) -> Self {
        Self { samples, sample_rate }
    }

    pub fn duration(&self) -> f64 {
        if self.sample_rate == 0 {
            0.0
        } else {
            self.samples.len() as f64 / self.sample_rate as f64
        }
    }

    /// `computeChunkedRMS`。1024 サンプルごとの RMS を scratch-gui と同じ式で返す。
    pub fn chunk_levels(&self, chunk_size: usize) -> Vec<f32> {
        let mut out = Vec::with_capacity(self.samples.len().div_ceil(chunk_size.max(1)));
        let mut i = 0;
        while i < self.samples.len() {
            let end = (i + chunk_size).min(self.samples.len());
            out.push(rms(&self.samples, i, end, 0.55));
            i += chunk_size;
        }
        out
    }

    /// scratch-gui の `resampleBufferToRate` 相当。
    ///
    /// OfflineAudioContext のレンダリングは線形補間で近似する（ブラウザの実装は
    /// 帯域制限付きリサンプラで、サンプル単位では一致しない）。
    pub fn resample_to(&self, new_rate: u32) -> Self {
        if new_rate == 0 {
            return Self::new(Vec::new(), new_rate);
        }
        let ratio = new_rate as f64 / self.sample_rate as f64;
        let new_len = (ratio * self.samples.len() as f64) as u32 as usize;
        let step = if ratio > 0.0 { 1.0 / ratio } else { 0.0 };
        let mut samples = Vec::with_capacity(new_len);
        for n in 0..new_len {
            let pos = n as f64 * step;
            let i = pos.floor() as isize;
            let frac = pos - i as f64;
            let a = self.sample_at(i);
            let b = self.sample_at(i + 1);
            samples.push((a + (b - a) * frac) as f32);
        }
        Self::new(samples, new_rate)
    }

    fn sample_at(&self, index: isize) -> f64 {
        if index < 0 || index as usize >= self.samples.len() {
            0.0
        } else {
            self.samples[index as usize] as f64
        }
    }

    /// `downsampleIfNeeded`。5,000,000 サンプル（16bit で 10MB）以上なら 22050Hz へ。
    pub fn downsample_if_needed(self) -> Self {
        if self.samples.len() * 2 < SOUND_BYTE_LIMIT {
            return self;
        }
        self.resample_to(DOWNSAMPLE_RATE)
    }

    /// `dropEveryOtherSample`（OfflineAudioContext が使えない環境のフォールバック）。
    pub fn drop_every_other_sample(&self) -> Self {
        let new_len = self.samples.len() / 2;
        let mut samples = Vec::with_capacity(new_len);
        for i in 0..new_len {
            samples.push(self.samples[i * 2]);
        }
        Self::new(samples, self.sample_rate / 2)
    }

    /// wav-encoder 1.3.0 の 16bit PCM モノラル WAV と完全に同じバイト列を返す。
    pub fn encode_wav(&self) -> Vec<u8> {
        let data_len = self.samples.len() * 2;
        let mut out = Vec::with_capacity(44 + data_len);
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&((36 + data_len) as u32).to_le_bytes());
        out.extend_from_slice(b"WAVE");
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes()); // PCM
        out.extend_from_slice(&1u16.to_le_bytes()); // mono
        out.extend_from_slice(&self.sample_rate.to_le_bytes());
        out.extend_from_slice(&(self.sample_rate * 2).to_le_bytes()); // byte rate
        out.extend_from_slice(&2u16.to_le_bytes()); // block align
        out.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
        out.extend_from_slice(b"data");
        out.extend_from_slice(&(data_len as u32).to_le_bytes());
        for &sample in &self.samples {
            out.extend_from_slice(&encode_pcm16(sample).to_le_bytes());
        }
        out
    }

    /// アセットのバイト数（WAV 全体）。Info 行の表示に使う。
    pub fn wav_byte_len(&self) -> usize {
        44 + self.samples.len() * 2
    }
}

/// `_computeRMS`。`length == 0` なら 0。
fn rms(samples: &[f32], start: usize, end: usize, scaling: f64) -> f32 {
    let length = end.saturating_sub(start);
    if length == 0 {
        return 0.0;
    }
    let mut sum = 0.0f64;
    for &sample in &samples[start..end] {
        let sample = sample as f64;
        sum += sample * sample;
    }
    let rms = (sum / length as f64).sqrt();
    let val = rms / scaling;
    val.sqrt() as f32
}

/// JavaScript の `Math.round`（.5 は +∞ 方向）。
fn js_round(value: f64) -> f64 {
    (value + 0.5).floor()
}

/// wav-encoder の `pcm16` と同じ変換。
fn encode_pcm16(sample: f32) -> i16 {
    let value = (sample as f64).clamp(-1.0, 1.0);
    let value = if value < 0.0 { value * 32768.0 } else { value * 32767.0 };
    js_round(value) as i16
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: &[f32], b: &[f32]) {
        assert_eq!(a.len(), b.len());
        for (i, (x, y)) in a.iter().zip(b.iter()).enumerate() {
            assert!((x - y).abs() < 1e-6, "index {i}: {x} != {y}");
        }
    }

    #[test]
    fn rms_matches_scratch_gui_formula() {
        // RMS of [0.1, -0.1] = 0.1; sqrt(0.1 / 0.55) = 0.4264...
        assert!((rms(&[0.1, -0.1], 0, 2, 0.55) - (0.1f64 / 0.55).sqrt() as f32).abs() < 1e-6);
        assert_eq!(rms(&[1.0], 0, 0, 0.55), 0.0);
    }

    #[test]
    fn chunk_levels_use_1024_sample_chunks() {
        let samples = vec![0.5f32; 2049];
        let levels = AudioBuffer::new(samples, 44100).chunk_levels(1024);
        assert_eq!(levels.len(), 3);
        let expected = (0.5f64 / 0.55).sqrt() as f32;
        assert!((levels[0] - expected).abs() < 1e-6);
        // 最後のチャンクは 1 サンプルだけでも同じ RMS
        assert!((levels[2] - expected).abs() < 1e-6);
    }

    #[test]
    fn wav_header_and_samples_match_wav_encoder() {
        let wav = AudioBuffer::new(vec![0.0, 1.0, -1.0, 0.5, -0.5], 44100).encode_wav();
        assert_eq!(wav.len(), 44 + 10);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(u32::from_le_bytes(wav[4..8].try_into().unwrap()), 46);
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[12..16], b"fmt ");
        assert_eq!(u32::from_le_bytes(wav[16..20].try_into().unwrap()), 16);
        assert_eq!(u16::from_le_bytes(wav[20..22].try_into().unwrap()), 1);
        assert_eq!(u16::from_le_bytes(wav[22..24].try_into().unwrap()), 1);
        assert_eq!(u32::from_le_bytes(wav[24..28].try_into().unwrap()), 44100);
        assert_eq!(u32::from_le_bytes(wav[28..32].try_into().unwrap()), 88200);
        assert_eq!(u16::from_le_bytes(wav[32..34].try_into().unwrap()), 2);
        assert_eq!(u16::from_le_bytes(wav[34..36].try_into().unwrap()), 16);
        assert_eq!(&wav[36..40], b"data");
        assert_eq!(u32::from_le_bytes(wav[40..44].try_into().unwrap()), 10);
        let expected: [i16; 5] = [0, 32767, -32768, 16384, -16384];
        for (i, &value) in expected.iter().enumerate() {
            let offset = 44 + i * 2;
            assert_eq!(i16::from_le_bytes(wav[offset..offset + 2].try_into().unwrap()), value);
        }
    }

    #[test]
    fn pcm16_rounds_half_up_like_javascript() {
        assert_eq!(encode_pcm16(-0.5), -16384);
        // -16383.5 -> Math.round -> -16383 (toward +inf)
        let v = -16383.5f32 / 32768.0;
        assert_eq!(encode_pcm16(v), -16383);
    }

    #[test]
    fn downsample_threshold_is_ten_megabytes() {
        let small = AudioBuffer::new(vec![0.0; 4_999_999], 44100);
        assert_eq!(small.clone().downsample_if_needed(), small);
        let big = AudioBuffer::new(vec![0.0; 5_000_000], 44100);
        let down = big.downsample_if_needed();
        assert_eq!(down.sample_rate, 22050);
        assert_eq!(down.samples.len(), 2_500_000);
    }

    #[test]
    fn drop_every_other_sample() {
        let buffer = AudioBuffer::new(vec![0.0, 1.0, 2.0, 3.0, 4.0], 44100);
        let dropped = buffer.drop_every_other_sample();
        assert_eq!(dropped.samples, vec![0.0, 2.0]);
        assert_eq!(dropped.sample_rate, 22050);
    }

    #[test]
    fn resample_half_rate_uses_linear_interpolation() {
        let buffer = AudioBuffer::new(vec![0.0, 0.5, 1.0, 0.25], 44100);
        let half = buffer.resample_to(22050);
        assert_eq!(half.samples.len(), 2);
        approx(&half.samples, &[0.0, 1.0]);
    }

    #[test]
    fn resample_upsample_linearly() {
        let buffer = AudioBuffer::new(vec![0.0, 1.0], 22050);
        let up = buffer.resample_to(44100);
        assert_eq!(up.samples.len(), 4);
        approx(&up.samples, &[0.0, 0.5, 1.0, 0.5]);
    }
}
