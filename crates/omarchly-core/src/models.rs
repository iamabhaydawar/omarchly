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
    Openrouter,
    Ollama,
    Lmstudio,
    /// Any server with an OpenAI-style `/chat/completions` (vLLM, llama.cpp, ...).
    Custom,
}

pub const ALL_PROVIDERS: [Provider; 7] = [
    Provider::Anthropic,
    Provider::Openai,
    Provider::Gemini,
    Provider::Openrouter,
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
            Provider::Openrouter => "openrouter",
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
            Provider::Openrouter => "OpenRouter",
            Provider::Ollama => "Ollama",
            Provider::Lmstudio => "LM Studio",
            Provider::Custom => "Custom",
        }
    }

    /// Runs on this machine: no key, and short connection timeouts.
    pub fn is_local(self) -> bool {
        matches!(self, Provider::Ollama | Provider::Lmstudio)
    }

    /// The API base URL (for OpenAI-style providers, the one ending in /v1).
    pub fn base_url(self, p: &ProvidersConfig) -> String {
        let url = match self {
            Provider::Anthropic => "https://api.anthropic.com",
            Provider::Openai => "https://api.openai.com/v1",
            Provider::Gemini => "https://generativelanguage.googleapis.com/v1beta/openai",
            Provider::Openrouter => "https://openrouter.ai/api/v1",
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
            Provider::Openrouter => "OPENROUTER_API_KEY",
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
            Provider::Openrouter => s.openrouter_api_key.trim(),
            Provider::Custom => s.custom_api_key.trim(),
            Provider::Ollama | Provider::Lmstudio => "",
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
        _ => ["vision", "llava", "-vl", "vl:", "gemma3", "gemma-3", "llama4", "minicpm-v", "moondream", "pixtral", "qwen2.5vl", "qwen3-vl", "mistral-small3", "granite3.2-vision", "bakllava"]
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
        "davinci", "babbage", "search", "aqa", "rerank", "sora", "computer-use",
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

#[cfg(test)]
mod tests {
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
