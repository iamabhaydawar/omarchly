//! Speech to text for meeting audio: a Whisper API (Groq, OpenAI or any
//! OpenAI-compatible server) or a local whisper.cpp server.

use omarchly_core::config::{Secrets, SttConfig, SttProvider};
use reqwest::multipart::{Form, Part};

pub async fn transcribe(client: &reqwest::Client, cfg: &SttConfig, secrets: &Secrets, wav: Vec<u8>) -> Result<String, String> {
    let base = cfg.effective_base_url();
    match cfg.provider {
        SttProvider::Off => Err("transcription is off".into()),
        SttProvider::WhisperCpp => {
            let mut form = Form::new()
                .part("file", Part::bytes(wav).file_name("audio.wav").mime_str("audio/wav").map_err(|e| e.to_string())?)
                .text("response_format", "json")
                .text("temperature", "0.0");
            if !cfg.language.trim().is_empty() {
                form = form.text("language", cfg.language.trim().to_string());
            }
            if !cfg.vocabulary.trim().is_empty() {
                form = form.text("prompt", cfg.vocabulary.trim().to_string());
            }
            let resp = client
                .post(format!("{base}/inference"))
                .multipart(form)
                .send()
                .await
                .map_err(|e| format!("whisper.cpp server at {base} isn't reachable: {e}"))?;
            read_text(resp).await
        }
        SttProvider::Groq | SttProvider::Openai | SttProvider::OpenaiCompatible => {
            if base.is_empty() {
                return Err("[transcription] base_url is empty".into());
            }
            let key = api_key(cfg, secrets);
            if key.is_none() && cfg.provider != SttProvider::OpenaiCompatible {
                let env = cfg.effective_key_env();
                return Err(format!("No transcription key: paste one in Settings or set {env}."));
            }
            let mut form = Form::new()
                .part("file", Part::bytes(wav).file_name("audio.wav").mime_str("audio/wav").map_err(|e| e.to_string())?)
                .text("model", cfg.model.clone())
                .text("response_format", "json")
                .text("temperature", "0");
            if !cfg.language.trim().is_empty() {
                form = form.text("language", cfg.language.trim().to_string());
            }
            if !cfg.vocabulary.trim().is_empty() {
                form = form.text("prompt", cfg.vocabulary.trim().to_string());
            }
            let mut rb = client.post(format!("{base}/audio/transcriptions")).multipart(form);
            if let Some(k) = key {
                rb = rb.bearer_auth(k);
            }
            let resp = rb.send().await.map_err(|e| format!("Couldn't reach the transcription service: {e}"))?;
            read_text(resp).await
        }
    }
}

pub fn api_key(cfg: &SttConfig, secrets: &Secrets) -> Option<String> {
    let saved = secrets.stt_key(cfg.provider).trim();
    if !saved.is_empty() {
        return Some(saved.to_string());
    }
    let env = cfg.effective_key_env();
    if env.is_empty() {
        return None;
    }
    std::env::var(env).ok().map(|k| k.trim().to_string()).filter(|k| !k.is_empty())
}

async fn read_text(resp: reqwest::Response) -> Result<String, String> {
    let status = resp.status();
    let body = resp.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("transcription failed ({status}): {}", body.chars().take(240).collect::<String>()));
    }
    let v: serde_json::Value = serde_json::from_str(&body).map_err(|_| format!("unexpected transcription reply: {}", body.chars().take(120).collect::<String>()))?;
    Ok(v["text"].as_str().unwrap_or("").trim().to_string())
}
