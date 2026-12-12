//! Energy-based speech detection that cuts a live stream into utterances.
//!
//! Each 20 ms frame is compared against an adaptive noise floor. Speech
//! starts after a few loud frames, ends after a pause, and a long monologue
//! is split at `max_segment_ms` so transcripts keep flowing.

use crate::audio::{rms, FRAME_SAMPLES, SAMPLE_RATE};
use std::collections::VecDeque;

#[derive(Debug, Clone)]
pub struct VadConfig {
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
    /// sensitivity lowers both thresholds.
    pub fn from_settings(silence_ms: u32, max_segment_secs: u32, min_speech_ms: u32, sensitivity: f32) -> Self {
        let s = sensitivity.clamp(0.25, 4.0);
        VadConfig {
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

#[derive(Debug)]
pub struct Segmenter {
    cfg: VadConfig,
    noise_floor: f32,
    frames_seen: u64,
    in_speech: bool,
    loud_run: usize,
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
        Segmenter {
            cfg,
            noise_floor: 0.0,
            frames_seen: 0,
            in_speech: false,
            loud_run: 0,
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

        let loud = level > self.threshold();
        if !self.in_speech {
            // Adapt to quiet, but slowly to louder background noise.
            if !loud {
                let rate = if level < self.noise_floor { 0.2 } else { 0.03 };
                self.noise_floor = self.noise_floor * (1.0 - rate) + level * rate;
            }
            self.remember_preroll(frame);
            if loud {
                self.loud_run += 1;
                if self.loud_run >= self.cfg.start_frames {
                    self.start_segment(frame_index);
                }
            } else {
                self.loud_run = 0;
            }
            return None;
        }

        self.buffer.extend_from_slice(frame);
        if loud {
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
        self.speech_frames = self.loud_run;
        self.silence_frames = 0;
        self.loud_run = 0;
        self.buffer = self.preroll.drain(..).collect();
        let preroll_frames = (self.buffer.len() / FRAME_SAMPLES) as u64;
        self.buffer_start_frame = (frame_index + 1).saturating_sub(preroll_frames);
    }

    fn finish_segment(&mut self) -> Option<Segment> {
        self.in_speech = false;
        self.loud_run = 0;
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
        let mut seg = Segmenter::new(VadConfig::default());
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
        let mut seg = Segmenter::new(VadConfig::default());
        let mut audio = noise(800, 40);
        audio.extend(tone(120, 8000.0));
        audio.extend(noise(1500, 40));
        assert!(seg.push(&audio).is_empty());
    }

    #[test]
    fn splits_long_monologues() {
        let cfg = VadConfig { max_segment_ms: 3000, ..VadConfig::default() };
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
        let mut whole = Segmenter::new(VadConfig::default());
        let expected = whole.push(&audio);
        let mut chunked = Segmenter::new(VadConfig::default());
        let mut got = Vec::new();
        for chunk in audio.chunks(777) {
            got.extend(chunked.push(chunk));
        }
        assert_eq!(got, expected);
    }

    #[test]
    fn sensitivity_lowers_thresholds() {
        let quiet = VadConfig::from_settings(700, 15, 350, 2.0);
        let normal = VadConfig::from_settings(700, 15, 350, 1.0);
        assert!(quiet.min_rms < normal.min_rms);
        assert!(quiet.threshold_ratio < normal.threshold_ratio);
    }
}
