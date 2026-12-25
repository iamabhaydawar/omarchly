//! Live audio capture through PipeWire's PulseAudio layer (`parec`) or
//! `pw-record`, cut into utterances by the speech detector.
//!
//! The microphone is "You"; the default sink's monitor (everything the
//! speakers play: the call) is "Them".

use omarchly_core::audio::{bytes_to_i16, rms, SAMPLE_RATE};
use omarchly_core::config::{AudioBackend, AudioConfig};
use omarchly_core::transcript::Speaker;
use omarchly_core::vad::{Segment, Segmenter, VadConfig};
use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc::UnboundedSender;

#[derive(Debug)]
pub enum CaptureMsg {
    /// `epoch` is the one given to `start`: the session it was said in.
    Segment { epoch: u64, speaker: Speaker, segment: Segment },
    /// A source stopped by itself (device gone, program missing, ...).
    Failed { speaker: Speaker, error: String },
}

/// One running source. Dropping it stops the recorder.
pub struct Source {
    child: Arc<Mutex<Option<Child>>>,
    stopped: Arc<AtomicBool>,
    /// Latest loudness (RMS) for the level meter, as f32 bits.
    pub level: Arc<AtomicU32>,
}

impl Source {
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        if let Some(mut child) = self.child.lock().unwrap().take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Relaxed))
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        self.stop();
    }
}

fn is_system_device(device: &str) -> bool {
    device.contains("MONITOR") || device.ends_with(".monitor")
}

pub fn recorder_command(backend: AudioBackend, device: &str) -> Command {
    match backend {
        AudioBackend::Parec => {
            let mut c = Command::new("parec");
            c.args([
                format!("--device={device}"),
                "--format=s16le".into(),
                format!("--rate={SAMPLE_RATE}"),
                "--channels=1".into(),
                "--raw".into(),
                "--latency-msec=60".into(),
                "--client-name=Omarchly".into(),
            ]);
            c
        }
        AudioBackend::PwRecord => {
            let mut c = Command::new("pw-record");
            c.args(["--rate", &SAMPLE_RATE.to_string(), "--channels", "1", "--format", "s16", "--latency", "60ms"]);
            if is_system_device(device) {
                // Record what the default output plays.
                c.args(["-P", "{ stream.capture.sink=true }"]);
            } else if !device.starts_with('@') {
                c.args(["--target", device]);
            }
            c.arg("-");
            c
        }
    }
}

fn spawn_recorder(backend: AudioBackend, device: &str) -> std::io::Result<(Child, AudioBackend)> {
    let try_spawn = |b: AudioBackend| {
        recorder_command(b, device).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map(|c| (c, b))
    };
    match try_spawn(backend) {
        Ok(v) => Ok(v),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let other = match backend {
                AudioBackend::Parec => AudioBackend::PwRecord,
                AudioBackend::PwRecord => AudioBackend::Parec,
            };
            try_spawn(other)
        }
        Err(e) => Err(e),
    }
}

/// Starts recording one source on its own thread. `base_ms` is the session
/// time when recording starts, so segment times line up with the session.
pub fn start(cfg: &AudioConfig, speaker: Speaker, base_ms: u64, epoch: u64, tx: UnboundedSender<CaptureMsg>) -> Result<Source, String> {
    let device = match speaker {
        Speaker::You => cfg.mic_device.clone(),
        Speaker::Them => cfg.system_device.clone(),
    };
    let (mut child, used) = spawn_recorder(cfg.backend, &device)
        .map_err(|e| format!("can't start the audio recorder (install libpulse or pipewire): {e}"))?;
    let mut stdout = child.stdout.take().ok_or("recorder has no output")?;
    let mut stderr = child.stderr.take();
    let child = Arc::new(Mutex::new(Some(child)));
    let stopped = Arc::new(AtomicBool::new(false));
    let level = Arc::new(AtomicU32::new(0));
    let vad = VadConfig::from_settings(cfg.detector, cfg.silence_ms, cfg.max_segment_secs, cfg.min_speech_ms, cfg.sensitivity);

    let (stopped2, level2) = (stopped.clone(), level.clone());
    std::thread::Builder::new()
        .name(format!("capture-{}", speaker.label()))
        .spawn(move || {
            let mut seg = Segmenter::new(vad);
            let mut buf = vec![0u8; 3200]; // 100 ms
            let mut carry: Vec<u8> = Vec::new();
            loop {
                match stdout.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        carry.extend_from_slice(&buf[..n]);
                        let even = carry.len() & !1;
                        let samples = bytes_to_i16(&carry[..even]);
                        carry.drain(..even);
                        level2.store(rms(&samples).to_bits(), Ordering::Relaxed);
                        for mut s in seg.push(&samples) {
                            s.start_ms += base_ms;
                            s.end_ms += base_ms;
                            if tx.send(CaptureMsg::Segment { epoch, speaker, segment: s }).is_err() {
                                return;
                            }
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            }
            if let Some(mut s) = seg.flush() {
                s.start_ms += base_ms;
                s.end_ms += base_ms;
                let _ = tx.send(CaptureMsg::Segment { epoch, speaker, segment: s });
            }
            if !stopped2.load(Ordering::SeqCst) {
                let mut detail = String::new();
                if let Some(e) = stderr.as_mut() {
                    let _ = e.read_to_string(&mut detail);
                }
                let name = match used {
                    AudioBackend::Parec => "parec",
                    AudioBackend::PwRecord => "pw-record",
                };
                let detail = detail.lines().last().unwrap_or("").trim().to_string();
                let error = if detail.is_empty() {
                    format!("{name} stopped recording {device}")
                } else {
                    format!("{name} stopped recording {device}: {detail}")
                };
                let _ = tx.send(CaptureMsg::Failed { speaker, error });
            }
        })
        .map_err(|e| e.to_string())?;

    Ok(Source { child, stopped, level })
}
