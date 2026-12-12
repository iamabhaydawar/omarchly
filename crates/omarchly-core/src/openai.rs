//! OpenAI-style chat (`/chat/completions`), spoken by OpenAI, Gemini,
//! OpenRouter, Ollama, LM Studio and most self-hosted servers.

use crate::attach::Part;
use crate::claude::{ChatTurn, ImageData, Role};
use serde_json::{json, Value};

pub fn chat_url(base_url: &str) -> String {
    format!("{}/chat/completions", base_url.trim().trim_end_matches('/'))
}

pub fn models_url(base_url: &str) -> String {
    format!("{}/models", base_url.trim().trim_end_matches('/'))
}

pub struct Request<'a> {
    pub model: &'a str,
    pub max_tokens: u32,
    /// OpenAI's own API wants `max_completion_tokens` (its reasoning models
    /// reject `max_tokens`); everyone else takes `max_tokens`.
    pub completion_tokens_field: bool,
    pub system: &'a str,
    pub history: &'a [ChatTurn],
    pub user_text: &'a str,
    pub image: Option<&'a ImageData>,
    pub files: &'a [Part],
    pub files_intro: &'a str,
}

fn image_part(media_type: &str, base64: &str) -> Value {
    json!({ "type": "image_url", "image_url": { "url": format!("data:{media_type};base64,{base64}") } })
}

pub fn request_body(r: &Request) -> Value {
    // Text files join the system prompt (some servers allow only one
    // system message); images go with the question.
    let mut system = r.system.to_string();
    let mut images = Vec::new();
    if !r.files.is_empty() {
        system.push_str("\n\n# Attached files\n");
        system.push_str(r.files_intro);
        for p in r.files {
            match p {
                Part::Text { title, body } => system.push_str(&format!("\n\n<file name=\"{title}\">\n{body}\n</file>")),
                Part::Image { title, media_type, base64 } => {
                    images.push(json!({ "type": "text", "text": format!("Attached image: {title}") }));
                    images.push(image_part(media_type, base64));
                }
                Part::Pdf { .. } | Part::Upload { .. } => {}
            }
        }
    }
    let mut messages = vec![json!({ "role": "system", "content": system })];
    for t in r.history {
        messages.push(json!({
            "role": match t.role { Role::User => "user", Role::Assistant => "assistant" },
            "content": t.text,
        }));
    }
    let content = if r.image.is_none() && images.is_empty() {
        json!(r.user_text)
    } else {
        let mut parts = vec![json!({ "type": "text", "text": r.user_text })];
        if let Some(img) = r.image {
            parts.push(image_part(&img.media_type, &img.base64));
        }
        parts.extend(images);
        Value::Array(parts)
    };
    messages.push(json!({ "role": "user", "content": content }));
    let mut body = json!({ "model": r.model, "messages": messages, "stream": true });
    let field = if r.completion_tokens_field { "max_completion_tokens" } else { "max_tokens" };
    body[field] = json!(r.max_tokens);
    body
}

/// Decodes one `data:` payload. `Ok(None)` means nothing to show,
/// `Err(reason)` is the end of the stream.
pub fn decode_data(data: &str) -> Result<Option<String>, String> {
    if data.trim() == "[DONE]" {
        return Err("end_turn".into());
    }
    let v: Value = match serde_json::from_str(data) {
        Ok(v) => v,
        Err(_) => return Ok(None),
    };
    if let Some(err) = v.get("error") {
        let msg = err["message"].as_str().map(str::to_string).unwrap_or_else(|| err.to_string());
        return Err(format!("error: {msg}"));
    }
    let choice = &v["choices"][0];
    if let Some(reason) = choice["finish_reason"].as_str() {
        let text = choice["delta"]["content"].as_str().unwrap_or("");
        if !text.is_empty() {
            return Ok(Some(text.to_string()));
        }
        return Err(match reason {
            "stop" => "end_turn".to_string(),
            "length" => "max_tokens".to_string(),
            other => other.to_string(),
        });
    }
    Ok(choice["delta"]["content"].as_str().filter(|t| !t.is_empty()).map(str::to_string))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_vision_message_with_files() {
        let img = ImageData { media_type: "image/jpeg".into(), base64: "QUJD".into() };
        let files = vec![
            Part::Text { title: "q.sql".into(), body: "SELECT 1;".into() },
            Part::Image { title: "chart.png".into(), media_type: "image/png".into(), base64: "UE5H".into() },
        ];
        let r = Request {
            model: "gemma3:12b",
            max_tokens: 1000,
            completion_tokens_field: false,
            system: "sys",
            history: &[],
            user_text: "what is this",
            image: Some(&img),
            files: &files,
            files_intro: "intro",
        };
        let b = request_body(&r);
        let sys = b["messages"][0]["content"].as_str().unwrap();
        assert!(sys.starts_with("sys\n\n# Attached files\nintro"));
        assert!(sys.contains("<file name=\"q.sql\">\nSELECT 1;\n</file>"));
        let content = &b["messages"][1]["content"];
        assert_eq!(content[1]["image_url"]["url"], "data:image/jpeg;base64,QUJD");
        assert_eq!(content[3]["image_url"]["url"], "data:image/png;base64,UE5H");
        assert_eq!(b["max_tokens"], 1000);
        let plain = request_body(&Request { image: None, files: &[], completion_tokens_field: true, ..r });
        assert_eq!(plain["messages"][1]["content"], "what is this");
        assert_eq!(plain["max_completion_tokens"], 1000);
        assert!(plain.get("max_tokens").is_none());
        assert_eq!(chat_url("http://localhost:11434/v1/"), "http://localhost:11434/v1/chat/completions");
        assert_eq!(models_url("https://openrouter.ai/api/v1"), "https://openrouter.ai/api/v1/models");
    }

    #[test]
    fn decodes_chunks() {
        assert_eq!(decode_data(r#"{"choices":[{"delta":{"content":"Hel"}}]}"#), Ok(Some("Hel".into())));
        assert_eq!(decode_data(r#"{"choices":[{"delta":{"role":"assistant"}}]}"#), Ok(None));
        assert_eq!(decode_data(r#"{"choices":[{"delta":{},"finish_reason":"length"}]}"#), Err("max_tokens".into()));
        assert_eq!(decode_data("[DONE]"), Err("end_turn".into()));
        assert!(decode_data(r#"{"error":{"message":"bad key"}}"#).unwrap_err().contains("bad key"));
    }
}
