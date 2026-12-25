//! Speech detection that cuts a live stream into utterances.
//!
//! Each 20 ms frame is judged by a small neural network (the default), or by
//! its loudness against an adaptive noise floor. Speech starts after a few
//! speech frames, ends after a pause, and a long monologue is split at
//! `max_segment_ms` so transcripts keep flowing.

use crate::audio::{rms, FRAME_SAMPLES, SAMPLE_RATE};
pub use crate::config::SpeechDetector;
use std::collections::VecDeque;

#[derive(Debug, Clone)]
pub struct VadConfig {
    pub detector: SpeechDetector,
    /// AI detector: how sure it must be (0..1) that speech began. Speech
    /// goes on until it falls below `HOLD` of that.
    pub speech_score: f32,
    pub start_frames: usize,
    pub end_silence_ms: u32,
    pub max_segment_ms: u32,
    pub min_speech_ms: u32,
    pub preroll_ms: u32,
    /// Speech must be this many times louder than the noise floor.
    pub threshold_ratio: f32,
    /// ...and at least this loud in absolute terms.
    pub min_rms: f32,
}

impl Default for VadConfig {
    fn default() -> Self {
        VadConfig {
            detector: SpeechDetector::Ai,
            speech_score: 0.7,
            start_frames: 4,
            end_silence_ms: 700,
            max_segment_ms: 15_000,
            min_speech_ms: 350,
            preroll_ms: 300,
            threshold_ratio: 2.6,
            min_rms: 180.0,
        }
    }
}

impl VadConfig {
    /// Builds a config from the user's `[audio]` settings. Higher
    /// sensitivity lowers every threshold.
    pub fn from_settings(detector: SpeechDetector, silence_ms: u32, max_segment_secs: u32, min_speech_ms: u32, sensitivity: f32) -> Self {
        let s = sensitivity.clamp(0.25, 4.0);
        VadConfig {
            detector,
            speech_score: (0.7 / s).clamp(0.25, 0.95),
            end_silence_ms: silence_ms.clamp(200, 5000),
            max_segment_ms: max_segment_secs.clamp(3, 60) * 1000,
            min_speech_ms: min_speech_ms.clamp(100, 5000),
            threshold_ratio: (2.6 / s).max(1.2),
            min_rms: (180.0 / s).max(30.0),
            ..VadConfig::default()
        }
    }
}

/// A finished utterance. Times are milliseconds since the stream started.
#[derive(Debug, Clone, PartialEq)]
pub struct Segment {
    pub samples: Vec<i16>,
    pub start_ms: u64,
    pub end_ms: u64,
}

/// The neural network, fed the 16 ms pieces it works in.
struct SpeechModel {
    net: Box<earshot::Detector>,
    waiting: Vec<i16>,
}

const MODEL_SAMPLES: usize = 256;
/// Quiet word endings score lower than word starts.
const HOLD: f32 = 0.7;
/// How much louder than the room a sentence must begin.
const STANDS_OUT: f32 = 1.15;

impl SpeechModel {
    fn new() -> Self {
        SpeechModel { net: earshot::Detector::default_boxed(), waiting: Vec::with_capacity(MODEL_SAMPLES + FRAME_SAMPLES) }
    }

    /// The highest score among the pieces this frame completes. A 20 ms
    /// frame always completes at least one.
    fn score(&mut self, frame: &[i16]) -> f32 {
        self.waiting.extend_from_slice(frame);
        let mut best = 0.0f32;
        let (pieces, _) = self.waiting.as_chunks::<MODEL_SAMPLES>();
        for piece in pieces {
            best = best.max(self.net.predict(&piece[..]).as_f32());
        }
        let whole = pieces.len() * MODEL_SAMPLES;
        self.waiting.drain(..whole);
        best
    }
}

impl std::fmt::Debug for SpeechModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SpeechModel")
    }
}

#[derive(Debug)]
pub struct Segmenter {
    cfg: VadConfig,
    /// None: the loudness detector.
    model: Option<SpeechModel>,
    noise_floor: f32,
    frames_seen: u64,
    in_speech: bool,
    speech_run: usize,
    silence_frames: usize,
    speech_frames: usize,
    buffer: Vec<i16>,
    buffer_start_frame: u64,
    preroll: VecDeque<i16>,
    pending: Vec<i16>,
}

const FRAME_MS: u32 = 20;

impl Segmenter {
    pub fn new(cfg: VadConfig) -> Self {
        let model = (cfg.detector == SpeechDetector::Ai).then(SpeechModel::new);
        Segmenter {
            cfg,
            model,
            noise_floor: 0.0,
            frames_seen: 0,
            in_speech: false,
            speech_run: 0,
            silence_frames: 0,
            speech_frames: 0,
            buffer: Vec::new(),
            buffer_start_frame: 0,
            preroll: VecDeque::new(),
            pending: Vec::new(),
        }
    }

    pub fn noise_floor(&self) -> f32 {
        self.noise_floor
    }

    fn threshold(&self) -> f32 {
        (self.noise_floor * self.cfg.threshold_ratio).max(self.cfg.min_rms)
    }

    /// Feeds raw samples of any length; returns every utterance they finish.
    pub fn push(&mut self, samples: &[i16]) -> Vec<Segment> {
        self.pending.extend_from_slice(samples);
        let mut out = Vec::new();
        let mut offset = 0;
        while self.pending.len() - offset >= FRAME_SAMPLES {
            let frame: Vec<i16> = self.pending[offset..offset + FRAME_SAMPLES].to_vec();
            offset += FRAME_SAMPLES;
            if let Some(seg) = self.push_frame(&frame) {
                out.push(seg);
            }
        }
        self.pending.drain(..offset);
        out
    }

    /// Ends the stream, returning speech still in progress.
    pub fn flush(&mut self) -> Option<Segment> {
        if self.in_speech {
            self.finish_segment()
        } else {
            None
        }
    }

    fn push_frame(&mut self, frame: &[i16]) -> Option<Segment> {
        let level = rms(frame);
        let frame_index = self.frames_seen;
        self.frames_seen += 1;

        // Learn the room's noise level from the first frames.
        if frame_index < 10 && !self.in_speech {
            self.noise_floor = if frame_index == 0 { level } else { self.noise_floor * 0.7 + level * 0.3 };
        }

        let speech = match &mut self.model {
            // Steady loud noise can fool the network now and then, so a
            // sentence must also stand out a little from the room to begin.
            Some(m) => {
                let score = m.score(frame);
                if self.in_speech {
                    score >= self.cfg.speech_score * HOLD
                } else {
                    score >= self.cfg.speech_score && level > self.noise_floor * STANDS_OUT
                }
            }
            None => level > self.threshold(),
        };
        if !self.in_speech {
            // Adapt to quiet, but slowly to louder background noise.
            if !speech {
                let rate = if level < self.noise_floor { 0.2 } else { 0.03 };
                self.noise_floor = self.noise_floor * (1.0 - rate) + level * rate;
            }
            self.remember_preroll(frame);
            if speech {
                self.speech_run += 1;
                if self.speech_run >= self.cfg.start_frames {
                    self.start_segment(frame_index);
                }
            } else {
                self.speech_run = 0;
            }
            return None;
        }

        self.buffer.extend_from_slice(frame);
        if speech {
            self.silence_frames = 0;
            self.speech_frames += 1;
        } else {
            self.silence_frames += 1;
        }

        let silence_ms = self.silence_frames as u32 * FRAME_MS;
        let length_ms = (self.buffer.len() as u64 * 1000 / SAMPLE_RATE as u64) as u32;
        if silence_ms >= self.cfg.end_silence_ms {
            return self.finish_segment();
        }
        if length_ms >= self.cfg.max_segment_ms {
            let seg = self.finish_segment();
            // Keep listening: the speaker hasn't stopped.
            self.in_speech = true;
            self.buffer_start_frame = self.frames_seen;
            return seg;
        }
        None
    }

    fn remember_preroll(&mut self, frame: &[i16]) {
        let max = (SAMPLE_RATE as usize * self.cfg.preroll_ms as usize) / 1000;
        self.preroll.extend(frame.iter().copied());
        while self.preroll.len() > max {
            self.preroll.pop_front();
        }
    }

    fn start_segment(&mut self, frame_index: u64) {
        self.in_speech = true;
        self.speech_frames = self.speech_run;
        self.silence_frames = 0;
        self.speech_run = 0;
        self.buffer = self.preroll.drain(..).collect();
        let preroll_frames = (self.buffer.len() / FRAME_SAMPLES) as u64;
        self.buffer_start_frame = (frame_index + 1).saturating_sub(preroll_frames);
    }

    fn finish_segment(&mut self) -> Option<Segment> {
        self.in_speech = false;
        self.speech_run = 0;
        let speech_ms = self.speech_frames as u32 * FRAME_MS;
        self.speech_frames = 0;
        self.silence_frames = 0;
        let samples = std::mem::take(&mut self.buffer);
        if speech_ms < self.cfg.min_speech_ms || samples.is_empty() {
            return None;
        }
        let start_ms = self.buffer_start_frame * FRAME_MS as u64;
        let end_ms = start_ms + (samples.len() as u64 * 1000 / SAMPLE_RATE as u64);
        Some(Segment { samples, start_ms, end_ms })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loudness() -> VadConfig {
        VadConfig { detector: SpeechDetector::Loudness, ..VadConfig::default() }
    }

    fn tone(ms: usize, amplitude: f32) -> Vec<i16> {
        let n = SAMPLE_RATE as usize * ms / 1000;
        (0..n)
            .map(|i| ((i as f32 * 2.0 * std::f32::consts::PI * 220.0 / SAMPLE_RATE as f32).sin() * amplitude) as i16)
            .collect()
    }

    fn noise(ms: usize, amplitude: i16) -> Vec<i16> {
        let n = SAMPLE_RATE as usize * ms / 1000;
        let mut x: u32 = 12345;
        (0..n)
            .map(|_| {
                x = x.wrapping_mul(1_103_515_245).wrapping_add(12345);
                (x >> 16) as i16 % amplitude.max(1)
            })
            .collect()
    }

    #[test]
    fn detects_one_utterance_between_silences() {
        let mut seg = Segmenter::new(loudness());
        let mut audio = noise(1000, 40);
        audio.extend(tone(1200, 6000.0));
        audio.extend(noise(1000, 40));
        let out = seg.push(&audio);
        assert_eq!(out.len(), 1, "one utterance");
        let s = &out[0];
        // Starts near 1 s (minus pre-roll) and lasts about the tone plus the pause.
        assert!(s.start_ms >= 600 && s.start_ms <= 1100, "start {}", s.start_ms);
        let len = s.end_ms - s.start_ms;
        assert!((1200..=2400).contains(&len), "length {len}");
    }

    #[test]
    fn ignores_short_clicks() {
        let mut seg = Segmenter::new(loudness());
        let mut audio = noise(800, 40);
        audio.extend(tone(120, 8000.0));
        audio.extend(noise(1500, 40));
        assert!(seg.push(&audio).is_empty());
    }

    #[test]
    fn splits_long_monologues() {
        let cfg = VadConfig { max_segment_ms: 3000, ..loudness() };
        let mut seg = Segmenter::new(cfg);
        let mut audio = noise(500, 40);
        audio.extend(tone(7500, 6000.0));
        let mut out = seg.push(&audio);
        out.extend(seg.flush());
        assert!(out.len() >= 3, "got {} segments", out.len());
        for pair in out.windows(2) {
            assert!(pair[1].start_ms >= pair[0].start_ms);
        }
    }

    #[test]
    fn handles_arbitrary_chunk_sizes() {
        let mut audio = noise(800, 40);
        audio.extend(tone(1000, 6000.0));
        audio.extend(noise(1000, 40));
        let mut whole = Segmenter::new(loudness());
        let expected = whole.push(&audio);
        let mut chunked = Segmenter::new(loudness());
        let mut got = Vec::new();
        for chunk in audio.chunks(777) {
            got.extend(chunked.push(chunk));
        }
        assert_eq!(got, expected);
    }

    #[test]
    fn sensitivity_lowers_thresholds() {
        let quiet = VadConfig::from_settings(SpeechDetector::Loudness, 700, 15, 350, 2.0);
        let normal = VadConfig::from_settings(SpeechDetector::Loudness, 700, 15, 350, 1.0);
        assert!(quiet.min_rms < normal.min_rms);
        assert!(quiet.threshold_ratio < normal.threshold_ratio);
        assert!(quiet.speech_score < normal.speech_score);
    }

    /// A buzz through moving vowel resonances, in syllables: close enough to
    /// a voice for the model.
    fn voice(ms: usize) -> Vec<i16> {
        let rate = SAMPLE_RATE as f32;
        let vowels = [[700.0, 1200.0, 2600.0], [300.0, 2200.0, 3000.0], [500.0, 900.0, 2400.0], [450.0, 1800.0, 2500.0]];
        let (mut state, mut phase) = ([[0.0f32; 2]; 3], 0.0f32);
        (0..SAMPLE_RATE as usize * ms / 1000)
            .map(|i| {
                let t = i as f32 / rate;
                let syllable = t / 0.22;
                let (a, b) = (vowels[syllable as usize % 4], vowels[(syllable as usize + 1) % 4]);
                let mix = syllable.fract();
                phase += (120.0 + 18.0 * (t * 4.0).sin()) / rate;
                let mut x = 0.0;
                if phase >= 1.0 {
                    phase -= 1.0;
                    x = 1.0;
                }
                let mut y = 0.0;
                for (k, s) in state.iter_mut().enumerate() {
                    let f = a[k] + (b[k] - a[k]) * mix;
                    let r = (-std::f32::consts::PI * 90.0 / rate).exp();
                    let out = x + 2.0 * r * (2.0 * std::f32::consts::PI * f / rate).cos() * s[0] - r * r * s[1];
                    s[1] = s[0];
                    s[0] = out;
                    y += out / (k + 1) as f32;
                }
                (y * 2500.0 * (0.35 + 0.65 * (std::f32::consts::PI * mix).sin())) as i16
            })
            .collect()
    }

    #[test]
    fn ai_ignores_hum_and_noise_that_loudness_takes_for_speech() {
        let mut audio = noise(1000, 40);
        audio.extend(tone(3000, 5000.0));
        audio.extend(noise(3000, 6000));
        audio.extend(noise(1500, 40));
        assert!(!Segmenter::new(loudness()).push(&audio).is_empty());
        let mut ai = Segmenter::new(VadConfig::default());
        let mut out = ai.push(&audio);
        out.extend(ai.flush());
        assert!(out.is_empty(), "{:?}", out.iter().map(|s| (s.start_ms, s.end_ms)).collect::<Vec<_>>());
    }

    #[test]
    fn ai_finds_a_voice_in_any_chunk_size() {
        let mut audio = noise(1000, 40);
        audio.extend(voice(2000));
        audio.extend(noise(1500, 40));
        let mut whole = Segmenter::new(VadConfig::default());
        let expected = whole.push(&audio);
        assert_eq!(expected.len(), 1);
        assert!((600..=1200).contains(&expected[0].start_ms), "start {}", expected[0].start_ms);
        assert!(expected[0].end_ms >= 3000, "end {}", expected[0].end_ms);
        let mut chunked = Segmenter::new(VadConfig::default());
        let got: Vec<Segment> = audio.chunks(777).flat_map(|c| chunked.push(c)).collect();
        assert_eq!(got, expected);
    }
}
