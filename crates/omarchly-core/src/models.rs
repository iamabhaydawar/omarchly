//! Model choice: providers, the models in the menu, and how a reference such
//! as `ollama:llama3.2` or a `[[models]]` name becomes a request target.

use crate::config::{Config, ModelEntry, ProvidersConfig, Secrets};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Provider {
    #[default]
    Anthropic,
    Openai,
    Gemini,
    Xai,
    Deepseek,
    Mistral,
    Openrouter,
    Groq,
    Ollama,
    Lmstudio,
    /// Any server with an OpenAI-style `/chat/completions` (vLLM, llama.cpp, ...).
    Custom,
}

/// Every provider, in menu order. A provider added here shows up in the
/// model picker, discovery, the doctor and Settings' key list on its own.
pub const ALL_PROVIDERS: [Provider; 11] = [
    Provider::Anthropic,
    Provider::Openai,
    Provider::Gemini,
    Provider::Xai,
    Provider::Deepseek,
    Provider::Mistral,
    Provider::Openrouter,
    Provider::Groq,
    Provider::Ollama,
    Provider::Lmstudio,
    Provider::Custom,
];

impl Provider {
    pub fn id(self) -> &'static str {
        match self {
            Provider::Anthropic => "anthropic",
            Provider::Openai => "openai",
            Provider::Gemini => "gemini",
            Provider::Xai => "xai",
            Provider::Deepseek => "deepseek",
            Provider::Mistral => "mistral",
            Provider::Openrouter => "openrouter",
            Provider::Groq => "groq",
            Provider::Ollama => "ollama",
            Provider::Lmstudio => "lmstudio",
            Provider::Custom => "custom",
        }
    }

    pub fn from_id(s: &str) -> Option<Provider> {
        ALL_PROVIDERS.into_iter().find(|p| p.id() == s.trim().to_ascii_lowercase())
    }

    pub fn label(self) -> &'static str {
        match self {
            Provider::Anthropic => "Claude",
            Provider::Openai => "OpenAI",
            Provider::Gemini => "Gemini",
            Provider::Xai => "xAI",
            Provider::Deepseek => "DeepSeek",
            Provider::Mistral => "Mistral",
            Provider::Openrouter => "OpenRouter",
            Provider::Groq => "Groq",
            Provider::Ollama => "Ollama",
            Provider::Lmstudio => "LM Studio",
            Provider::Custom => "Custom",
        }
    }

    /// Other names people search for it by: its company, its models' family.
    pub fn aliases(self) -> &'static [&'static str] {
        match self {
            Provider::Anthropic => &["anthropic", "claude"],
            Provider::Openai => &["openai", "gpt", "chatgpt"],
            Provider::Gemini => &["google", "gemini", "gemma"],
            Provider::Xai => &["xai", "x ai", "grok"],
            Provider::Deepseek => &["deepseek"],
            Provider::Mistral => &["mistral ai", "codestral", "magistral", "pixtral"],
            Provider::Openrouter => &["openrouter"],
            Provider::Groq => &["groq"],
            Provider::Ollama => &["ollama", "local"],
            Provider::Lmstudio => &["lmstudio", "lm studio", "local"],
            Provider::Custom => &["custom", "openai compatible", "vllm", "llama cpp"],
        }
    }

    /// Runs on this machine: no key, and short connection timeouts.
    pub fn is_local(self) -> bool {
        matches!(self, Provider::Ollama | Provider::Lmstudio)
    }

    /// A cloud API that can't be used without a key.
    pub fn needs_key(self) -> bool {
        !matches!(self, Provider::Anthropic | Provider::Ollama | Provider::Lmstudio | Provider::Custom)
    }

    /// The API base URL (for OpenAI-style providers, the one ending in /v1).
    pub fn base_url(self, p: &ProvidersConfig) -> String {
        let url = match self {
            Provider::Anthropic => "https://api.anthropic.com",
            Provider::Openai => "https://api.openai.com/v1",
            Provider::Gemini => "https://generativelanguage.googleapis.com/v1beta/openai",
            Provider::Xai => "https://api.x.ai/v1",
            Provider::Deepseek => "https://api.deepseek.com/v1",
            Provider::Mistral => "https://api.mistral.ai/v1",
            Provider::Openrouter => "https://openrouter.ai/api/v1",
            Provider::Groq => "https://api.groq.com/openai/v1",
            Provider::Ollama => p.ollama_url.as_str(),
            Provider::Lmstudio => p.lmstudio_url.as_str(),
            Provider::Custom => p.custom_url.as_str(),
        };
        url.trim().trim_end_matches('/').to_string()
    }

    /// The environment variable read when no key is saved in Settings.
    pub fn key_env(self) -> &'static str {
        match self {
            Provider::Anthropic => "ANTHROPIC_API_KEY",
            Provider::Openai => "OPENAI_API_KEY",
            Provider::Gemini => "GEMINI_API_KEY",
            Provider::Xai => "XAI_API_KEY",
            Provider::Deepseek => "DEEPSEEK_API_KEY",
            Provider::Mistral => "MISTRAL_API_KEY",
            Provider::Openrouter => "OPENROUTER_API_KEY",
            Provider::Groq => "GROQ_API_KEY",
            Provider::Custom => "OMARCHLY_CUSTOM_API_KEY",
            Provider::Ollama | Provider::Lmstudio => "",
        }
    }

    /// The key saved in Settings, if any.
    pub fn saved_key(self, s: &Secrets) -> &str {
        match self {
            Provider::Anthropic => s.anthropic_api_key.trim(),
            Provider::Openai => s.openai_api_key.trim(),
            Provider::Gemini => s.gemini_api_key.trim(),
            Provider::Xai => s.xai_api_key.trim(),
            Provider::Deepseek => s.deepseek_api_key.trim(),
            Provider::Mistral => s.mistral_api_key.trim(),
            Provider::Openrouter => s.openrouter_api_key.trim(),
            Provider::Groq => s.groq_api_key.trim(),
            Provider::Custom => s.custom_api_key.trim(),
            Provider::Ollama | Provider::Lmstudio => "",
        }
    }

    /// Where Settings saves its key; `None` for one that takes no key.
    pub fn key_slot(self, s: &mut Secrets) -> Option<&mut String> {
        match self {
            Provider::Anthropic => Some(&mut s.anthropic_api_key),
            Provider::Openai => Some(&mut s.openai_api_key),
            Provider::Gemini => Some(&mut s.gemini_api_key),
            Provider::Xai => Some(&mut s.xai_api_key),
            Provider::Deepseek => Some(&mut s.deepseek_api_key),
            Provider::Mistral => Some(&mut s.mistral_api_key),
            Provider::Openrouter => Some(&mut s.openrouter_api_key),
            Provider::Groq => Some(&mut s.groq_api_key),
            Provider::Custom => Some(&mut s.custom_api_key),
            Provider::Ollama | Provider::Lmstudio => None,
        }
    }
}

/// One model the overlay can answer with.
#[derive(Debug, Clone, PartialEq)]
pub struct Profile {
    /// What config and the CLI use: a `[[models]]` name or `provider:model`.
    pub reference: String,
    /// What the menu shows.
    pub label: String,
    pub provider: Provider,
    pub model: String,
    /// Overrides the provider's URL.
    pub base_url: Option<String>,
    /// Overrides the provider's key variable.
    pub key_env: Option<String>,
    pub vision: bool,
    /// The effort levels it takes, where its provider says (`effort`).
    pub efforts: Option<Vec<String>>,
}

impl Profile {
    pub fn is_claude(&self) -> bool {
        self.provider == Provider::Anthropic
    }

    pub fn base_url(&self, p: &ProvidersConfig) -> String {
        match &self.base_url {
            Some(u) if !u.trim().is_empty() => u.trim().trim_end_matches('/').to_string(),
            _ => self.provider.base_url(p),
        }
    }
}

/// Built-in Claude models, shown even before discovery runs.
pub const CLAUDE_MODELS: [&str; 3] = ["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5"];

/// Claude models that take the server-side refusal fallback.
pub fn claude_supports_fallbacks(model: &str) -> bool {
    ["claude-fable-5-2", "claude-fable-5-1", "claude-opus-5-5", "claude-opus-5", "claude-sonnet-5-5"]
        .iter()
        .any(|m| model == *m || model.starts_with(&format!("{m}-")))
}

/// Claude models with fast mode (`speed: "fast"`).
pub fn claude_supports_fast(model: &str) -> bool {
    model.starts_with("claude-opus-5-5") || model.starts_with("claude-fable-5-2") || model.starts_with("claude-mythos-5-2")
}

/// A guess at whether a model accepts images, from its name.
pub fn guess_vision(provider: Provider, model: &str) -> bool {
    let m = model.to_ascii_lowercase();
    match provider {
        Provider::Anthropic | Provider::Gemini => true,
        Provider::Openai => !(m.starts_with("gpt-3.5") || m.contains("instruct") || m.starts_with("o1-mini") || m.starts_with("o3-mini")),
        _ => ["vision", "llava", "-vl", "vl:", "gemma3", "gemma-3", "llama4", "llama-4", "grok-4", "mistral-medium", "mistral-small", "minicpm-v", "moondream", "pixtral", "qwen2.5vl", "qwen3-vl", "qwen3.5", "mistral-small3", "granite3.2-vision", "bakllava"]
            .iter()
            .any(|k| m.contains(k)),
    }
}

fn adhoc(reference: &str, provider: Provider, model: &str) -> Profile {
    Profile {
        reference: reference.to_string(),
        label: format!("{} · {}", provider.label(), model),
        provider,
        model: model.to_string(),
        base_url: None,
        key_env: None,
        vision: guess_vision(provider, model),
        efforts: None,
    }
}

pub fn reference_of(provider: Provider, model: &str) -> String {
    format!("{}:{}", provider.id(), model)
}

fn from_entry(e: &ModelEntry) -> Option<Profile> {
    let provider = Provider::from_id(&e.provider)?;
    if e.name.trim().is_empty() || e.model.trim().is_empty() {
        return None;
    }
    Some(Profile {
        reference: e.name.trim().to_string(),
        label: e.name.trim().to_string(),
        provider,
        model: e.model.trim().to_string(),
        base_url: Some(e.base_url.clone()).filter(|u| !u.trim().is_empty()),
        key_env: Some(e.api_key_env.clone()).filter(|k| !k.trim().is_empty()),
        vision: e.vision.unwrap_or_else(|| guess_vision(provider, &e.model)),
        efforts: None,
    })
}

/// Finds a model by reference: a `[[models]]` name, `provider:model`, or a
/// bare Claude model id.
pub fn resolve(cfg: &Config, reference: &str) -> Result<Profile, String> {
    let r = reference.trim();
    if let Some(p) = cfg.models.iter().filter_map(from_entry).find(|p| p.reference == r) {
        return Ok(p);
    }
    if let Some((prov, model)) = r.split_once(':') {
        if let Some(provider) = Provider::from_id(prov) {
            if !model.trim().is_empty() {
                return Ok(adhoc(r, provider, model.trim()));
            }
        }
    }
    if r.starts_with("claude-") {
        return Ok(adhoc(&reference_of(Provider::Anthropic, r), Provider::Anthropic, r));
    }
    Err(format!(
        "Unknown model '{r}'. Use a [[models]] name or provider:model, such as anthropic:claude-opus-5-5 or ollama:llama3.2."
    ))
}

/// The menu: your `[[models]]`, the built-in Claude models, then models
/// found on each provider, without duplicates.
pub fn menu(cfg: &Config, discovered: &[Profile]) -> Vec<Profile> {
    let mut out: Vec<Profile> = cfg.models.iter().filter_map(from_entry).collect();
    let push = |p: Profile, out: &mut Vec<Profile>| {
        if !out.iter().any(|q| q.reference == p.reference || (q.provider == p.provider && q.model == p.model)) {
            out.push(p);
        }
    };
    for m in CLAUDE_MODELS {
        push(adhoc(&reference_of(Provider::Anthropic, m), Provider::Anthropic, m), &mut out);
    }
    for p in discovered {
        push(p.clone(), &mut out);
    }
    // The chosen models stay in the menu even if discovery didn't list them.
    for r in [&cfg.ai.fast_model, &cfg.ai.reasoning_model] {
        if let Ok(p) = resolve(cfg, r) {
            push(p, &mut out);
        }
    }
    out
}

/// Models that can't hold a conversation (embeddings, speech, images...).
fn is_chat_model(id: &str) -> bool {
    let m = id.to_ascii_lowercase();
    ![
        "embed", "tts", "whisper", "dall-e", "moderation", "transcribe", "realtime", "audio", "gpt-image", "imagen", "veo",
        "davinci", "babbage", "search", "aqa", "rerank", "sora", "computer-use", "guard", "ocr", "playai", "orpheus",
    ]
    .iter()
    .any(|k| m.contains(k))
}

/// Parses a provider's model list (`GET /v1/models`): OpenAI-style
/// `{"data":[{"id":...}]}` for every provider, including Claude's.
pub fn parse_model_list(provider: Provider, body: &str) -> Vec<Profile> {
    let v: Value = match serde_json::from_str(body) {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };
    let items = v["data"].as_array().or_else(|| v["models"].as_array()).cloned().unwrap_or_default();
    let mut out: Vec<Profile> = items
        .iter()
        .filter_map(|item| {
            let id = item["id"].as_str().or_else(|| item["name"].as_str())?;
            let id = id.strip_prefix("models/").unwrap_or(id).to_string();
            if !is_chat_model(&id) {
                return None;
            }
            let mut p = adhoc(&reference_of(provider, &id), provider, &id);
            // OpenRouter says which models take images.
            if let Some(mods) = item["architecture"]["input_modalities"].as_array() {
                p.vision = mods.iter().any(|m| m == "image");
            }
            if provider == Provider::Openrouter {
                p.efforts = Some(crate::effort::from_openrouter(item));
            }
            if provider == Provider::Anthropic {
                if let Some(name) = item["display_name"].as_str() {
                    p.label = format!("Claude · {name}");
                }
            }
            Some(p)
        })
        .collect();
    out.sort_by(|a, b| a.model.cmp(&b.model));
    out.dedup_by(|a, b| a.model == b.model);
    out
}

/// Lowercase words: every run of letters and digits, so "Claude Opus 4.5",
/// "claude-opus-4-5" and "claude_opus_4.5" all read "claude opus 4 5".
pub fn search_words(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars().flat_map(char::to_lowercase) {
        if c.is_alphanumeric() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with(' ') {
            out.push(' ');
        }
    }
    out.trim_end().to_string()
}

/// Everything a model can be found by: what the menu shows, its reference
/// (`anthropic:claude-opus-4-5`), its model id, its provider's name and id,
/// and "local" or "cloud". Fields are kept apart by " | " so a phrase never
/// runs from the end of one into the start of the next.
pub fn search_text(p: &Profile) -> String {
    let place = if p.provider.is_local() || p.base_url.is_some() { "local" } else { "cloud" };
    let mut fields = vec![p.label.as_str(), &p.reference, &p.model, p.provider.label(), p.provider.id(), place];
    fields.extend(p.provider.aliases());
    fields.iter().map(|f| search_words(f)).collect::<Vec<_>>().join(" | ")
}

/// How well `query` matches a model, best first: the whole query at the
/// start of a word (0), anywhere (1), or each typed word, in any order, at
/// the start of a word (2). `None` doesn't match. Case and punctuation are
/// forgiven, so "opus 5.5", "Opus-5-5" and "5.5 opus" all find
/// `claude-opus-5-5`, and none of them finds Opus 4.5.
pub fn match_rank(p: &Profile, query: &str) -> Option<u8> {
    let whole = search_words(query);
    if whole.is_empty() {
        return Some(0);
    }
    let hay = format!(" {}", search_text(p));
    if hay.contains(&format!(" {whole}")) {
        Some(0)
    } else if hay.contains(&whole) {
        Some(1)
    } else if query.split_whitespace().map(search_words).filter(|w| !w.is_empty()).all(|w| hay.contains(&format!(" {w}"))) {
        Some(2)
    } else {
        None
    }
}

/// The menu positions that match `query`, best matches first and in menu
/// order within each rank. An empty query keeps the whole menu as it is.
pub fn search(menu: &[Profile], query: &str) -> Vec<usize> {
    let mut hits: Vec<(u8, usize)> = menu.iter().enumerate().filter_map(|(i, p)| match_rank(p, query).map(|r| (r, i))).collect();
    hits.sort();
    hits.into_iter().map(|(_, i)| i).collect()
}

/// How a provider stands, for the model picker and Settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// Its model list came back: this many chat models.
    Connected(usize),
    /// Set up (a key, or a URL) but not checked: discovery is off.
    Configured,
    /// Set up, but the model list failed: why.
    Disconnected(String),
    /// Nothing to connect with yet: what's missing.
    Unconfigured(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderInfo {
    pub provider: Provider,
    pub status: Status,
}

impl Status {
    pub fn is_connected(&self) -> bool {
        matches!(self, Status::Connected(_) | Status::Configured)
    }

    /// A few words for the picker and Settings.
    pub fn describe(&self) -> String {
        match self {
            Status::Connected(1) => "connected \u{b7} 1 model".into(),
            Status::Connected(n) => format!("connected \u{b7} {n} models"),
            Status::Configured => "set up".into(),
            Status::Disconnected(why) => format!("not reachable: {why}"),
            Status::Unconfigured(what) => format!("not set up: {what}"),
        }
    }
}

/// What a provider lacks before it can be used, if anything: a key for a
/// cloud API, a sign-in or key for Claude, a URL for a custom server.
pub fn missing_setup(provider: Provider, has_key: bool, has_url: bool, claude_signed_in: bool) -> Option<String> {
    match provider {
        Provider::Anthropic if !claude_signed_in => Some("sign in with `ant auth login` or add a key".into()),
        Provider::Custom if !has_url => Some("add a server URL in Settings".into()),
        p if p.needs_key() && !has_key => Some(format!("add a key in Settings or set {}", p.key_env())),
        _ => None,
    }
}

/// Status before discovery has run, from what's set up alone.
pub fn initial_status(provider: Provider, has_key: bool, has_url: bool, claude_signed_in: bool) -> Status {
    match missing_setup(provider, has_key, has_url, claude_signed_in) {
        Some(what) => Status::Unconfigured(what),
        None => Status::Configured,
    }
}

/// [`search`] within one provider, or every provider for `None`.
pub fn search_in(menu: &[Profile], query: &str, provider: Option<Provider>) -> Vec<usize> {
    search(menu, query).into_iter().filter(|&i| provider.is_none_or(|p| menu[i].provider == p)).collect()
}

/// The providers in the menu, in menu order, with how many models each has.
pub fn providers_in(menu: &[Profile]) -> Vec<(Provider, usize)> {
    let mut out: Vec<(Provider, usize)> = Vec::new();
    for p in menu {
        match out.iter_mut().find(|(q, _)| *q == p.provider) {
            Some((_, n)) => *n += 1,
            None => out.push((p.provider, 1)),
        }
    }
    out
}

/// A row in the model picker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    /// A model, by its position in the menu.
    Model(usize),
    /// A provider with no models in the menu: what it needs, and a way to
    /// Settings. It keeps every provider findable, set up or not.
    Setup(Provider),
}

/// Whether `query` names a provider: its name, id or an alias.
pub fn provider_matches(provider: Provider, query: &str) -> bool {
    let q = search_words(query);
    if q.is_empty() {
        return false;
    }
    let mut names = vec![provider.label(), provider.id()];
    names.extend(provider.aliases());
    let hay = format!(" {}", names.iter().map(|n| search_words(n)).collect::<Vec<_>>().join(" | "));
    hay.contains(&format!(" {q}")) || q.split(' ').all(|w| hay.contains(&format!(" {w}")))
}

/// The picker's rows: matching models, best first, then providers without
/// models that the search names (or the one picked), so a provider that
/// isn't set up is never just missing.
pub fn picker_entries(menu: &[Profile], providers: &[Provider], query: &str, filter: Option<Provider>) -> Vec<Entry> {
    let mut out: Vec<Entry> = search_in(menu, query, filter).into_iter().map(Entry::Model).collect();
    let has_models = |p: Provider| menu.iter().any(|m| m.provider == p);
    for &p in providers {
        if has_models(p) {
            continue;
        }
        let wanted = match filter {
            Some(f) => f == p,
            None => provider_matches(p, query),
        };
        if wanted && !out.contains(&Entry::Setup(p)) {
            out.push(Entry::Setup(p));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    fn menu_for_search() -> Vec<Profile> {
        let p = |reference: &str, label: &str, provider: Provider, model: &str| Profile {
            reference: reference.into(),
            label: label.into(),
            provider,
            model: model.into(),
            base_url: None,
            key_env: None,
            vision: true,
            efforts: None,
        };
        vec![
            p("anthropic:claude-opus-5-5", "Claude · claude-opus-5-5", Provider::Anthropic, "claude-opus-5-5"),
            p("anthropic:claude-sonnet-5-5", "Claude · claude-sonnet-5-5", Provider::Anthropic, "claude-sonnet-5-5"),
            p("anthropic:claude-opus-4-5-20251101", "Claude · Claude Opus 4.5", Provider::Anthropic, "claude-opus-4-5-20251101"),
            p("openai:gpt-5.2", "OpenAI · gpt-5.2", Provider::Openai, "gpt-5.2"),
            p("ollama:qwen3:32b", "Ollama · qwen3:32b", Provider::Ollama, "qwen3:32b"),
            p("lmstudio:gemma-4", "LM Studio · gemma-4", Provider::Lmstudio, "gemma-4"),
        ]
    }

    #[test]
    fn search_forgives_case_punctuation_and_order() {
        let m = menu_for_search();
        assert_eq!(search_words("Claude · Opus-4.5_x"), "claude opus 4 5 x");
        // The bug: labels mix "claude-opus-5-5" and "Claude Opus 4.5", and
        // the old dropdown search matched raw text, so these found nothing.
        assert_eq!(search(&m, "opus 5.5"), vec![0]);
        assert_eq!(search(&m, "Sonnet 5.5"), vec![1]);
        assert_eq!(search(&m, "5.5 opus"), vec![0]);
        assert_eq!(search(&m, "OPUS"), vec![0, 2]);
        assert_eq!(search(&m, "claude-opus-4-5"), vec![2]);
        assert_eq!(search(&m, "opus 4.5"), vec![2]);
    }

    #[test]
    fn search_by_provider_id_and_place() {
        let m = menu_for_search();
        assert_eq!(search(&m, "anthropic"), vec![0, 1, 2]);
        assert_eq!(search(&m, "claude"), vec![0, 1, 2]);
        assert_eq!(search(&m, "gpt 5.2"), vec![3]);
        assert_eq!(search(&m, "qwen3:32"), vec![4]);
        assert_eq!(search(&m, "lm studio"), vec![5]);
        assert_eq!(search(&m, "local"), vec![4, 5]);
        assert_eq!(search(&m, "cloud"), vec![0, 1, 2, 3]);
    }

    #[test]
    fn search_within_a_provider() {
        let m = menu_for_search();
        assert_eq!(providers_in(&m), vec![(Provider::Anthropic, 3), (Provider::Openai, 1), (Provider::Ollama, 1), (Provider::Lmstudio, 1)]);
        assert_eq!(search_in(&m, "", Some(Provider::Anthropic)), vec![0, 1, 2]);
        assert_eq!(search_in(&m, "opus", Some(Provider::Anthropic)), vec![0, 2]);
        assert!(search_in(&m, "opus", Some(Provider::Ollama)).is_empty());
        assert_eq!(search_in(&m, "local", None), vec![4, 5]);
        assert!(providers_in(&[]).is_empty());
    }

    #[test]
    fn every_provider_is_registered_once_with_its_details() {
        let ids: Vec<&str> = ALL_PROVIDERS.iter().map(|p| p.id()).collect();
        for want in ["anthropic", "openai", "gemini", "xai", "deepseek", "mistral", "openrouter", "groq", "ollama", "lmstudio", "custom"] {
            assert_eq!(ids.iter().filter(|i| **i == want).count(), 1, "{want}");
        }
        let cfg = ProvidersConfig::default();
        let mut secrets = Secrets::default();
        for p in ALL_PROVIDERS {
            assert_eq!(Provider::from_id(p.id()), Some(p));
            assert!(!p.label().is_empty() && !p.aliases().is_empty());
            if p != Provider::Custom {
                assert!(p.base_url(&cfg).starts_with("http"), "{p:?}");
            }
            // Every provider that needs a key has an environment variable and a slot in Settings.
            if p.needs_key() {
                assert!(!p.key_env().is_empty(), "{p:?}");
                *p.key_slot(&mut secrets).expect("slot") = format!("key-{}", p.id());
                assert_eq!(p.saved_key(&secrets), format!("key-{}", p.id()));
            }
        }
        assert!(Provider::Ollama.key_slot(&mut secrets).is_none());
        assert_eq!(resolve(&Config::default(), "xai:grok-4").unwrap().provider, Provider::Xai);
        assert_eq!(resolve(&Config::default(), "groq:llama-3.3-70b-versatile").unwrap().base_url(&cfg), "https://api.groq.com/openai/v1");
    }

    #[test]
    fn groq_list_keeps_chat_models_only() {
        let body = r#"{"data":[{"id":"openai/gpt-oss-120b"},{"id":"canopylabs/orpheus-v1-english"},{"id":"whisper-large-v3"},{"id":"meta-llama/llama-guard-4-12b"},{"id":"qwen/qwen3.8-27b"},{"id":"openai/gpt-oss-120b"}]}"#;
        let ids: Vec<String> = parse_model_list(Provider::Groq, body).into_iter().map(|p| p.reference).collect();
        assert_eq!(ids, vec!["groq:openai/gpt-oss-120b", "groq:qwen/qwen3.8-27b"]);
    }

    #[test]
    fn providers_found_by_alias_and_shown_when_not_set_up() {
        let m = menu_for_search();
        assert!(provider_matches(Provider::Xai, "grok"));
        assert!(provider_matches(Provider::Gemini, "Google"));
        assert!(provider_matches(Provider::Openai, "gpt"));
        assert!(provider_matches(Provider::Lmstudio, "lm studio"));
        assert!(!provider_matches(Provider::Mistral, "grok"));
        assert!(!provider_matches(Provider::Xai, ""));
        // "local" finds the local servers even when they list no models.
        assert_eq!(picker_entries(&[], &ALL_PROVIDERS, "local", None), vec![Entry::Setup(Provider::Ollama), Entry::Setup(Provider::Lmstudio)]);
        // "grok": no xAI models yet, so xAI shows as a provider to set up.
        assert_eq!(picker_entries(&m, &ALL_PROVIDERS, "grok", None), vec![Entry::Setup(Provider::Xai)]);
        // A provider with models shows its models, not a setup row.
        assert_eq!(picker_entries(&m, &ALL_PROVIDERS, "claude", None), vec![Entry::Model(0), Entry::Model(1), Entry::Model(2)]);
        // Picking a provider without models shows what it needs.
        assert_eq!(picker_entries(&m, &ALL_PROVIDERS, "", Some(Provider::Deepseek)), vec![Entry::Setup(Provider::Deepseek)]);
        // An empty search lists models only: the provider row shows the rest.
        assert_eq!(picker_entries(&m, &ALL_PROVIDERS, "", None).len(), m.len());
        // No duplicates, whatever the query.
        let e = picker_entries(&m, &[Provider::Xai, Provider::Xai], "grok", None);
        assert_eq!(e, vec![Entry::Setup(Provider::Xai)]);
    }

    #[test]
    fn provider_status_from_setup() {
        assert_eq!(initial_status(Provider::Groq, true, true, true), Status::Configured);
        assert!(matches!(initial_status(Provider::Groq, false, true, true), Status::Unconfigured(w) if w.contains("GROQ_API_KEY")));
        assert!(matches!(initial_status(Provider::Custom, false, false, true), Status::Unconfigured(w) if w.contains("URL")));
        assert_eq!(initial_status(Provider::Custom, false, true, true), Status::Configured);
        assert_eq!(initial_status(Provider::Ollama, false, true, true), Status::Configured);
        assert!(matches!(initial_status(Provider::Anthropic, false, true, false), Status::Unconfigured(w) if w.contains("ant auth login")));
        assert_eq!(Status::Connected(3).describe(), "connected \u{b7} 3 models");
        assert!(Status::Disconnected("401".into()).describe().contains("401"));
        assert!(!Status::Unconfigured("x".into()).is_connected());
    }

    #[test]
    fn search_empty_and_no_results() {
        let m = menu_for_search();
        assert_eq!(search(&m, ""), (0..m.len()).collect::<Vec<_>>());
        assert_eq!(search(&m, "  · - "), (0..m.len()).collect::<Vec<_>>());
        assert!(search(&m, "zzz").is_empty());
        assert!(search(&[], "opus").is_empty());
        assert_eq!(search(&m, "opus 4"), vec![2]);
        // Matches mid-word too, after the word-start matches.
        assert_eq!(search(&m, "pus 5"), vec![0]);
        assert_eq!(search(&m, "sonnet opus"), Vec::<usize>::new());
    }

    use super::*;

    #[test]
    fn resolves_references() {
        let mut cfg = Config::default();
        cfg.models.push(ModelEntry {
            name: "Work GPU".into(),
            provider: "custom".into(),
            model: "qwen3-32b".into(),
            base_url: "http://gpu.lan:8000/v1/".into(),
            ..Default::default()
        });
        let p = resolve(&cfg, "Work GPU").unwrap();
        assert_eq!(p.provider, Provider::Custom);
        assert_eq!(p.base_url(&cfg.providers), "http://gpu.lan:8000/v1");
        let o = resolve(&cfg, "ollama:llama3.2:3b").unwrap();
        assert_eq!((o.provider, o.model.as_str()), (Provider::Ollama, "llama3.2:3b"));
        assert_eq!(o.base_url(&cfg.providers), "http://localhost:11434/v1");
        assert!(!o.vision);
        assert!(resolve(&cfg, "ollama:gemma3:12b").unwrap().vision);
        assert!(resolve(&cfg, "ollama:qwen3.5:4b").unwrap().vision);
        assert!(!resolve(&cfg, "ollama:qwen3:4b").unwrap().vision);
        assert_eq!(resolve(&cfg, "claude-sonnet-5-5").unwrap().reference, "anthropic:claude-sonnet-5-5");
        assert!(resolve(&cfg, "nope").is_err());
    }

    #[test]
    fn menu_merges_without_duplicates() {
        let cfg = Config::default();
        let found = parse_model_list(
            Provider::Anthropic,
            r#"{"data":[{"id":"claude-opus-5-5","display_name":"Claude Opus 5.5"},{"id":"claude-fable-5-2","display_name":"Claude Fable 5.2"}]}"#,
        );
        let m = menu(&cfg, &found);
        assert_eq!(m.iter().filter(|p| p.model == "claude-opus-5-5").count(), 1);
        assert!(m.iter().any(|p| p.label == "Claude · Claude Fable 5.2"));
        assert_eq!(m[0].reference, "anthropic:claude-opus-5-5");
    }

    #[test]
    fn parses_provider_lists() {
        let openai = parse_model_list(Provider::Openai, r#"{"data":[{"id":"gpt-5"},{"id":"text-embedding-3-large"},{"id":"whisper-1"}]}"#);
        assert_eq!(openai.len(), 1);
        let gemini = parse_model_list(Provider::Gemini, r#"{"data":[{"id":"models/gemini-2.5-flash"}]}"#);
        assert_eq!(gemini[0].reference, "gemini:gemini-2.5-flash");
        let or = parse_model_list(
            Provider::Openrouter,
            r#"{"data":[{"id":"meta/llama-3.3-70b","architecture":{"input_modalities":["text"]}},{"id":"qwen/qwen-vl","architecture":{"input_modalities":["text","image"]}}]}"#,
        );
        assert!(!or[0].vision && or[1].vision);
        assert!(parse_model_list(Provider::Ollama, "not json").is_empty());
    }

    #[test]
    fn claude_feature_flags() {
        assert!(claude_supports_fallbacks("claude-opus-5-5"));
        assert!(!claude_supports_fallbacks("claude-haiku-5-5"));
        assert!(!claude_supports_fallbacks("claude-opus-4-8"));
        assert!(claude_supports_fast("claude-opus-5-5"));
        assert!(!claude_supports_fast("claude-sonnet-5-5"));
    }
}
