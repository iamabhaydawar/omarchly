//! Streaming answers from whichever model is selected: Claude over its own
//! API, everything else (OpenAI, Gemini, OpenRouter, Ollama, LM Studio,
//! custom servers) over the OpenAI-style chat API. Also the Claude Files API
//! upload used for code execution, and model discovery.

use crate::creds::{Credential, CredentialCache, Source};
use futures_util::StreamExt;
use omarchly_core::attach::Part;
use omarchly_core::claude::{self, ChatTurn, ImageData, StreamEvent};
use omarchly_core::config::{Config, Secrets};
use omarchly_core::models::{self, Profile, Provider, ProviderInfo, Status, ALL_PROVIDERS};
use omarchly_core::openai;
use omarchly_core::sse::SseParser;
use serde_json::Value;
use std::time::Duration;
use tokio::sync::Mutex;

/// Long code-execution turns pause; resume them at most this many times.
const MAX_RESUMES: usize = 6;

pub struct AiRequest {
    pub system: String,
    pub history: Vec<ChatTurn>,
    pub user_text: String,
    pub image: Option<ImageData>,
    pub effort: String,
    pub files: Vec<Part>,
    pub files_intro: String,
    pub code_execution: bool,
}

#[derive(Debug, Clone)]
pub enum AiEvent {
    Model(String),
    Text(String),
    Fallback { from: String, to: String },
    /// Claude is running code.
    Tool,
}

pub struct AiResult {
    pub text: String,
    /// "end_turn", "max_tokens", "refusal", ...
    pub stop: String,
}

pub fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        // Code execution can go quiet for a while between events.
        .read_timeout(Duration::from_secs(300))
        .user_agent(concat!("omarchly/", env!("CARGO_PKG_VERSION")))
        .build()
        .expect("HTTP client")
}

pub async fn stream(
    client: &reqwest::Client,
    cfg: &Config,
    profile: &Profile,
    secrets: &Secrets,
    creds: &Mutex<CredentialCache>,
    req: &AiRequest,
    on_event: &mut (dyn FnMut(AiEvent) + Send),
) -> Result<AiResult, String> {
    if profile.is_claude() {
        stream_claude(client, cfg, profile, secrets, creds, req, on_event).await
    } else {
        stream_openai(client, cfg, profile, secrets, req, on_event).await
    }
}

fn with_auth(rb: reqwest::RequestBuilder, cred: &Credential) -> reqwest::RequestBuilder {
    match cred {
        Credential::ApiKey(k) => rb.header("x-api-key", k),
        Credential::Bearer(t) => rb.bearer_auth(t),
    }
}

fn claude_base(profile: &Profile, cfg: &Config) -> String {
    profile.base_url(&cfg.providers)
}

/// Sends a Claude request, fetching a fresh `ant` sign-in once on a 401.
async fn send_claude(
    creds: &Mutex<CredentialCache>,
    secrets: &Secrets,
    key_env: Option<&str>,
    build: impl Fn(&Credential) -> reqwest::RequestBuilder,
) -> Result<reqwest::Response, String> {
    let mut retried = false;
    loop {
        let (cred, source) = creds.lock().await.resolve(secrets, key_env).await?;
        let resp = build(&cred).send().await.map_err(|e| format!("Couldn't reach Claude: {e}"))?;
        if resp.status().as_u16() == 401 && source == Source::AntCli && !retried {
            creds.lock().await.invalidate();
            retried = true;
            continue;
        }
        return Ok(resp);
    }
}

async fn stream_claude(
    client: &reqwest::Client,
    cfg: &Config,
    profile: &Profile,
    secrets: &Secrets,
    creds: &Mutex<CredentialCache>,
    req: &AiRequest,
    on_event: &mut (dyn FnMut(AiEvent) + Send),
) -> Result<AiResult, String> {
    let url = format!("{}/v1/messages", claude_base(profile, cfg));
    let fallbacks = cfg.ai.fallbacks && models::claude_supports_fallbacks(&profile.model);
    let fast = cfg.ai.fast_mode && models::claude_supports_fast(&profile.model);
    let mut resumed: Vec<Value> = Vec::new();
    let mut container: Option<String> = None;
    let mut text = String::new();

    for _ in 0..=MAX_RESUMES {
        let body = claude::request_body(&claude::Request {
            model: &profile.model,
            effort: &req.effort,
            max_tokens: cfg.ai.max_tokens,
            fallbacks,
            fast,
            system: &req.system,
            history: &req.history,
            user_text: &req.user_text,
            image: req.image.as_ref(),
            files: &req.files,
            files_intro: &req.files_intro,
            code_execution: req.code_execution,
            resumed: &resumed,
            container: container.as_deref(),
        });
        let resp = send_claude(creds, secrets, profile.key_env.as_deref(), |cred| {
            let mut rb = client.post(&url).json(&body);
            for (k, v) in claude::headers(fallbacks) {
                rb = rb.header(k, v);
            }
            with_auth(rb, cred)
        })
        .await?;
        let status = resp.status();
        if !status.is_success() {
            let t = resp.text().await.unwrap_or_default();
            return Err(claude::http_error_hint(status.as_u16(), &t));
        }

        let mut parser = SseParser::new();
        let mut acc = claude::Accumulator::default();
        let mut stop = String::from("end_turn");
        let mut bytes = resp.bytes_stream();
        while let Some(chunk) = bytes.next().await {
            let chunk = chunk.map_err(|e| format!("The answer stream broke off: {e}"))?;
            for ev in parser.push(&chunk) {
                if req.code_execution {
                    acc.push(&ev.data);
                }
                match claude::decode_event(&ev.event, &ev.data) {
                    StreamEvent::Model(m) => on_event(AiEvent::Model(m)),
                    StreamEvent::Text(t) => {
                        text.push_str(&t);
                        on_event(AiEvent::Text(t));
                    }
                    StreamEvent::Fallback { from, to } => on_event(AiEvent::Fallback { from, to }),
                    StreamEvent::Tool(_) => on_event(AiEvent::Tool),
                    StreamEvent::Stop(r) => stop = r,
                    StreamEvent::Error(e) => return Err(format!("Claude: {e}")),
                    StreamEvent::Ignore => {}
                }
            }
        }
        if stop != "pause_turn" {
            return Ok(AiResult { text, stop });
        }
        // Send the paused turn back unchanged; the server carries on.
        resumed.extend(acc.replay());
        if acc.container.is_some() {
            container = acc.container;
        }
        if !text.ends_with('\n') && !text.is_empty() {
            text.push_str("\n\n");
            on_event(AiEvent::Text("\n\n".into()));
        }
    }
    Ok(AiResult { text, stop: "pause_turn".into() })
}

/// The key for an OpenAI-style provider: a `[[models]]` variable, the key
/// saved in Settings, or the provider's environment variable.
pub fn provider_key(profile: &Profile, secrets: &Secrets) -> Option<String> {
    let env = |name: &str| std::env::var(name).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
    if let Some(name) = profile.key_env.as_deref() {
        if let Some(k) = env(name) {
            return Some(k);
        }
    }
    let saved = profile.provider.saved_key(secrets);
    if !saved.is_empty() {
        return Some(saved.to_string());
    }
    let var = profile.provider.key_env();
    if var.is_empty() {
        None
    } else {
        env(var)
    }
}

fn needs_key(p: Provider) -> bool {
    p.needs_key()
}

async fn stream_openai(
    client: &reqwest::Client,
    cfg: &Config,
    profile: &Profile,
    secrets: &Secrets,
    req: &AiRequest,
    on_event: &mut (dyn FnMut(AiEvent) + Send),
) -> Result<AiResult, String> {
    let base = profile.base_url(&cfg.providers);
    if base.is_empty() {
        return Err("No server URL for this model. Set [providers] custom_url (or base_url in its [[models]] entry).".into());
    }
    let key = provider_key(profile, secrets);
    if key.is_none() && needs_key(profile.provider) {
        return Err(format!(
            "No {} key. Paste one in Settings (⚙) or set {}.",
            profile.provider.label(),
            profile.provider.key_env()
        ));
    }
    let body = openai::request_body(&openai::Request {
        model: &profile.model,
        max_tokens: cfg.ai.max_tokens,
        completion_tokens_field: profile.provider == Provider::Openai,
        system: &req.system,
        history: &req.history,
        user_text: &req.user_text,
        image: req.image.as_ref(),
        files: &req.files,
        files_intro: &req.files_intro,
    });
    let mut rb = client.post(openai::chat_url(&base)).json(&body);
    if let Some(k) = key {
        rb = rb.bearer_auth(k);
    }
    let resp = rb.send().await.map_err(|e| {
        if profile.provider.is_local() {
            format!("Couldn't reach {} at {base}. Is it running? ({e})", profile.provider.label())
        } else {
            format!("Couldn't reach {}: {e}", profile.provider.label())
        }
    })?;
    let status = resp.status();
    if !status.is_success() {
        let t = resp.text().await.unwrap_or_default();
        let detail: String = t.chars().take(300).collect();
        let hint = match status.as_u16() {
            401 | 403 => format!("{} rejected the key.", profile.provider.label()),
            404 => format!("{} doesn't know the model '{}'.", profile.provider.label(), profile.model),
            429 => "Rate limited or out of credit. Try again shortly.".to_string(),
            _ => format!("{} returned an error.", profile.provider.label()),
        };
        return Err(format!("{hint} ({status}: {detail})"));
    }
    on_event(AiEvent::Model(format!("{} · {}", profile.provider.label(), profile.model)));
    let mut parser = SseParser::new();
    let mut text = String::new();
    let mut stop = String::from("end_turn");
    let mut bytes = resp.bytes_stream();
    'outer: while let Some(chunk) = bytes.next().await {
        let chunk = chunk.map_err(|e| format!("The answer stream broke off: {e}"))?;
        for ev in parser.push(&chunk) {
            match openai::decode_data(&ev.data) {
                Ok(Some(t)) => {
                    text.push_str(&t);
                    on_event(AiEvent::Text(t));
                }
                Ok(None) => {}
                Err(reason) if reason.starts_with("error: ") => return Err(reason[7..].to_string()),
                Err(reason) => {
                    stop = reason;
                    break 'outer;
                }
            }
        }
    }
    Ok(AiResult { text, stop })
}

/// Uploads a file to the Claude Files API for code execution. It expires
/// after a day.
pub async fn upload_to_claude(
    client: &reqwest::Client,
    secrets: &Secrets,
    creds: &Mutex<CredentialCache>,
    name: &str,
    media_type: &str,
    bytes: Vec<u8>,
) -> Result<String, String> {
    let resp = send_claude(creds, secrets, None, |cred| {
        let part = reqwest::multipart::Part::bytes(bytes.clone())
            .file_name(name.to_string())
            .mime_str(media_type)
            .unwrap_or_else(|_| reqwest::multipart::Part::bytes(bytes.clone()).file_name(name.to_string()));
        let form = reqwest::multipart::Form::new().part("file", part).text("expires_in_seconds", "86400");
        with_auth(client.post(claude::FILES_URL).header("anthropic-version", claude::API_VERSION).multipart(form), cred)
    })
    .await?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(claude::http_error_hint(status.as_u16(), &text));
    }
    let v: Value = serde_json::from_str(&text).map_err(|e| format!("Unexpected upload reply: {e}"))?;
    v["id"].as_str().map(str::to_string).ok_or_else(|| "The upload reply had no file id.".into())
}

/// Lists the models every reachable provider offers: Claude with your
/// sign-in or key, cloud providers with a key, local servers if running.
/// Returns the models and a note for each provider that failed.
/// Lists every provider's models and how each provider stands. A provider
/// that isn't set up is reported as such, not skipped, so the picker can
/// show it; a local server that isn't running is "not reachable", without
/// a notice.
pub async fn discover(client: &reqwest::Client, cfg: &Config, secrets: &Secrets, creds: &Mutex<CredentialCache>) -> (Vec<Profile>, Vec<String>, Vec<ProviderInfo>) {
    let tasks = ALL_PROVIDERS.into_iter().map(|provider| async move {
        let probe = Profile {
            reference: String::new(),
            label: String::new(),
            provider,
            model: String::new(),
            base_url: None,
            key_env: None,
            vision: false,
        };
        let base = provider.base_url(&cfg.providers);
        let key = if provider == Provider::Anthropic { None } else { provider_key(&probe, secrets) };
        let signed_in = provider != Provider::Anthropic || creds.lock().await.resolve(secrets, None).await.is_ok();
        if let Some(what) = models::missing_setup(provider, key.is_some(), !base.is_empty(), signed_in) {
            return (Vec::new(), None, Status::Unconfigured(what));
        }
        let timeout = Duration::from_secs(if provider.is_local() { 2 } else { 10 });
        let resp = if provider == Provider::Anthropic {
            let url = format!("{base}/v1/models?limit=100");
            send_claude(creds, secrets, None, |cred| {
                with_auth(client.get(&url).header("anthropic-version", claude::API_VERSION).timeout(timeout), cred)
            })
            .await
        } else {
            let mut rb = client.get(openai::models_url(&base)).timeout(timeout);
            if let Some(k) = key {
                rb = rb.bearer_auth(k);
            }
            rb.send().await.map_err(|e| e.to_string())
        };
        match resp {
            Ok(r) if r.status().is_success() => {
                let body = r.text().await.unwrap_or_default();
                let found = models::parse_model_list(provider, &body);
                let n = found.len();
                (found, None, Status::Connected(n))
            }
            Ok(r) => {
                let why = format!("model list returned {}", r.status());
                (Vec::new(), Some(format!("{}: {why}", provider.label())), Status::Disconnected(why))
            }
            // A local server that isn't running is normal: no notice.
            Err(_) if provider.is_local() => (Vec::new(), None, Status::Disconnected(format!("not running at {base}"))),
            Err(e) => (Vec::new(), Some(format!("{}: {e}", provider.label())), Status::Disconnected(e)),
        }
    });
    let results = futures_util::future::join_all(tasks).await;
    let mut found = Vec::new();
    let mut notes = Vec::new();
    let mut statuses = Vec::new();
    for (provider, (models, note, status)) in ALL_PROVIDERS.into_iter().zip(results) {
        found.extend(models);
        notes.extend(note);
        statuses.push(ProviderInfo { provider, status });
    }
    (found, notes, statuses)
}
