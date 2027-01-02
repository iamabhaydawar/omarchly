//! Streaming answers from whichever model is selected: Claude over its own
//! API, everything else (OpenAI, Gemini, OpenRouter, Ollama, LM Studio,
//! custom servers) over the OpenAI-style chat API. Also the Claude Files API
//! upload used for code execution, web search for all of them, and model
//! discovery.

use crate::creds::{Credential, CredentialCache, Source};
use futures_util::StreamExt;
use omarchly_core::attach::Part;
use omarchly_core::claude::{self, ChatTurn, ImageData, StreamEvent};
use omarchly_core::config::{Config, Secrets};
use omarchly_core::effort;
use omarchly_core::humanize::{self, Humanizer};
use omarchly_core::models::{self, Profile, Provider, ProviderInfo, Status, ALL_PROVIDERS};
use omarchly_core::openai;
use omarchly_core::sse::SseParser;
use omarchly_core::websearch::{self, Hit};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::LazyLock;
use std::time::Duration;
use tokio::sync::Mutex;

/// Long code-execution turns pause; resume them at most this many times.
const MAX_RESUMES: usize = 6;

pub struct AiRequest {
    pub system: String,
    pub history: Vec<ChatTurn>,
    pub user_text: String,
    pub image: Option<ImageData>,
    /// From `Config::effort`, for the provider that answers.
    pub effort: String,
    /// Smart is on: a local model may think before it answers.
    pub think: bool,
    pub files: Vec<Part>,
    pub files_intro: String,
    pub code_execution: bool,
    /// Make the answer sound like a person (`omarchly_core::humanize`).
    pub humanize: bool,
    /// Let the model look things up on the web (`omarchly_core::websearch`).
    pub web: bool,
}

#[derive(Debug, Clone)]
pub enum AiEvent {
    Model(String),
    Text(String),
    Fallback { from: String, to: String },
    /// Claude is running code.
    Tool,
    /// The web is being searched for this.
    Search(String),
}

pub struct AiResult {
    pub text: String,
    /// "end_turn", "max_tokens", "refusal", ...
    pub stop: String,
}

/// One reply from the model, which may ask for searches instead of answering.
#[derive(Default)]
struct Turn {
    text: String,
    stop: String,
    searches: Vec<String>,
    /// The model can't be offered tools.
    no_tools: bool,
}

/// What a turn adds to the question.
#[derive(Clone, Copy)]
struct Web<'a> {
    offer: bool,
    results: &'a str,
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

/// Asks the model and streams its answer. Every request goes through here,
/// so this is also where Humanize wraps the answer, whoever wrote it.
pub async fn stream(
    client: &reqwest::Client,
    cfg: &Config,
    profile: &Profile,
    secrets: &Secrets,
    creds: &Mutex<CredentialCache>,
    req: &AiRequest,
    on_event: &mut (dyn FnMut(AiEvent) + Send),
) -> Result<AiResult, String> {
    if !req.humanize {
        return ask(client, cfg, profile, secrets, creds, &req.system, req, on_event).await;
    }
    let system = format!("{}\n\n{}", req.system, humanize::PROMPT);
    let mut tidy = Humanizer::default();
    // What was shown is what gets saved.
    let mut shown = String::new();
    let result = {
        let mut wrapped = |ev: AiEvent| {
            let (text, other) = match ev {
                AiEvent::Text(t) => (tidy.push(&t), None),
                // Running code can take a while: show all there is so far.
                ev @ (AiEvent::Tool | AiEvent::Search(_)) => (tidy.flush(), Some(ev)),
                other => (String::new(), Some(other)),
            };
            if !text.is_empty() {
                shown.push_str(&text);
                on_event(AiEvent::Text(text));
            }
            if let Some(ev) = other {
                on_event(ev);
            }
        };
        ask(client, cfg, profile, secrets, creds, &system, req, &mut wrapped).await
    };
    let rest = tidy.flush();
    if !rest.is_empty() {
        shown.push_str(&rest);
        on_event(AiEvent::Text(rest));
    }
    result.map(|r| AiResult { text: shown, stop: r.stop })
}

#[allow(clippy::too_many_arguments)]
async fn ask(
    client: &reqwest::Client,
    cfg: &Config,
    profile: &Profile,
    secrets: &Secrets,
    creds: &Mutex<CredentialCache>,
    system: &str,
    req: &AiRequest,
    on_event: &mut (dyn FnMut(AiEvent) + Send),
) -> Result<AiResult, String> {
    let mut offer = req.web;
    let today = omarchly_core::applog::now().date();
    let with_search = format!("{system}\n\n{}", websearch::prompt(&today.to_string()));
    let (mut text, mut results, mut found) = (String::new(), String::new(), Vec::new());
    let mut round = 0;
    loop {
        let web = Web { offer, results: &results };
        // Told about a tool it isn't given, a model may try it anyway.
        let system = if offer { with_search.as_str() } else { system };
        let turn = if profile.is_claude() {
            stream_claude(client, cfg, profile, secrets, creds, system, req, web, on_event).await?
        } else {
            stream_openai(client, cfg, profile, secrets, system, req, web, on_event).await?
        };
        if turn.no_tools {
            offer = false;
            continue;
        }
        text.push_str(&turn.text);
        let asked = offer && turn.stop != "max_tokens" && turn.stop != "plan_limit" && (turn.stop.contains("tool") || !turn.searches.is_empty());
        if !asked {
            let sources = websearch::sources_line(&found);
            if !sources.is_empty() && !text.trim().is_empty() {
                text.push_str(&sources);
                on_event(AiEvent::Text(sources));
            }
            return Ok(AiResult { text, stop: turn.stop });
        }
        if !turn.text.trim().is_empty() {
            text.push_str("\n\n");
            on_event(AiEvent::Text("\n\n".into()));
        }
        round += 1;
        offer = round < websearch::MAX_ROUNDS && !turn.searches.is_empty();
        if let Some(q) = turn.searches.first() {
            on_event(AiEvent::Search(q.clone()));
        }
        // Small windows at home, and limits per minute on free plans.
        let most = if profile.provider.is_local() { 3_500 } else { 6_000 };
        let budget = most / turn.searches.len().max(1);
        let hits = futures_util::future::join_all(turn.searches.iter().map(|q| search(client, cfg, q))).await;
        for (q, hits) in turn.searches.iter().zip(hits) {
            results.push_str(&websearch::results_text(q, &hits, budget));
            found.extend(hits);
        }
    }
}

/// The pages for one query, from the first service that answers.
pub async fn search(client: &reqwest::Client, cfg: &Config, query: &str) -> Vec<Hit> {
    for service in websearch::services(&cfg.assistant.web_search_url) {
        let sent = client
            .post(service.url())
            .header("accept", "application/json, text/event-stream")
            .timeout(Duration::from_secs(8))
            .json(&service.request(query))
            .send()
            .await;
        let body = match sent {
            Ok(r) if r.status().is_success() => r.text().await.unwrap_or_default(),
            _ => continue,
        };
        let hits = service.read(&body);
        if !hits.is_empty() {
            return hits;
        }
    }
    Vec::new()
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

#[allow(clippy::too_many_arguments)]
async fn stream_claude(
    client: &reqwest::Client,
    cfg: &Config,
    profile: &Profile,
    secrets: &Secrets,
    creds: &Mutex<CredentialCache>,
    system: &str,
    req: &AiRequest,
    web: Web<'_>,
    on_event: &mut (dyn FnMut(AiEvent) + Send),
) -> Result<Turn, String> {
    let url = format!("{}/v1/messages", claude_base(profile, cfg));
    let fallbacks = cfg.ai.fallbacks && models::claude_supports_fallbacks(&profile.model);
    let level = effort::to_send(profile, &req.effort, req.think).unwrap_or_else(|| "low".into());
    let fast = cfg.ai.fast_mode && models::claude_supports_fast(&profile.model);
    let mut resumed: Vec<Value> = Vec::new();
    let mut container: Option<String> = None;
    let mut text = String::new();

    for _ in 0..=MAX_RESUMES {
        let body = claude::request_body(&claude::Request {
            model: &profile.model,
            effort: &level,
            max_tokens: cfg.ai.max_tokens,
            fallbacks,
            fast,
            system,
            history: &req.history,
            user_text: &req.user_text,
            image: req.image.as_ref(),
            files: &req.files,
            files_intro: &req.files_intro,
            code_execution: req.code_execution,
            offer_search: web.offer,
            web_results: web.results,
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
                if req.code_execution || web.offer {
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
            return Ok(Turn { text, stop, searches: acc.searches(), no_tools: false });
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
    Ok(Turn { text, stop: "pause_turn".into(), ..Turn::default() })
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

/// Each with its HTTP status and what was said.
type Refusals = Vec<(u16, String)>;

/// Effort levels and fast modes services refused since the app started, with
/// what they said, so only the first question waits for it.
static REFUSED: LazyLock<std::sync::Mutex<HashMap<String, Refusals>>> = LazyLock::new(Default::default);

#[allow(clippy::too_many_arguments)]
async fn stream_openai(
    client: &reqwest::Client,
    cfg: &Config,
    profile: &Profile,
    secrets: &Secrets,
    system: &str,
    req: &AiRequest,
    web: Web<'_>,
    on_event: &mut (dyn FnMut(AiEvent) + Send),
) -> Result<Turn, String> {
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
    let mut body = openai::request_body(&openai::Request {
        model: &profile.model,
        max_tokens: cfg.ai.max_tokens,
        completion_tokens_field: profile.provider == Provider::Openai,
        offer_search: web.offer,
        web_results: web.results,
        system,
        history: &req.history,
        user_text: &req.user_text,
        image: req.image.as_ref(),
        files: &req.files,
        files_intro: &req.files_intro,
    });
    let level = effort::to_send(profile, &req.effort, req.think);
    effort::apply(&mut body, profile, level.as_deref(), cfg.tuning(profile.provider).fast_mode);
    // What it refused before, it isn't asked again.
    let asked = format!("{base} {} {} {}", profile.model, body["reasoning_effort"], body["service_tier"]);
    if let Some(refusals) = REFUSED.lock().unwrap().get(&asked) {
        for (status, refusal) in refusals {
            effort::give_way(&mut body, profile, *status, refusal);
        }
    }
    // Set when the plan allows only shorter answers than were asked for.
    let mut shortened = false;
    let mut waits = 0;
    let resp = loop {
        let mut rb = client.post(openai::chat_url(&base)).json(&body);
        if let Some(k) = &key {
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
        if status.is_success() {
            break resp;
        }
        let t = resp.text().await.unwrap_or_default();
        if let Some(most) = openai::allowed_output(&t).filter(|n| !shortened && *n < cfg.ai.max_tokens) {
            shortened = true;
            body["max_tokens"] = serde_json::json!(most);
            continue;
        }
        if web.offer && openai::refuses_tools(status.as_u16(), &t) {
            return Ok(Turn { no_tools: true, ..Turn::default() });
        }
        if effort::give_way(&mut body, profile, status.as_u16(), &t) {
            REFUSED.lock().unwrap().entry(asked.clone()).or_default().push((status.as_u16(), t));
            continue;
        }
        let detail: String = t.chars().take(300).collect();
        if out_of_credit(status.as_u16(), &t) {
            return Err(format!("Your {} account is out of credit. Add credit there, or pick another model.", profile.provider.label()));
        }
        if let Some(secs) = openai::wait_seconds(&t).filter(|_| status.as_u16() == 429) {
            // A few seconds: wait rather than make the user ask again.
            if secs <= 5 && waits < 2 {
                waits += 1;
                tokio::time::sleep(Duration::from_secs(secs)).await;
                continue;
            }
            let wait = if secs == 1 { "a second".into() } else if secs < 120 { format!("{secs} seconds") } else { format!("{} minutes", secs.div_ceil(60)) };
            return Err(format!("You've reached your {} plan's limit for this model. Try again in {wait}, or pick another model.", profile.provider.label()));
        }
        if openai::too_large(&t) {
            return Err(format!("This is more than your {} plan allows at once for this model. Pick another model, or send less.", profile.provider.label()));
        }
        let hint = match status.as_u16() {
            401 | 403 => format!("{} rejected the key.", profile.provider.label()),
            404 => format!("{} doesn't know the model '{}'.", profile.provider.label(), profile.model),
            429 => format!("{} is limiting requests. Try again shortly.", profile.provider.label()),
            _ => format!("{} returned an error.", profile.provider.label()),
        };
        return Err(format!("{hint} ({status}: {detail})"));
    };
    on_event(AiEvent::Model(format!("{} · {}", profile.provider.label(), profile.model)));
    let mut parser = SseParser::new();
    let mut calls = openai::ToolCalls::default();
    let mut thoughts = openai::Thoughts::default();
    let mut text = String::new();
    let mut stop = String::from("end_turn");
    let mut bytes = resp.bytes_stream();
    'outer: while let Some(chunk) = bytes.next().await {
        let chunk = chunk.map_err(|e| format!("The answer stream broke off: {e}"))?;
        for ev in parser.push(&chunk) {
            calls.push(&ev.data);
            match openai::decode_data(&ev.data) {
                Ok(Some(t)) => {
                    let t = thoughts.push(&t);
                    if !t.is_empty() {
                        text.push_str(&t);
                        on_event(AiEvent::Text(t));
                    }
                }
                Ok(None) => {}
                // Groq notices only now that a tool call came out garbled.
                Err(reason) if web.offer && text.is_empty() && reason.starts_with("error: ") && openai::refuses_tools(400, &reason) => {
                    return Ok(Turn { no_tools: true, ..Turn::default() });
                }
                Err(reason) if reason.starts_with("error: ") => return Err(reason[7..].to_string()),
                Err(reason) => {
                    stop = reason;
                    break 'outer;
                }
            }
        }
    }
    let rest = thoughts.finish();
    if !rest.is_empty() {
        text.push_str(&rest);
        on_event(AiEvent::Text(rest));
    }
    if shortened && stop == "max_tokens" {
        stop = "plan_limit".into();
    }
    Ok(Turn { text, stop, searches: calls.queries(), no_tools: false })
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
            efforts: None,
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
                let mut found = models::parse_model_list(provider, &body);
                if provider == Provider::Ollama {
                    ask_ollama_about(client, &base, &mut found).await;
                }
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

/// Learns from Ollama which of its models think, and how.
async fn ask_ollama_about(client: &reqwest::Client, base: &str, found: &mut [Profile]) {
    let url = format!("{}/api/show", base.trim_end_matches("/v1"));
    let asks = found.iter().map(|p| {
        let ask = client.post(&url).timeout(Duration::from_secs(3)).json(&serde_json::json!({ "model": p.model }));
        async move { ask.send().await.ok()?.json::<Value>().await.ok() }
    });
    let shown = futures_util::future::join_all(asks).await;
    for (p, show) in found.iter_mut().zip(shown) {
        p.efforts = show.as_ref().and_then(effort::from_ollama);
    }
}

/// Whether a service refused because there's no money left, which waiting
/// doesn't fix. OpenAI sends the same code as for too many requests.
pub fn out_of_credit(status: u16, body: &str) -> bool {
    status == 402 || (status == 429 && ["insufficient_quota", "credit_balance", "billing_hard_limit"].iter().any(|s| body.contains(s)))
}

#[cfg(test)]
mod tests {
    #[test]
    fn no_credit_is_not_a_rate_limit() {
        assert!(super::out_of_credit(429, r#"{"error":{"type":"insufficient_quota"}}"#));
        assert!(super::out_of_credit(402, ""));
        assert!(!super::out_of_credit(429, r#"{"error":{"type":"requests","code":"rate_limit_exceeded"}}"#));
        assert!(!super::out_of_credit(500, "insufficient_quota"));
    }

    use super::*;
    use std::io::{Read, Write};

    /// A model server on this computer that answers once with these pieces.
    /// `drop` ends the connection before the answer is finished. Returns its
    /// address and the request it got.
    fn serve(pieces: &[&str], drop: bool) -> (String, std::thread::JoinHandle<String>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        let mut body: String = pieces.iter().map(|p| format!("data: {}\n\n", serde_json::json!({"choices": [{"delta": {"content": p}}]}))).collect();
        if !drop {
            body.push_str("data: [DONE]\n\n");
        }
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let got = read_request(&mut s);
            let promised = body.len() + if drop { 100 } else { 0 };
            write!(s, "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncontent-length: {promised}\r\nconnection: close\r\n\r\n{body}").unwrap();
            got
        });
        (url, server)
    }

    fn read_request(s: &mut std::net::TcpStream) -> String {
        let (mut got, mut buf) = (Vec::new(), [0u8; 65536]);
        loop {
            let n = s.read(&mut buf).unwrap();
            got.extend_from_slice(&buf[..n]);
            let text = String::from_utf8_lossy(&got).to_string();
            if let Some((head, rest)) = text.split_once("\r\n\r\n") {
                let len = head.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length: ").and_then(|v| v.parse::<usize>().ok())).unwrap_or(0);
                if rest.len() >= len || n == 0 {
                    return text;
                }
            }
        }
    }

    /// Groq's free plan refuses long answers from some models outright.
    #[tokio::test]
    async fn asks_for_a_shorter_answer_when_the_plan_allows_no_more() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let refusal = r#"{"error":{"message":"Request too large for model `m` on output tokens per minute (OTPM): Limit 1000, Requested 3675."}}"#;
            let answer = "data: {\"choices\":[{\"delta\":{\"content\":\"Hi.\"}}]}\n\ndata: {\"choices\":[{\"delta\":{},\"finish_reason\":\"length\"}]}\n\n";
            let wait = r#"{"error":{"message":"Rate limit reached for model `m`: Limit 1000, Used 990. Please try again in 420ms."}}"#;
            [("429 Too Many Requests", refusal), ("429 Too Many Requests", wait), ("200 OK", answer)].map(|(status, body)| {
                let (mut s, _) = listener.accept().unwrap();
                let got = read_request(&mut s);
                write!(s, "HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()).unwrap();
                serde_json::from_str::<serde_json::Value>(got.split_once("\r\n\r\n").unwrap().1).unwrap()["max_tokens"].as_u64().unwrap()
            })
        });
        let mut cfg = Config::default();
        cfg.providers.custom_url = url;
        let profile = omarchly_core::models::resolve(&cfg, "custom:m").unwrap();
        let (secrets, creds) = (Secrets::default(), Mutex::new(CredentialCache::default()));
        let r = stream(&http_client(), &cfg, &profile, &secrets, &creds, &request("s", "hi", false), &mut |_| {}).await.unwrap();
        assert_eq!((r.text.as_str(), r.stop.as_str()), ("Hi.", "plan_limit"));
        assert_eq!(server.join().unwrap(), [cfg.ai.max_tokens as u64, 1000, 1000]);
    }

    /// A server on this computer that gives these replies in turn. Returns
    /// its address and the JSON bodies it was sent.
    fn replies(list: Vec<(&'static str, String)>) -> (String, std::thread::JoinHandle<Vec<serde_json::Value>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            list.into_iter()
                .map(|(status, body)| {
                    let (mut s, _) = listener.accept().unwrap();
                    let got = read_request(&mut s);
                    write!(s, "HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()).unwrap();
                    serde_json::from_str(got.split_once("\r\n\r\n").unwrap().1).unwrap()
                })
                .collect()
        });
        (url, server)
    }

    fn says(text: &str) -> String {
        format!("data: {}\n\ndata: [DONE]\n\n", serde_json::json!({"choices": [{"delta": {"content": text}}]}))
    }

    async fn asked_on_the_web(model: String, search: String) -> (AiResult, Vec<String>) {
        let mut cfg = Config::default();
        cfg.providers.custom_url = model;
        cfg.assistant.web_search_url = search;
        let profile = omarchly_core::models::resolve(&cfg, "custom:m").unwrap();
        let (secrets, creds) = (Secrets::default(), Mutex::new(CredentialCache::default()));
        let mut searched = Vec::new();
        let req = AiRequest { web: true, ..request("SYS", "Which Airflow is newest?", true) };
        let r = stream(&http_client(), &cfg, &profile, &secrets, &creds, &req, &mut |ev| {
            if let AiEvent::Search(q) = ev {
                searched.push(q);
            }
        })
        .await
        .unwrap();
        (r, searched)
    }

    #[tokio::test]
    async fn searches_the_web_and_answers_from_it() {
        let call = serde_json::json!({"choices": [{"delta": {"tool_calls": [{"index": 0, "id": "a", "function": {"name": "web_search", "arguments": "{\"query\":\"newest Airflow\"}"}}]}, "finish_reason": "tool_calls"}]});
        let (model, asked) = replies(vec![("200 OK", format!("data: {call}\n\n")), ("200 OK", says("It's 3.4.1."))]);
        let page = serde_json::json!({"result": {"content": [{"type": "text", "text": "Title: Releases\nURL: https://airflow.example/r\nHighlights:\nAirflow 3.4.1 is out."}]}});
        let (search, looked_up) = replies(vec![("200 OK", page.to_string())]);
        let (r, searched) = asked_on_the_web(model, search).await;
        assert_eq!(r.text, "It's 3.4.1.\n\nSearched the web: [airflow.example](https://airflow.example/r)");
        assert_eq!(searched, ["newest Airflow"]);
        let asked = asked.join().unwrap();
        assert!(asked[0]["messages"][0]["content"].as_str().unwrap().contains("web_search tool"));
        assert!(asked[1]["messages"][1]["content"].as_str().unwrap().contains("Airflow 3.4.1 is out."));
        // Only the query goes to the search service.
        assert_eq!(looked_up.join().unwrap()[0]["params"]["arguments"]["query"], "newest Airflow");
    }

    #[tokio::test]
    async fn a_refused_effort_is_left_out_from_then_on() {
        let done = || "data: {\"choices\":[{\"delta\":{\"content\":\"Hi.\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n".to_string();
        let no = |what: &str| format!("{{\"error\":{{\"message\":\"{what}\"}}}}");
        let (url, server) = replies(vec![
            ("400 Bad Request", no("'reasoning_effort' does not support 'high'. Supported values are: 'low' and 'medium'.")),
            ("200 OK", done()),
            ("200 OK", done()),
        ]);
        let mut cfg = Config::default();
        cfg.providers.custom_url = url;
        let profile = models::resolve(&cfg, "custom:picky").unwrap();
        let creds = Mutex::new(CredentialCache::default());
        let mut req = request("s", "hi", false);
        req.effort = "high".into();
        for _ in 0..2 {
            let r = stream(&http_client(), &cfg, &profile, &Secrets::default(), &creds, &req, &mut |_| {}).await.unwrap();
            assert_eq!(r.text, "Hi.");
        }
        let sent: Vec<String> = server.join().unwrap().iter().map(|b| b["reasoning_effort"].as_str().unwrap_or("").to_string()).collect();
        assert_eq!(sent, ["high", "medium", "medium"]);
    }

    #[tokio::test]
    async fn a_model_without_tools_still_answers() {
        let refusal = r#"{"error":{"message":"m does not support tools"}}"#.to_string();
        let (model, asked) = replies(vec![("400 Bad Request", refusal), ("200 OK", says("Not sure."))]);
        let (r, searched) = asked_on_the_web(model, "http://127.0.0.1:9".into()).await;
        assert_eq!((r.text.as_str(), searched.len()), ("Not sure.", 0));
        let asked = asked.join().unwrap();
        assert!(asked[1].get("tools").is_none());
        let system = asked[1]["messages"][0]["content"].as_str().unwrap();
        assert!(system.starts_with("SYS") && system.contains(humanize::PROMPT) && !system.contains("web_search"));
    }

    fn request(system: &str, user: &str, humanize: bool) -> AiRequest {
        AiRequest { system: system.into(), history: Vec::new(), user_text: user.into(), image: None, effort: "low".into(), think: false, files: Vec::new(), files_intro: String::new(), code_execution: false, humanize, web: false }
    }

    async fn ask_once(pieces: &[&str], drop: bool, humanize: bool) -> (Result<AiResult, String>, String, String) {
        let (url, server) = serve(pieces, drop);
        let mut cfg = Config::default();
        cfg.providers.custom_url = url;
        let profile = models::resolve(&cfg, "custom:test").unwrap();
        let mut shown = String::new();
        let mut on_event = |ev| {
            if let AiEvent::Text(t) = ev {
                shown.push_str(&t);
            }
        };
        let creds = Mutex::new(CredentialCache::default());
        let r = stream(&http_client(), &cfg, &profile, &Secrets::default(), &creds, &request("Be brief.", "Hi", humanize), &mut on_event).await;
        (r, shown, server.join().unwrap())
    }

    const PIECES: &[&str] = &["Great ques", "tion! The cache ", "\u{2014} which we util", "ize \u{2014} is small in order", " to"];

    #[tokio::test]
    async fn humanize_wraps_what_is_shown_and_saved() {
        let (r, shown, sent) = ask_once(PIECES, false, true).await;
        assert_eq!(shown, "The cache, which we use, is small to");
        assert_eq!(r.unwrap().text, shown);
        assert!(sent.contains("Be brief.") && sent.contains("Sound like a person, not like an AI"));
    }

    #[tokio::test]
    async fn humanize_off_leaves_the_answer_alone() {
        let (r, shown, sent) = ask_once(PIECES, false, false).await;
        assert_eq!(shown, PIECES.concat());
        assert_eq!(r.unwrap().text, shown);
        assert!(!sent.contains("Sound like a person"));
    }

    #[tokio::test]
    async fn a_dropped_connection_still_shows_everything_that_arrived() {
        let (r, shown, _) = ask_once(PIECES, true, true).await;
        assert!(r.is_err());
        assert_eq!(shown, "The cache, which we use, is small to");
        // Nothing arrived: nothing is shown, so the engine may try again.
        let (r, shown, _) = ask_once(&[], true, true).await;
        assert!(r.is_err() && shown.is_empty());
    }

    /// Asks a real model the same questions with Humanize off and on, using
    /// your saved key, and writes the answers as JSON lines. Not part of the
    /// normal tests:
    /// `OMARCHLY_EVAL_MODEL=groq:<id> OMARCHLY_EVAL_OUT=out.jsonl cargo test -p omarchly humanize_eval -- --ignored`
    #[tokio::test]
    #[ignore = "asks a real model with your key"]
    async fn humanize_eval() {
        use omarchly_core::prompts::{self, Action};
        const QUESTIONS: &[&str] = &[
            "What should I say if they ask why our Q3 revenue fell 12% to $4.2M while churn stayed at 3.1%?",
            "Explain what a database index is and when not to use one.",
            "Compare Kafka and RabbitMQ for a team of 5 that sends 2,000 messages a second.",
            "They asked how I handle disagreement with a colleague. What should I say?",
            "Write a Python function that returns the second largest number in a list, and say how it works.",
            "Why is remote work good for a small company?",
            "How do I explain to a client that the launch moves from 14 March to 2 April?",
            "What are the pros and cons of microservices?",
            "Summarize what CAP theorem means for a payments system.",
            "Give me a closing line for a sales call about a $49 a month plan.",
        ];
        let model = std::env::var("OMARCHLY_EVAL_MODEL").expect("set OMARCHLY_EVAL_MODEL");
        let mut out = std::fs::File::create(std::env::var("OMARCHLY_EVAL_OUT").expect("set OMARCHLY_EVAL_OUT")).unwrap();
        let (mut cfg, secrets) = (Config::default(), crate::paths::load_secrets());
        // Free plans count this towards the limit per minute.
        cfg.ai.max_tokens = 900;
        let profile = models::resolve(&cfg, &model).unwrap();
        let system = prompts::system_prompt(&prompts::find_mode("meeting", &[]), &prompts::find_personality("default", &[]), &[], "", "");
        let (client, creds) = (http_client(), Mutex::new(CredentialCache::default()));
        let mut waits = 40;
        // Your own questions, one per line, instead of these.
        let own = std::env::var("OMARCHLY_EVAL_QUESTIONS").ok().map(|f| std::fs::read_to_string(f).unwrap());
        let questions: Vec<&str> = own.as_deref().map(|t| t.lines().filter(|l| !l.trim().is_empty()).collect()).unwrap_or_else(|| QUESTIONS.to_vec());
        for q in questions {
            for humanize in [false, true] {
                let req = request(&system, &prompts::user_message(&Action::Ask(q.to_string()), "", false, &[]), humanize);
                // Wait out a limit per minute.
                let (text, error, first, total) = loop {
                    let start = std::time::Instant::now();
                    let mut first = None;
                    let mut on_event = |ev| {
                        if matches!(ev, AiEvent::Text(_)) {
                            first.get_or_insert(start.elapsed().as_millis() as u64);
                        }
                    };
                    let r = stream(&client, &cfg, &profile, &secrets, &creds, &req, &mut on_event).await;
                    let total = start.elapsed().as_millis() as u64;
                    match r {
                        Ok(r) => break (r.text, None, first, total),
                        Err(e) if (e.contains("429") || e.contains("Try again in")) && waits > 0 => {
                            waits -= 1;
                            eprintln!("waiting: {e}");
                            tokio::time::sleep(Duration::from_secs(12)).await;
                        }
                        Err(e) => break (String::new(), Some(e), first, total),
                    }
                };
                let line = serde_json::json!({"q": q, "humanize": humanize, "first_ms": first, "total_ms": total, "text": text, "error": error});
                writeln!(out, "{line}").unwrap();
                tokio::time::sleep(Duration::from_millis(1200)).await;
            }
        }
    }
}
