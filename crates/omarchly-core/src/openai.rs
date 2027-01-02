//! OpenAI-style chat (`/chat/completions`), spoken by OpenAI, Gemini,
//! OpenRouter, Ollama, LM Studio and most self-hosted servers.

use crate::attach::Part;
use crate::claude::{ChatTurn, ImageData, Role};
use crate::websearch;
use serde_json::{json, Value};

pub fn chat_url(base_url: &str) -> String {
    format!("{}/chat/completions", base_url.trim().trim_end_matches('/'))
}

pub fn models_url(base_url: &str) -> String {
    format!("{}/models", base_url.trim().trim_end_matches('/'))
}

#[derive(Clone, Copy)]
pub struct Request<'a> {
    pub model: &'a str,
    pub max_tokens: u32,
    /// OpenAI's own API wants `max_completion_tokens` (its reasoning models
    /// reject `max_tokens`); everyone else takes `max_tokens`.
    pub completion_tokens_field: bool,
    /// Offer the `web_search` tool.
    pub offer_search: bool,
    /// What searches for this question found, if any (`websearch`).
    pub web_results: &'a str,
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
        json!(format!("{}{}", r.user_text, r.web_results))
    } else {
        let mut parts = vec![json!({ "type": "text", "text": r.user_text })];
        if let Some(img) = r.image {
            parts.push(image_part(&img.media_type, &img.base64));
        }
        parts.extend(images);
        // Last, so a server that remembers the start needn't redo the images.
        if !r.web_results.is_empty() {
            parts.push(json!({ "type": "text", "text": r.web_results }));
        }
        Value::Array(parts)
    };
    messages.push(json!({ "role": "user", "content": content }));
    let mut body = json!({ "model": r.model, "messages": messages, "stream": true });
    let field = if r.completion_tokens_field { "max_completion_tokens" } else { "max_tokens" };
    body[field] = json!(r.max_tokens);
    if r.offer_search {
        body["tools"] = json!([websearch::openai_tool()]);
    }
    body
}

/// Puts streamed tool calls together: each arrives in pieces.
#[derive(Debug, Default)]
pub struct ToolCalls(Vec<(String, String)>);

impl ToolCalls {
    pub fn push(&mut self, data: &str) {
        let Ok(v) = serde_json::from_str::<Value>(data) else { return };
        for call in v["choices"][0]["delta"]["tool_calls"].as_array().into_iter().flatten() {
            let (name, args) = (call["function"]["name"].as_str().unwrap_or(""), call["function"]["arguments"].as_str().unwrap_or(""));
            // Some servers leave the index out; a name then starts a call.
            let at = match call["index"].as_u64() {
                Some(i) => i as usize,
                None if name.is_empty() => self.0.len().saturating_sub(1),
                None => self.0.len(),
            };
            if at > 15 {
                continue;
            }
            if self.0.len() <= at {
                self.0.resize(at + 1, Default::default());
            }
            self.0[at].0.push_str(name);
            self.0[at].1.push_str(args);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn queries(&self) -> Vec<String> {
        let calls: Vec<(&str, Value)> = self.0.iter().map(|(n, a)| (n.as_str(), serde_json::from_str(a).unwrap_or_default())).collect();
        websearch::queries(calls.iter().map(|(n, a)| (*n, a)))
    }
}

/// Whether a server refused a request because of the tool in it: many small
/// models can't use tools.
pub fn refuses_tools(status: u16, body: &str) -> bool {
    let body = body.to_ascii_lowercase();
    matches!(status, 400 | 404 | 422 | 500 | 501) && (body.contains("tool") || body.contains("function call"))
}

/// How long an answer a service allows, when it refused one for asking for
/// more. Groq's free plan does this: "Request too large ... on output tokens
/// per minute (OTPM): Limit 1000, Requested 3675". Small models have a limit
/// of their own: "`max_tokens` must be less than or equal to `4096`".
pub fn allowed_output(body: &str) -> Option<u32> {
    let after = if too_large(body) && body.contains("output tokens per minute") {
        body.split_once("Limit ")?.1
    } else {
        body.split_once("max_tokens` must be less than or equal to `")?.1
    };
    let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok().filter(|n| *n > 0)
}

/// Whether the request can never fit the plan, however long one waits.
pub fn too_large(body: &str) -> bool {
    body.contains("Request too large")
}

/// The wait a service asks for ("try again in 1m2.5s"), in whole seconds.
pub fn wait_seconds(body: &str) -> Option<u64> {
    let said = body.split_once("try again in ")?.1;
    let (mut total, mut number, mut units) = (0.0, String::new(), 0);
    let mut chars = said.chars().peekable();
    while let Some(c) = chars.next() {
        if c.is_ascii_digit() || c == '.' {
            number.push(c);
            continue;
        }
        let unit = match c {
            'h' => 3600.0,
            'm' if chars.peek() == Some(&'s') => {
                chars.next();
                0.001
            }
            'm' => 60.0,
            's' => 1.0,
            _ => break,
        };
        total += number.parse::<f64>().ok()? * unit;
        number.clear();
        units += 1;
    }
    (units > 0).then(|| total.ceil().max(1.0) as u64)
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
        if let Some(text) = content(choice) {
            return Ok(Some(text));
        }
        return Err(match reason {
            "stop" => "end_turn".to_string(),
            "length" => "max_tokens".to_string(),
            other => other.to_string(),
        });
    }
    Ok(content(choice))
}

/// The answer's text in a piece of the stream. Mistral sends a list while it
/// thinks: its thoughts, then the first words of the answer.
fn content(choice: &Value) -> Option<String> {
    let c = &choice["delta"]["content"];
    let text = match c.as_array() {
        Some(parts) => parts.iter().filter(|p| p["type"] == "text").filter_map(|p| p["text"].as_str()).collect(),
        None => c.as_str().unwrap_or("").to_string(),
    };
    Some(text).filter(|t| !t.is_empty())
}

/// Leaves out the thoughts some servers put in front of an answer, between
/// `<think>` and `</think>`.
#[derive(Default)]
pub struct Thoughts {
    held: String,
    thinking: bool,
    /// The thoughts are over; what follows starts with empty lines.
    thought: bool,
    answering: bool,
}

impl Thoughts {
    pub fn push(&mut self, text: &str) -> String {
        if self.answering {
            return text.to_string();
        }
        self.held.push_str(text);
        if !self.thinking {
            let start = self.held.trim_start();
            if let Some(rest) = start.strip_prefix("<think>") {
                self.held = rest.to_string();
                self.thinking = true;
            } else if "<think>".starts_with(start) {
                return String::new();
            } else {
                self.answering = true;
                let all = std::mem::take(&mut self.held);
                return if self.thought { all.trim_start().to_string() } else { all };
            }
        }
        let Some((_, answer)) = self.held.split_once("</think>") else { return String::new() };
        let answer = answer.trim_start().to_string();
        // The line break after the thoughts may still be on its way.
        self.held.clear();
        self.thinking = false;
        self.thought = true;
        self.answering = !answer.is_empty();
        answer
    }

    /// What was held back in case it was the start of a thought.
    pub fn finish(&mut self) -> String {
        if self.thinking {
            return String::new();
        }
        std::mem::take(&mut self.held)
    }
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
            offer_search: false,
            web_results: "",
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
        assert!(plain.get("tools").is_none());
        let found = request_body(&Request { offer_search: true, web_results: "\n\nfound", ..r });
        assert_eq!(found["tools"][0]["function"]["name"], "web_search");
        assert_eq!(found["messages"][1]["content"].as_array().unwrap().last().unwrap()["text"], "\n\nfound");
        assert_eq!(plain["messages"][1]["content"], "what is this");
        assert_eq!(plain["max_completion_tokens"], 1000);
        assert!(plain.get("max_tokens").is_none());
        assert_eq!(chat_url("http://localhost:11434/v1/"), "http://localhost:11434/v1/chat/completions");
        assert_eq!(models_url("https://openrouter.ai/api/v1"), "https://openrouter.ai/api/v1/models");
    }

    #[test]
    fn puts_tool_calls_together() {
        let mut calls = ToolCalls::default();
        for d in [
            r#"{"choices":[{"delta":{"content":"","tool_calls":[{"index":0,"id":"a","function":{"name":"web_search","arguments":""}}]}}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"{\"query\":\"latest "}}]}}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"Airflow\"}"}}]}}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"id":"b","function":{"name":"web_search","arguments":"{\"query\":\"Kafka 5\"}"}}]},"finish_reason":"tool_calls"}]}"#,
            "[DONE]",
        ] {
            calls.push(d);
        }
        assert_eq!(calls.queries(), ["latest Airflow", "Kafka 5"]);
        assert!(ToolCalls::default().is_empty());
        assert!(refuses_tools(400, r#"{"error":{"message":"registry.ollama.ai/library/gemma:2b does not support tools"}}"#));
        assert!(!refuses_tools(400, r#"{"error":{"message":"context length exceeded"}}"#) && !refuses_tools(429, "tool"));
    }

    #[test]
    fn reads_what_a_rate_limit_says() {
        let large = r#"{"error":{"message":"Request too large for model `qwen/qwen3.8-27b` on output tokens per minute (OTPM): Limit 1000, Requested 3675. Reduce max_tokens"}}"#;
        assert_eq!((allowed_output(large), wait_seconds(large)), (Some(1000), None));
        assert_eq!(allowed_output("`max_tokens` must be less than or equal to `4096`, the maximum value for `max_tokens` is less than"), Some(4096));
        let input = "Request too large for model `m` on tokens per minute (TPM): Limit 8000, Requested 20000";
        assert!(too_large(input) && allowed_output(input).is_none());
        let wait = "Rate limit reached on output tokens per minute (OTPM): Limit 1000, Used 964, Requested 1000. Please try again in 57.84s. Need more";
        assert_eq!((allowed_output(wait), wait_seconds(wait)), (None, Some(58)));
        assert_eq!(wait_seconds("Please try again in 14m24s."), Some(864));
        assert_eq!(wait_seconds("try again in 350ms"), Some(1));
        assert_eq!(wait_seconds("try again in a while"), None);
    }

    #[test]
    fn leaves_thoughts_out() {
        let run = |pieces: &[&str]| {
            let mut t = Thoughts::default();
            let mut out: String = pieces.iter().map(|p| t.push(p)).collect();
            out.push_str(&t.finish());
            out
        };
        assert_eq!(run(&["<th", "ink>so", " 2<3 </thi", "nk>", "\n\n", "Four", " <think>"]), "Four <think>");
        assert_eq!(run(&["<", "b>"]), "<b>");
        assert_eq!(run(&["Plain", " text"]), "Plain text");
        assert_eq!(run(&["<"]), "<");
        assert_eq!(run(&["<think>never ends"]), "");
        let chunk = r#"{"choices":[{"delta":{"content":[{"type":"thinking","thinking":[{"type":"text","text":"hm"}]},{"type":"text","text":"Yes"}]}}]}"#;
        assert_eq!(decode_data(chunk), Ok(Some("Yes".into())));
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
