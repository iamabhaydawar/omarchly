//! Claude Messages API: request bodies and stream decoding.
//!
//! Rust has no official Anthropic SDK, so the app speaks raw HTTP. This
//! module builds the JSON and decodes the SSE stream; the binary crate
//! sends it.

use crate::attach::Part;
use crate::websearch;
use serde_json::{json, Value};
use std::collections::HashMap;

pub const API_URL: &str = "https://api.anthropic.com/v1/messages";
pub const FILES_URL: &str = "https://api.anthropic.com/v1/files";
pub const API_VERSION: &str = "2026-10-21";
/// Server-side refusal fallback (`fallbacks: "default"`).
pub const FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";
pub const CODE_EXECUTION_TOOL: &str = "code_execution_20260521";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    User,
    Assistant,
}

/// One remembered turn. Screenshots and files are not replayed in history.
#[derive(Debug, Clone, PartialEq)]
pub struct ChatTurn {
    pub role: Role,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ImageData {
    pub media_type: String,
    pub base64: String,
}

/// Everything one Claude request needs.
pub struct Request<'a> {
    pub model: &'a str,
    pub effort: &'a str,
    pub max_tokens: u32,
    pub fallbacks: bool,
    pub fast: bool,
    pub system: &'a str,
    pub history: &'a [ChatTurn],
    pub user_text: &'a str,
    pub image: Option<&'a ImageData>,
    /// Attached files, already rendered for Claude.
    pub files: &'a [Part],
    pub files_intro: &'a str,
    pub code_execution: bool,
    /// Offer the `web_search` tool.
    pub offer_search: bool,
    /// What searches for this question found, if any (`websearch`).
    pub web_results: &'a str,
    /// Assistant content from earlier paused responses, replayed unchanged.
    pub resumed: &'a [Value],
    pub container: Option<&'a str>,
}

/// Headers besides authentication.
pub fn headers(fallbacks: bool) -> Vec<(&'static str, String)> {
    let mut h = vec![("anthropic-version", API_VERSION.to_string()), ("content-type", "application/json".to_string())];
    if fallbacks {
        h.push(("anthropic-beta", FALLBACK_BETA.to_string()));
    }
    h
}

fn file_blocks(files: &[Part], intro: &str) -> Vec<Value> {
    let mut blocks = Vec::new();
    for p in files {
        match p {
            Part::Text { title, body } => blocks.push(json!({
                "type": "document",
                "source": { "type": "text", "media_type": "text/plain", "data": body },
                "title": title,
            })),
            Part::Pdf { title, base64 } => blocks.push(json!({
                "type": "document",
                "source": { "type": "base64", "media_type": "application/pdf", "data": &**base64 },
                "title": title,
            })),
            Part::Image { title, media_type, base64 } => {
                blocks.push(json!({ "type": "text", "text": format!("Attached image: {title}") }));
                blocks.push(json!({
                    "type": "image",
                    "source": { "type": "base64", "media_type": media_type, "data": &**base64 },
                }));
            }
            Part::Upload { file_id, .. } => blocks.push(json!({ "type": "container_upload", "file_id": file_id })),
        }
    }
    // The files stay the same between questions: cache everything up to here.
    blocks.push(json!({ "type": "text", "text": intro, "cache_control": { "type": "ephemeral" } }));
    blocks
}

pub fn request_body(r: &Request) -> Value {
    let mut messages: Vec<Value> = r
        .history
        .iter()
        .map(|t| {
            json!({
                "role": match t.role { Role::User => "user", Role::Assistant => "assistant" },
                "content": [{ "type": "text", "text": t.text }],
            })
        })
        .collect();

    let mut content = Vec::new();
    if let Some(img) = r.image {
        content.push(json!({
            "type": "image",
            "source": { "type": "base64", "media_type": img.media_type, "data": img.base64 },
        }));
    }
    content.push(json!({ "type": "text", "text": format!("{}{}", r.user_text, r.web_results) }));
    messages.push(json!({ "role": "user", "content": content }));

    // Files go at the very start of the first user message, so they sit in
    // the cached prefix however the conversation grows.
    if !r.files.is_empty() {
        let mut blocks = file_blocks(r.files, r.files_intro);
        if let Some(first) = messages.first_mut() {
            if let Some(existing) = first["content"].as_array() {
                blocks.extend(existing.iter().cloned());
            }
            first["content"] = Value::Array(blocks);
        }
    }
    if !r.resumed.is_empty() {
        messages.push(json!({ "role": "assistant", "content": r.resumed }));
    }

    let mut body = json!({
        "model": r.model,
        "max_tokens": r.max_tokens,
        "stream": true,
        // A stable system prompt is cached between requests.
        "system": [{ "type": "text", "text": r.system, "cache_control": { "type": "ephemeral" } }],
        "messages": messages,
        "thinking": { "type": "adaptive" },
        "output_config": { "effort": normalize_effort(r.effort) },
    });
    let mut tools = Vec::new();
    if r.code_execution {
        tools.push(json!({ "type": CODE_EXECUTION_TOOL, "name": "code_execution" }));
    }
    if r.offer_search {
        tools.push(websearch::claude_tool());
    }
    if !tools.is_empty() {
        body["tools"] = Value::Array(tools);
    }
    if let Some(c) = r.container {
        body["container"] = json!(c);
    }
    if r.fallbacks {
        body["fallbacks"] = json!("default");
    }
    if r.fast {
        body["speed"] = json!("fast");
    }
    body
}

/// Rebuilds a streamed response's content blocks, so a paused turn
/// (`stop_reason: "pause_turn"`) can be sent back unchanged to continue.
#[derive(Debug, Default)]
pub struct Accumulator {
    pub blocks: Vec<Value>,
    partial_json: HashMap<usize, String>,
    pub container: Option<String>,
}

impl Accumulator {
    pub fn push(&mut self, data: &str) {
        let v: Value = match serde_json::from_str(data) {
            Ok(v) => v,
            Err(_) => return,
        };
        let idx = v["index"].as_u64().map(|i| i as usize);
        match v["type"].as_str().unwrap_or("") {
            "message_start" => self.take_container(&v["message"]["container"]),
            "message_delta" => self.take_container(&v["delta"]["container"]),
            "content_block_start" => {
                let i = idx.unwrap_or(self.blocks.len());
                while self.blocks.len() <= i {
                    self.blocks.push(Value::Null);
                }
                self.blocks[i] = v["content_block"].clone();
            }
            "content_block_delta" => {
                let Some(i) = idx else { return };
                let Some(block) = self.blocks.get_mut(i) else { return };
                let d = &v["delta"];
                let append = |block: &mut Value, key: &str, add: &str| {
                    let cur = block[key].as_str().unwrap_or("").to_string();
                    block[key] = Value::String(cur + add);
                };
                match d["type"].as_str().unwrap_or("") {
                    "text_delta" => append(block, "text", d["text"].as_str().unwrap_or("")),
                    "thinking_delta" => append(block, "thinking", d["thinking"].as_str().unwrap_or("")),
                    "signature_delta" => block["signature"] = d["signature"].clone(),
                    "input_json_delta" => self.partial_json.entry(i).or_default().push_str(d["partial_json"].as_str().unwrap_or("")),
                    _ => {}
                }
            }
            "content_block_stop" => {
                if let Some(i) = idx {
                    if let Some(json) = self.partial_json.remove(&i) {
                        if let (Some(block), Ok(input)) = (self.blocks.get_mut(i), serde_json::from_str::<Value>(&json)) {
                            block["input"] = input;
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn take_container(&mut self, c: &Value) {
        if let Some(id) = c["id"].as_str().or_else(|| c.as_str()) {
            self.container = Some(id.to_string());
        }
    }

    /// What the model asked to look up (`websearch`).
    pub fn searches(&self) -> Vec<String> {
        websearch::queries(self.blocks.iter().filter(|b| b["type"] == "tool_use").map(|b| (b["name"].as_str().unwrap_or(""), &b["input"])))
    }

    /// The blocks to replay: fallback markers and empty slots left out.
    pub fn replay(&self) -> Vec<Value> {
        self.blocks.iter().filter(|b| !b.is_null() && b["type"] != "fallback").cloned().collect()
    }
}

fn normalize_effort(effort: &str) -> &str {
    match effort.trim() {
        e @ ("low" | "medium" | "high" | "xhigh" | "max") => e,
        _ => "low",
    }
}

/// What the overlay needs from Claude's stream.
#[derive(Debug, Clone, PartialEq)]
pub enum StreamEvent {
    /// The model serving this response (it changes on a fallback).
    Model(String),
    Text(String),
    /// The request moved to another model mid-answer; text so far is kept.
    Fallback { from: String, to: String },
    /// Claude started running code (code execution).
    Tool(String),
    /// The final stop reason, such as "end_turn", "max_tokens" or "refusal".
    Stop(String),
    Error(String),
    Ignore,
}

pub fn decode_event(event: &str, data: &str) -> StreamEvent {
    let v: Value = match serde_json::from_str(data) {
        Ok(v) => v,
        Err(_) => return StreamEvent::Ignore,
    };
    let kind = v["type"].as_str().unwrap_or(event);
    match kind {
        "message_start" => match v["message"]["model"].as_str() {
            Some(m) => StreamEvent::Model(m.to_string()),
            None => StreamEvent::Ignore,
        },
        "content_block_start" => {
            let block = &v["content_block"];
            if block["type"] == "fallback" {
                StreamEvent::Fallback {
                    from: block["from"]["model"].as_str().unwrap_or("?").to_string(),
                    to: block["to"]["model"].as_str().unwrap_or("?").to_string(),
                }
            } else if block["type"] == "server_tool_use" {
                StreamEvent::Tool(block["name"].as_str().unwrap_or("code").to_string())
            } else if block["type"] == "text" {
                match block["text"].as_str() {
                    Some(t) if !t.is_empty() => StreamEvent::Text(t.to_string()),
                    _ => StreamEvent::Ignore,
                }
            } else {
                StreamEvent::Ignore
            }
        }
        "content_block_delta" => {
            let delta = &v["delta"];
            if delta["type"] == "text_delta" {
                StreamEvent::Text(delta["text"].as_str().unwrap_or("").to_string())
            } else {
                StreamEvent::Ignore // thinking deltas, signatures
            }
        }
        "message_delta" => match v["delta"]["stop_reason"].as_str() {
            Some(r) => StreamEvent::Stop(r.to_string()),
            None => StreamEvent::Ignore,
        },
        "error" => StreamEvent::Error(error_message(&v)),
        _ => StreamEvent::Ignore,
    }
}

/// Pulls a readable message out of an API error body.
pub fn error_message(v: &Value) -> String {
    let err = &v["error"];
    match (err["type"].as_str(), err["message"].as_str()) {
        (Some(t), Some(m)) => format!("{t}: {m}"),
        (_, Some(m)) => m.to_string(),
        _ => v.to_string(),
    }
}

/// A one-line explanation for a non-success HTTP status.
pub fn http_error_hint(status: u16, body: &str) -> String {
    let detail = serde_json::from_str::<Value>(body).map(|v| error_message(&v)).unwrap_or_else(|_| body.chars().take(300).collect());
    let hint = match status {
        401 => "Claude rejected the credentials. Paste an API key in Settings, or run `ant auth login`.",
        403 => "This key can't use that model or feature.",
        404 => "Unknown model name. Check [ai] model in config.toml.",
        413 => "The request was too large (try a smaller screenshot or less transcript).",
        429 => "Rate limited. Wait a moment and try again.",
        529 => "Claude is overloaded right now. Try again shortly.",
        s if s >= 500 => "Claude had a server error. Try again.",
        _ => "Claude returned an error.",
    };
    format!("{hint} ({status}: {detail})")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req<'a>(history: &'a [ChatTurn], img: Option<&'a ImageData>, files: &'a [Part]) -> Request<'a> {
        Request {
            model: "claude-opus-5-5",
            effort: "low",
            max_tokens: 16000,
            fallbacks: true,
            fast: false,
            system: "sys",
            history,
            user_text: "q2",
            image: img,
            files,
            files_intro: "files intro",
            code_execution: false,
            offer_search: false,
            web_results: "",
            resumed: &[],
            container: None,
        }
    }

    #[test]
    fn offers_search_and_reads_the_query() {
        let mut r = req(&[], None, &[]);
        r.offer_search = true;
        r.web_results = "\n\nfound";
        let b = request_body(&r);
        assert_eq!(b["tools"][0]["name"], "web_search");
        assert!(b["messages"][0]["content"][0]["text"].as_str().unwrap().ends_with("\n\nfound"));
        let mut acc = Accumulator::default();
        for d in [
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"toolu_1","name":"web_search","input":{}}}"#,
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"query\":\"Airflow"}}"#,
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":" version\"}"}}"#,
            r#"{"type":"content_block_stop","index":0}"#,
        ] {
            acc.push(d);
        }
        assert_eq!(acc.searches(), ["Airflow version"]);
    }

    #[test]
    fn body_has_current_api_shape() {
        let history = vec![
            ChatTurn { role: Role::User, text: "q1".into() },
            ChatTurn { role: Role::Assistant, text: "a1".into() },
        ];
        let img = ImageData { media_type: "image/jpeg".into(), base64: "AAAA".into() };
        let b = request_body(&req(&history, Some(&img), &[]));
        assert_eq!(b["model"], "claude-opus-5-5");
        assert_eq!(b["stream"], true);
        assert_eq!(b["thinking"]["type"], "adaptive");
        assert_eq!(b["output_config"]["effort"], "low");
        assert_eq!(b["fallbacks"], "default");
        assert!(b.get("temperature").is_none(), "sampling params are removed in 2026-10-21");
        assert!(b.get("speed").is_none() && b.get("tools").is_none());
        let msgs = b["messages"].as_array().unwrap();
        assert_eq!(msgs.len(), 3);
        assert_eq!(msgs[2]["content"][0]["type"], "image");
        assert_eq!(msgs[2]["content"][1]["text"], "q2");
        assert_eq!(b["system"][0]["cache_control"]["type"], "ephemeral");
    }

    #[test]
    fn files_lead_the_first_message_and_are_cached() {
        let history = vec![
            ChatTurn { role: Role::User, text: "q1".into() },
            ChatTurn { role: Role::Assistant, text: "a1".into() },
        ];
        let files = vec![
            Part::Text { title: "a.csv".into(), body: "x,y".into() },
            Part::Pdf { title: "r.pdf".into(), base64: "UERG".into() },
            Part::Upload { title: "a.csv".into(), file_id: "file_9".into() },
        ];
        let mut r = req(&history, None, &files);
        r.code_execution = true;
        let resumed = vec![json!({"type": "server_tool_use", "id": "srvtoolu_1", "name": "bash_code_execution", "input": {}})];
        r.resumed = &resumed;
        r.container = Some("container_1");
        let b = request_body(&r);
        let first = b["messages"][0]["content"].as_array().unwrap();
        assert_eq!(first[0]["source"]["type"], "text");
        assert_eq!(first[1]["source"]["media_type"], "application/pdf");
        assert_eq!(first[2], json!({"type": "container_upload", "file_id": "file_9"}));
        assert_eq!(first[3]["text"], "files intro");
        assert_eq!(first[3]["cache_control"]["type"], "ephemeral");
        assert_eq!(first[4]["text"], "q1");
        assert_eq!(b["tools"][0]["type"], CODE_EXECUTION_TOOL);
        assert_eq!(b["container"], "container_1");
        let msgs = b["messages"].as_array().unwrap();
        assert_eq!(msgs.last().unwrap()["role"], "assistant");
        assert_eq!(msgs.last().unwrap()["content"][0]["id"], "srvtoolu_1");
    }

    #[test]
    fn options_toggle_fields_and_headers() {
        let mut r = req(&[], None, &[]);
        r.fallbacks = false;
        r.fast = true;
        r.effort = "bogus";
        let b = request_body(&r);
        assert!(b.get("fallbacks").is_none());
        assert_eq!(b["speed"], "fast");
        assert_eq!(b["output_config"]["effort"], "low");
        assert!(!headers(false).iter().any(|(k, _)| *k == "anthropic-beta"));
        assert!(headers(true).contains(&("anthropic-beta", FALLBACK_BETA.to_string())));
    }

    #[test]
    fn accumulates_a_paused_turn() {
        let mut acc = Accumulator::default();
        for d in [
            r#"{"type":"message_start","message":{"model":"claude-opus-5-5","container":{"id":"container_7"}}}"#,
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":"","signature":""}}"#,
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"hm"}}"#,
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"sig"}}"#,
            r#"{"type":"content_block_stop","index":0}"#,
            r#"{"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}"#,
            r#"{"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"Let me count."}}"#,
            r#"{"type":"content_block_start","index":2,"content_block":{"type":"server_tool_use","id":"srvtoolu_1","name":"bash_code_execution","input":{}}}"#,
            r#"{"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"{\"command\":"}}"#,
            r#"{"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"\"wc -l a.csv\"}"}}"#,
            r#"{"type":"content_block_stop","index":2}"#,
            r#"{"type":"message_delta","delta":{"stop_reason":"pause_turn"}}"#,
        ] {
            acc.push(d);
        }
        let blocks = acc.replay();
        assert_eq!(blocks.len(), 3);
        assert_eq!(blocks[0]["thinking"], "hm");
        assert_eq!(blocks[0]["signature"], "sig");
        assert_eq!(blocks[1]["text"], "Let me count.");
        assert_eq!(blocks[2]["input"]["command"], "wc -l a.csv");
        assert_eq!(acc.container.as_deref(), Some("container_7"));
    }

    #[test]
    fn decodes_stream_events() {
        assert_eq!(
            decode_event("message_start", r#"{"type":"message_start","message":{"model":"claude-opus-5-5"}}"#),
            StreamEvent::Model("claude-opus-5-5".into())
        );
        assert_eq!(
            decode_event("content_block_delta", r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hi"}}"#),
            StreamEvent::Text("Hi".into())
        );
        assert_eq!(
            decode_event("content_block_delta", r#"{"type":"content_block_delta","delta":{"type":"thinking_delta","thinking":""}}"#),
            StreamEvent::Ignore
        );
        assert_eq!(
            decode_event(
                "content_block_start",
                r#"{"type":"content_block_start","content_block":{"type":"fallback","from":{"model":"a"},"to":{"model":"b"}}}"#
            ),
            StreamEvent::Fallback { from: "a".into(), to: "b".into() }
        );
        assert_eq!(
            decode_event("message_delta", r#"{"type":"message_delta","delta":{"stop_reason":"refusal"}}"#),
            StreamEvent::Stop("refusal".into())
        );
        assert_eq!(
            decode_event("error", r#"{"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#),
            StreamEvent::Error("overloaded_error: Overloaded".into())
        );
    }

    #[test]
    fn error_hints() {
        let h = http_error_hint(401, r#"{"type":"error","error":{"type":"authentication_error","message":"invalid x-api-key"}}"#);
        assert!(h.contains("ant auth login"));
        assert!(h.contains("invalid x-api-key"));
    }
}
