//! How hard a model thinks, and the faster service some providers sell.
//! Each provider has its own levels and its own way to ask for them; what
//! it isn't known to take isn't offered, and a refusal is worked around.

use crate::models::{claude_supports_fast, Profile, Provider};
use serde_json::{json, Value};

/// Leave it to the model (Ollama's: think only when Smart is on).
pub const AUTO: &str = "auto";

/// What an answer is for. Each has its own effort.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Use {
    Quick,
    /// Smart is on.
    Reasoning,
    Notes,
    /// Titles and briefs, which take no thought.
    Small,
}

/// From no thinking to the most. "on" is for models that only think or don't.
const ORDER: [(&str, i32); 8] = [("none", 0), ("minimal", 1), ("low", 2), ("medium", 3), ("on", 3), ("high", 4), ("xhigh", 5), ("max", 6)];

fn rank(level: &str) -> Option<i32> {
    ORDER.iter().find(|(l, _)| *l == level).map(|(_, r)| *r)
}

/// The levels a model takes, from its provider's documentation. Empty: it
/// has no such setting. `None`: unknown, such as a server of your own.
fn known(provider: Provider, model: &str) -> Option<&'static [&'static str]> {
    let m = model.to_ascii_lowercase();
    let starts = |names: &[&str]| names.iter().any(|n| m.starts_with(n));
    let has = |names: &[&str]| names.iter().any(|n| m.contains(n));
    Some(match provider {
        Provider::Anthropic if has(&["-4-6"]) => &["low", "medium", "high", "max"],
        Provider::Anthropic => &["low", "medium", "high", "xhigh", "max"],
        Provider::Openai if has(&["-chat", "instruct"]) => &[],
        Provider::Openai if starts(&["gpt-6"]) => &["low", "medium", "high", "xhigh"],
        Provider::Openai if starts(&["gpt-5.1"]) => &["none", "low", "medium", "high"],
        Provider::Openai if starts(&["gpt-5."]) => &["none", "low", "medium", "high", "xhigh"],
        Provider::Openai if starts(&["gpt-5"]) => &["minimal", "low", "medium", "high"],
        Provider::Openai if starts(&["o1", "o3", "o4"]) && !starts(&["o1-mini", "o1-preview"]) => &["low", "medium", "high"],
        Provider::Openai => &[],
        Provider::Gemini if starts(&["gemini-2.5-pro"]) => &["low", "medium", "high"],
        Provider::Gemini if starts(&["gemini-2.5"]) => &["none", "low", "medium", "high"],
        Provider::Gemini if starts(&["gemini-4-neon", "gemini-4-hydrogen", "gemini-helium"]) => &["low", "medium", "high", "xhigh"],
        Provider::Gemini if starts(&["gemini-3-flash", "gemini-3.1-flash-lite"]) => &["minimal", "low", "medium", "high"],
        Provider::Gemini if starts(&["gemini-3", "gemini-4"]) => &["low", "medium", "high"],
        Provider::Gemini => &[],
        Provider::Xai if starts(&["grok-5"]) => &["low", "medium", "high", "max"],
        Provider::Xai if starts(&["grok-4.6", "grok-4.7"]) => &["low", "medium", "high", "xhigh"],
        Provider::Xai if starts(&["grok-4.5"]) => &["low", "medium", "high"],
        Provider::Xai if starts(&["grok-4.3"]) => &["none", "low", "medium"],
        Provider::Xai => &[],
        Provider::Deepseek => &["none", "low", "high", "max"],
        Provider::Mistral if starts(&["mistral-small-2603", "mistral-small-latest", "mistral-medium-3-5", "mistral-medium-latest"]) => &["none", "high"],
        Provider::Mistral if starts(&["mistral-large-4"]) => &["low", "medium", "high"],
        Provider::Mistral if has(&["glm-5"]) => &["low", "high", "max"],
        Provider::Mistral => &[],
        Provider::Groq if has(&["qwen3.8"]) => &["none", "low", "medium", "high"],
        Provider::Groq if has(&["gpt-oss-20b", "gpt-oss-120b"]) => &["low", "medium", "high"],
        Provider::Groq if has(&["muse-spark"]) => &["low", "medium", "high", "xhigh"],
        Provider::Groq => &[],
        // It has a switch of its own for this.
        Provider::Lmstudio => &[],
        // These say so themselves (`from_ollama`, `from_openrouter`).
        Provider::Ollama | Provider::Openrouter | Provider::Custom => return None,
    })
}

/// The levels to choose from for a model, least first.
pub fn levels(p: &Profile) -> Vec<String> {
    match (&p.efforts, known(p.provider, &p.model)) {
        (Some(own), _) => own.clone(),
        (None, Some(k)) => k.iter().map(|l| l.to_string()).collect(),
        (None, None) if p.provider == Provider::Ollama => vec!["none".into(), "on".into()],
        (None, None) => ["low", "medium", "high"].map(String::from).to_vec(),
    }
}

/// The level nearest to `wanted`. Thinking is never turned off by this, only
/// by asking for it.
pub fn closest<S: AsRef<str>>(levels: &[S], wanted: &str) -> Option<String> {
    let want = rank(wanted)?;
    levels
        .iter()
        .map(AsRef::as_ref)
        .filter_map(|l| rank(l).map(|r| (l, r)))
        .filter(|(_, r)| *r > 0 || want == 0)
        .min_by_key(|(_, r)| ((r - want).abs(), *r))
        .map(|(l, _)| l.to_string())
}

fn in_order(mut found: Vec<String>) -> Vec<String> {
    found.retain(|l| rank(l).is_some());
    found.sort_by_key(|l| rank(l));
    found.dedup();
    found
}

/// What Ollama's `/api/show` says a model takes.
pub fn from_ollama(show: &Value) -> Option<Vec<String>> {
    let Some(values) = show["thinking"]["values"].as_array() else {
        // No word on thinking: an older Ollama, or a model that can't.
        let can = show["capabilities"].as_array()?.iter().any(|c| c == "thinking");
        return Some(if can { vec!["none".into(), "on".into()] } else { Vec::new() });
    };
    let found = values.iter().filter_map(|v| match v {
        Value::Bool(true) => Some("on".to_string()),
        Value::Bool(false) => Some("none".to_string()),
        v => v.as_str().map(str::to_string),
    });
    let found = in_order(found.collect());
    Some(if found == ["none"] { Vec::new() } else { found })
}

/// What OpenRouter's model list says a model takes.
pub fn from_openrouter(item: &Value) -> Vec<String> {
    let reasoning = &item["reasoning"];
    let mut found: Vec<String> = match reasoning.get("supported_efforts") {
        None => return Vec::new(),
        Some(Value::Null) => ["low", "medium", "high", "xhigh"].map(String::from).to_vec(),
        Some(v) => v.as_array().into_iter().flatten().filter_map(|l| l.as_str().map(str::to_string)).collect(),
    };
    if reasoning["mandatory"] == true {
        found.retain(|l| l != "none");
    } else {
        found.push("none".into());
    }
    in_order(found)
}

/// The level to ask for, if any. `smart`: Smart is on.
pub fn to_send(p: &Profile, wanted: &str, smart: bool) -> Option<String> {
    let wanted = wanted.trim();
    if rank(wanted).is_none() {
        // Small models on a laptop can think for a minute first.
        return (p.provider == Provider::Ollama && !smart).then(|| "none".into());
    }
    let level = match known(p.provider, &p.model) {
        Some(levels) => closest(levels, wanted)?,
        None => wanted.to_string(),
    };
    // Ollama reads any level as "on" for a model that only thinks or doesn't.
    Some(if level == "on" { "medium".into() } else { level })
}

/// Puts the level and the faster service into an OpenAI-style request.
pub fn apply(body: &mut Value, p: &Profile, level: Option<&str>, fast: bool) {
    if let Some(level) = level {
        if p.provider == Provider::Openrouter {
            body["reasoning"] = json!({ "effort": level });
        } else {
            body["reasoning_effort"] = json!(level);
        }
        // Otherwise its thoughts come as part of the answer.
        if p.provider == Provider::Groq && level != "none" && !p.model.contains("gpt-oss") {
            body["reasoning_format"] = json!("hidden");
        }
    }
    if fast && fast_note(p).is_some() {
        body["service_tier"] = json!("priority");
    }
}

/// Takes back what a service refused, or `false` if it was something else.
/// A level it does take, named in the refusal, goes in its place.
pub fn give_way(body: &mut Value, p: &Profile, status: u16, refusal: &str) -> bool {
    let said = refusal.to_ascii_lowercase();
    let Some(b) = body.as_object_mut().filter(|_| matches!(status, 400 | 403 | 404 | 422 | 500 | 501)) else { return false };
    if (said.contains("service_tier") || said.contains("service tier")) && b.remove("service_tier").is_some() {
        return true;
    }
    if !["reasoning", "effort", "thinking"].iter().any(|w| said.contains(w)) {
        return false;
    }
    let format = b.remove("reasoning_format");
    if format.is_some() && said.contains("reasoning_format") {
        return true;
    }
    let sent = b.remove("reasoning_effort").or_else(|| b.remove("reasoning").map(|r| r["effort"].clone()));
    let Some(sent) = sent.as_ref().and_then(Value::as_str) else { return format.is_some() };
    let named: Vec<&str> = ORDER.iter().map(|(l, _)| *l).filter(|l| *l != sent && *l != "on" && ['\'', '"', '`'].iter().any(|q| said.contains(&format!("{q}{l}{q}")))).collect();
    if let Some(level) = closest(&named, sent) {
        apply(body, p, Some(&level), false);
    }
    true
}

/// What a model's faster service costs; `None` if there isn't one to offer.
pub fn fast_note(p: &Profile) -> Option<&'static str> {
    let m = p.model.as_str();
    match p.provider {
        Provider::Anthropic => claude_supports_fast(m).then_some("Faster output at twice the price."),
        Provider::Openai => (m.starts_with("gpt-5") || m.starts_with("gpt-6")).then_some("Faster answers at a higher price (about twice), on the models OpenAI offers it for."),
        Provider::Xai => Some("Priority service at twice the price."),
        Provider::Gemini => m.starts_with("gemini-").then_some("Priority service at 75 to 100% more, on the models Google offers it for."),
        Provider::Openrouter => Some("Priority service at a higher price, on the models that have it."),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::models::resolve;

    fn model(reference: &str) -> Profile {
        resolve(&Config::default(), reference).unwrap()
    }

    #[test]
    fn offers_what_each_model_takes() {
        assert_eq!(levels(&model("groq:qwen/qwen3.8-27b")), ["none", "low", "medium", "high"]);
        assert_eq!(levels(&model("anthropic:claude-opus-5-5")).len(), 5);
        assert!(levels(&model("openai:gpt-4o")).is_empty());
        assert!(levels(&model("groq:llama-3.3-70b-versatile")).is_empty());
        assert_eq!(levels(&model("ollama:new")), ["none", "on"]);
        let said = |v| from_ollama(&v);
        assert_eq!(said(json!({"thinking": {"values": [false, true]}})).unwrap(), ["none", "on"]);
        assert_eq!(said(json!({"thinking": {"values": ["high", "low", "medium"]}})).unwrap(), ["low", "medium", "high"]);
        assert!(said(json!({"thinking": {"values": [false]}})).unwrap().is_empty());
        assert!(said(json!({"capabilities": ["completion"]})).unwrap().is_empty());
        assert!(said(json!({"error": "not found"})).is_none());
        assert_eq!(from_openrouter(&json!({"reasoning": {"supported_efforts": ["high", "low"], "mandatory": true}})), ["low", "high"]);
        assert_eq!(from_openrouter(&json!({"reasoning": {"supported_efforts": null, "mandatory": false}}))[0], "none");
        assert!(from_openrouter(&json!({"id": "x"})).is_empty());
    }

    #[test]
    fn asks_for_the_nearest_level() {
        let sent = |m: &str, level: &str, smart| to_send(&model(m), level, smart);
        // Left alone: only Ollama is told anything, as before.
        assert_eq!(sent("ollama:qwen3.5:4b", AUTO, false).as_deref(), Some("none"));
        assert_eq!(sent("ollama:qwen3.5:4b", AUTO, true), None);
        assert_eq!(sent("groq:qwen/qwen3.8-27b", AUTO, true), None);
        assert_eq!(sent("ollama:qwen3.5:4b", "on", false).as_deref(), Some("medium"));
        assert_eq!(sent("groq:openai/gpt-oss-120b", "max", true).as_deref(), Some("high"));
        // Can't be turned off, so as little as it allows.
        assert_eq!(sent("gemini:gemini-4-carbon", "none", false).as_deref(), Some("low"));
        // "low" never becomes "off".
        assert_eq!(sent("mistral:mistral-small-2603", "low", false).as_deref(), Some("high"));
        assert_eq!(sent("openai:gpt-4o", "high", true), None);
    }

    #[test]
    fn asks_each_provider_its_own_way() {
        let body = |m: &str, level: &str, fast| {
            let mut b = json!({});
            apply(&mut b, &model(m), Some(level), fast);
            b
        };
        assert_eq!(body("openrouter:a/b", "high", false), json!({"reasoning": {"effort": "high"}}));
        assert_eq!(body("openai:gpt-6.1-sol", "low", true), json!({"reasoning_effort": "low", "service_tier": "priority"}));
        assert_eq!(body("groq:qwen/qwen3.8-27b", "low", true), json!({"reasoning_effort": "low", "reasoning_format": "hidden"}));
        assert_eq!(body("groq:openai/gpt-oss-20b", "low", false), json!({"reasoning_effort": "low"}));
    }

    #[test]
    fn gives_way_when_refused() {
        let p = model("openai:gpt-6.1-sol");
        let mut b = json!({"reasoning_effort": "xhigh", "service_tier": "priority"});
        assert!(!give_way(&mut b, &p, 400, "context length exceeded"));
        assert!(!give_way(&mut b, &p, 429, "reasoning_effort"));
        assert!(give_way(&mut b, &p, 400, "Invalid service_tier argument"));
        assert!(give_way(&mut b, &p, 400, "Unsupported value: 'reasoning_effort' does not support 'xhigh' with this model. Supported values are: 'low', 'medium', and 'high'."));
        assert_eq!(b, json!({"reasoning_effort": "high"}));
        assert!(give_way(&mut b, &p, 400, "Unrecognized request argument supplied: reasoning_effort"));
        assert_eq!(b, json!({}));
        assert!(!give_way(&mut b, &p, 400, "reasoning_effort"), "nothing left to take back");
    }
}
