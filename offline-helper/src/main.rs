// SPDX-License-Identifier: GPL-3.0-or-later
//! Offline speech to text for Omarchly, with tinyasr.
//!
//!   omarchly-offline [--models DIR] [--port N] [--with-parent]
//!
//! Answers on this computer only, the way whisper.cpp's server does:
//! `POST /inference` with a form of `file` (16-bit WAV, 16 kHz, mono) and
//! `language` gives `{"text": "..."}`. It prints its address once it's ready.
//! With `--with-parent` it ends when its standard input closes, so it never
//! outlives the program that started it.
//!
//! The models folder holds `silero_vad.onnx` and one or more tinyasr models,
//! named after their languages: `en-ru-uk.tzf`.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tinyasr::{Files, Models, Transcription, DEFAULT_BEAM, SAMPLE_RATE};

/// More than ten minutes of speech; Omarchly sends a sentence or two.
const LARGEST: usize = 24 << 20;
/// More threads don't make one sentence faster.
const THREADS: usize = 4;

/// The model in use, and the others it could switch to.
struct Speech {
    folder: PathBuf,
    loaded: Option<(PathBuf, Models)>,
}

/// The languages in a model's file name.
fn languages(model: &Path) -> Vec<String> {
    model.file_stem().and_then(|s| s.to_str()).unwrap_or("").split('-').map(str::to_lowercase).collect()
}

/// The model and language for what was asked. Nothing asked means English if
/// it's there: tinyasr has to be told, it doesn't guess.
fn choose(models: &[PathBuf], asked: &str) -> Result<(PathBuf, String), String> {
    let asked = asked.trim().to_lowercase();
    let asked = asked.split(['-', '_']).next().unwrap_or("");
    let has = |l: &str| models.iter().find(|m| languages(m).iter().any(|x| x == l)).map(|m| (m.clone(), l.to_string()));
    let found = if asked.is_empty() || asked == "auto" { has("en").or_else(|| models.first().map(|m| (m.clone(), languages(m)[0].clone()))) } else { has(asked) };
    found.ok_or_else(|| {
        let all: Vec<String> = models.iter().flat_map(|m| languages(m)).collect();
        format!("no offline model for \"{asked}\"; installed: {}", if all.is_empty() { "none".into() } else { all.join(", ") })
    })
}

impl Speech {
    fn models(&self) -> Vec<PathBuf> {
        let mut all: Vec<PathBuf> = std::fs::read_dir(&self.folder).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "tzf")).collect();
        all.sort();
        all
    }

    fn load(&mut self, model: &Path) -> Result<&Models, String> {
        if self.loaded.as_ref().is_none_or(|(p, _)| p != model) {
            self.loaded = None; // one in memory at a time
            let read = |p: &Path| std::fs::read(p).map_err(|e| format!("can't read {}: {e}", p.display()));
            let (asr, vad) = (read(model)?, read(&self.folder.join("silero_vad.onnx"))?);
            let mut m = Models::load(Files { asr: &asr, vad: &vad }).map_err(|e| format!("can't use {}: {e}", model.display()))?;
            m.set_threads(THREADS.min(std::thread::available_parallelism().map_or(1, |n| n.get())));
            self.loaded = Some((model.to_path_buf(), m));
        }
        Ok(&self.loaded.as_ref().expect("just loaded").1)
    }

    fn transcribe(&mut self, audio: &[f32], language: &str) -> Result<String, String> {
        let (model, language) = choose(&self.models(), language)?;
        let models = self.load(&model)?;
        let mut text = String::new();
        for word in Transcription::new(models, audio, &[&language], DEFAULT_BEAM).flatten() {
            if !word.join && !text.is_empty() {
                text.push(' ');
            }
            text.push_str(&word.text);
        }
        Ok(text)
    }
}

/// The samples of a 16-bit mono WAV at 16 kHz.
fn samples(wav: &[u8]) -> Result<Vec<f32>, String> {
    if wav.len() < 12 || &wav[..4] != b"RIFF" || &wav[8..12] != b"WAVE" {
        return Err("not a WAV file".into());
    }
    let (mut at, mut right_kind) = (12, false);
    while at + 8 <= wav.len() {
        let size = u32::from_le_bytes([wav[at + 4], wav[at + 5], wav[at + 6], wav[at + 7]]) as usize;
        let body = &wav[at + 8..(at + 8).saturating_add(size).min(wav.len())];
        match &wav[at..at + 4] {
            b"fmt " if body.len() >= 16 => {
                let n = |i: usize| u16::from_le_bytes([body[i], body[i + 1]]);
                let rate = u32::from_le_bytes([body[4], body[5], body[6], body[7]]);
                right_kind = (n(0), n(2), rate, n(14)) == (1, 1, SAMPLE_RATE, 16);
            }
            b"data" if right_kind => return Ok(body.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0).collect()),
            _ => {}
        }
        at = (at + 8).saturating_add(size).saturating_add(size % 2);
    }
    Err("the WAV must be 16-bit mono at 16 kHz".into())
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// One field of a multipart form.
fn field<'a>(form: &'a [u8], boundary: &str, name: &str) -> Option<&'a [u8]> {
    let (open, close) = (format!("--{boundary}\r\n"), format!("\r\n--{boundary}"));
    let mut rest = &form[find(form, open.as_bytes())? + open.len()..];
    loop {
        let head_end = find(rest, b"\r\n\r\n")?;
        let head = String::from_utf8_lossy(&rest[..head_end]).to_string();
        let body = &rest[head_end + 4..];
        let end = find(body, close.as_bytes())?;
        if head.contains(&format!(" name=\"{name}\"")) {
            return Some(&body[..end]);
        }
        rest = body[end + close.len()..].strip_prefix(b"\r\n")?;
    }
}

struct Request {
    line: String,
    boundary: String,
    from_a_page: bool,
    body: Vec<u8>,
}

fn read_request(s: &TcpStream) -> Result<Request, String> {
    let mut r = BufReader::new(s);
    let (mut line, mut boundary, mut size, mut from_a_page) = (String::new(), String::new(), 0usize, false);
    // Headers are short; this stops an endless one.
    let mut head = r.by_ref().take(64 << 10);
    head.read_line(&mut line).map_err(|e| e.to_string())?;
    loop {
        let mut h = String::new();
        if head.read_line(&mut h).map_err(|e| e.to_string())? == 0 {
            return Err("the request broke off".into());
        }
        let Some((k, v)) = h.trim_end().split_once(':') else { break };
        let v = v.trim();
        match k.to_ascii_lowercase().as_str() {
            "content-length" => size = v.parse().map_err(|_| "bad content-length")?,
            "content-type" => boundary = v.split_once("boundary=").map_or("", |b| b.1).split(';').next().unwrap_or("").trim_matches('"').to_string(),
            "origin" => from_a_page = true,
            _ => {}
        }
    }
    if size > LARGEST {
        return Err("too much audio at once".into());
    }
    let mut body = vec![0; size];
    r.read_exact(&mut body).map_err(|e| e.to_string())?;
    Ok(Request { line, boundary, from_a_page, body })
}

fn answer(speech: &mut Speech, r: &Request) -> (&'static str, serde_json::Value) {
    let refuse = |status, e: String| (status, serde_json::json!({ "error": e }));
    if r.from_a_page {
        return refuse("403 Forbidden", "not for web pages".into());
    }
    if !r.line.starts_with("POST /inference ") {
        return refuse("404 Not Found", "ask with POST /inference".into());
    }
    let language = field(&r.body, &r.boundary, "language").map(|l| String::from_utf8_lossy(l).to_string()).unwrap_or_default();
    match field(&r.body, &r.boundary, "file").ok_or("no file in the form".to_string()).and_then(samples).and_then(|audio| speech.transcribe(&audio, &language)) {
        Ok(text) => ("200 OK", serde_json::json!({ "text": text })),
        Err(e) => refuse("400 Bad Request", e),
    }
}

fn main() {
    let mut folder = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default().join(".local/share/omarchly/offline");
    let (mut port, mut with_parent) = (0u16, false);
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match (a.as_str(), args.len()) {
            ("--models", 1..) => folder = args.next().expect("counted").into(),
            ("--port", 1..) => port = args.next().and_then(|p| p.parse().ok()).unwrap_or_else(|| fail("--port needs a number")),
            ("--with-parent", _) => with_parent = true,
            _ => fail("usage: omarchly-offline [--models DIR] [--port N] [--with-parent]"),
        }
    }
    let mut speech = Speech { folder, loaded: None };
    // Loaded before it's asked, so the first sentence doesn't wait.
    let ready = choose(&speech.models(), "").and_then(|(m, _)| speech.load(&m).map(|_| ()));
    if let Err(e) = ready {
        fail(&e);
    }
    let listener = TcpListener::bind(("127.0.0.1", port)).unwrap_or_else(|e| fail(&format!("can't listen on port {port}: {e}")));
    println!("http://{}", listener.local_addr().expect("bound"));
    if with_parent {
        std::thread::spawn(|| {
            let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink());
            std::process::exit(0);
        });
    }
    for stream in listener.incoming().flatten() {
        let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
        let (status, reply) = match read_request(&stream) {
            Ok(r) => answer(&mut speech, &r),
            Err(e) => ("400 Bad Request", serde_json::json!({ "error": e })),
        };
        let reply = reply.to_string();
        let _ = write!(&stream, "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}", reply.len());
    }
}

fn fail(e: &str) -> ! {
    eprintln!("omarchly-offline: {e}");
    std::process::exit(1);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(rate: u32, bits: u16) -> Vec<u8> {
        let mut w = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
        w.extend(rate.to_le_bytes());
        w.extend([0; 6]);
        w.extend(bits.to_le_bytes());
        w.extend(b"LIST\x03\0\0\0abc\0data\x04\0\0\0\0\x40\0\xc0");
        w
    }

    #[test]
    fn only_the_right_kind_of_wav_is_read() {
        assert_eq!(samples(&wav(16_000, 16)), Ok(vec![0.5, -0.5]));
        assert!(samples(&wav(44_100, 16)).is_err());
        assert!(samples(&wav(16_000, 8)).is_err());
        for cut in 0..wav(16_000, 16).len() {
            let _ = samples(&wav(16_000, 16)[..cut]); // must not panic
        }
    }

    #[test]
    fn form_fields_are_found_by_name() {
        let form = b"--XX\r\nContent-Disposition: form-data; name=\"file\"; filename=\"audio.wav\"\r\nContent-Type: audio/wav\r\n\r\nab\r\n\r\ncd\r\n--XX\r\nContent-Disposition: form-data; name=\"language\"\r\n\r\nen\r\n--XX--\r\n";
        assert_eq!(field(form, "XX", "file"), Some(&b"ab\r\n\r\ncd"[..]));
        assert_eq!(field(form, "XX", "language"), Some(&b"en"[..]));
        assert_eq!(field(form, "XX", "name"), None);
        assert_eq!(field(b"", "XX", "file"), None);
    }

    #[test]
    fn the_model_with_the_language_is_chosen() {
        let models: Vec<PathBuf> = vec!["m/en-ru-uk.tzf".into(), "m/hi-mr-ur.tzf".into()];
        let pick = |l| choose(&models, l).map(|(m, l)| (languages(&m)[0].clone(), l));
        assert_eq!(pick(""), Ok(("en".into(), "en".into())));
        assert_eq!(pick("EN-us"), Ok(("en".into(), "en".into())));
        assert_eq!(pick("mr"), Ok(("hi".into(), "mr".into())));
        assert!(pick("fr").unwrap_err().contains("en, ru, uk, hi, mr, ur"));
        assert_eq!(choose(&models[1..], "").unwrap().1, "hi");
        assert!(choose(&[], "").is_err());
    }
}
