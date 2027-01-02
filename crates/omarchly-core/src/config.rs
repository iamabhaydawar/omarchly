//! `~/.config/omarchly/config.toml` and `secrets.toml`.

use crate::effort::{self, Use};
use crate::models::Provider;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The commented template written on first run. Its values are the defaults.
pub const DEFAULT_CONFIG_TOML: &str = include_str!("default-config.toml");

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Config {
    pub ai: AiConfig,
    /// Effort and fast mode for each provider but Claude, by its id.
    pub tuning: BTreeMap<String, Tuning>,
    pub transcription: SttConfig,
    pub audio: AudioConfig,
    pub assistant: AssistantConfig,
    pub screen: ScreenConfig,
    pub privacy: PrivacyConfig,
    pub voice: VoiceConfig,
    pub ui: UiConfig,
    pub providers: ProvidersConfig,
    pub files: FilesConfig,
    pub profile: ProfileConfig,
    pub calendar: CalendarConfig,
    pub experimental: ExperimentalConfig,
    pub modes: Vec<CustomMode>,
    pub models: Vec<ModelEntry>,
}

impl Config {
    /// Parses a config file. Missing keys take their defaults, so an old or
    /// partial file keeps working.
    pub fn from_toml(text: &str) -> Result<Config, String> {
        toml::from_str(text).map_err(|e| e.to_string())
    }

    /// How a provider's models are asked to work. Claude's settings are the
    /// ones in `[ai]`.
    pub fn tuning(&self, provider: Provider) -> Tuning {
        if provider == Provider::Anthropic {
            let ai = &self.ai;
            return Tuning { effort: ai.effort.clone(), reasoning_effort: ai.reasoning_effort.clone(), notes_effort: ai.notes_effort.clone(), fast_mode: ai.fast_mode };
        }
        self.tuning.get(provider.id()).cloned().unwrap_or_default()
    }

    /// The effort chosen for a provider's answers of this kind.
    pub fn effort(&self, provider: Provider, for_: Use) -> String {
        let t = self.tuning(provider);
        match for_ {
            Use::Quick => t.effort,
            Use::Reasoning => t.reasoning_effort,
            Use::Notes => t.notes_effort,
            Use::Small if provider == Provider::Anthropic => "low".into(),
            Use::Small => effort::AUTO.into(),
        }
    }

    /// What meeting reminders show. Without the experimental privacy
    /// controls it's always the automatic choice.
    pub fn notifications(&self) -> NotificationPrivacy {
        if self.experimental.privacy_controls {
            self.privacy.notifications
        } else {
            NotificationPrivacy::Auto
        }
    }

    /// Whether to keep an application log.
    pub fn app_log(&self) -> bool {
        self.experimental.privacy_controls && self.privacy.app_log
    }
}

/// Features still being tried out, off until you turn them on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ExperimentalConfig {
    /// Choose what notifications show, and keep an application log.
    pub privacy_controls: bool,
    /// Mock interviews in the dashboard.
    pub interview_practice: bool,
}

/// `[tuning.openai]`, `[tuning.groq]`, ...
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tuning {
    /// For quick answers, for reasoning, and for notes: "auto" or a level.
    pub effort: String,
    pub reasoning_effort: String,
    pub notes_effort: String,
    /// The provider's faster, dearer service.
    pub fast_mode: bool,
}

impl Default for Tuning {
    fn default() -> Self {
        let auto = || effort::AUTO.to_string();
        Tuning { effort: auto(), reasoning_effort: auto(), notes_effort: auto(), fast_mode: false }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiConfig {
    /// The model for quick answers: a `[[models]]` name or `provider:model`.
    pub fast_model: String,
    /// The model the Reasoning switch uses.
    pub reasoning_model: String,
    /// Whether the Reasoning switch is on.
    #[serde(alias = "smart_mode")]
    pub reasoning: bool,
    /// Claude's effort for quick answers, for reasoning, and for notes.
    pub effort: String,
    #[serde(alias = "smart_effort")]
    pub reasoning_effort: String,
    pub notes_effort: String,
    pub max_tokens: u32,
    pub fast_mode: bool,
    pub fallbacks: bool,
}

impl Default for AiConfig {
    fn default() -> Self {
        AiConfig {
            fast_model: "anthropic:claude-opus-5-5".into(),
            reasoning_model: "anthropic:claude-opus-5-5".into(),
            reasoning: false,
            effort: "low".into(),
            reasoning_effort: "high".into(),
            notes_effort: "medium".into(),
            max_tokens: 16000,
            fast_mode: false,
            fallbacks: true,
        }
    }
}

/// Where the local and custom model servers are, and whether to list the
/// models each provider offers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProvidersConfig {
    pub discover: bool,
    pub ollama_url: String,
    pub lmstudio_url: String,
    pub custom_url: String,
}

impl Default for ProvidersConfig {
    fn default() -> Self {
        ProvidersConfig {
            discover: true,
            ollama_url: "http://localhost:11434/v1".into(),
            lmstudio_url: "http://localhost:1234/v1".into(),
            custom_url: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FilesConfig {
    /// Characters of attached text sent with each request (cloud models).
    pub max_inline_chars: usize,
    /// The same for Ollama and LM Studio, whose context is usually small.
    pub local_max_inline_chars: usize,
    /// Let Claude run Python over attached data files (code execution).
    pub code_execution: bool,
}

impl Default for FilesConfig {
    fn default() -> Self {
        FilesConfig { max_inline_chars: 300_000, local_max_inline_chars: 24_000, code_execution: true }
    }
}

/// A model you name yourself (`[[models]]`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ModelEntry {
    pub name: String,
    /// anthropic | openai | gemini | openrouter | ollama | lmstudio | custom
    pub provider: String,
    pub model: String,
    pub base_url: String,
    pub api_key_env: String,
    pub vision: Option<bool>,
}

/// Who you are, added to every prompt.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ProfileConfig {
    pub name: String,
    pub about: String,
}

/// Upcoming meetings. The feed's address is private, so it lives in
/// secrets.toml (`calendar_ics_url`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CalendarConfig {
    /// Minutes before a meeting to show a reminder (0: none).
    pub remind_minutes: u32,
    pub days_ahead: u32,
    pub refresh_minutes: u32,
    /// Write a short AI brief for the next meeting by itself.
    pub briefs: bool,
    /// Look up the people in the next meeting on the web by itself.
    pub look_people_up: bool,
}

impl Default for CalendarConfig {
    fn default() -> Self {
        CalendarConfig { remind_minutes: 2, days_ahead: 7, refresh_minutes: 10, briefs: true, look_people_up: false }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum SttProvider {
    #[default]
    Groq,
    Openai,
    OpenaiCompatible,
    WhisperCpp,
    /// The optional offline helper, which Omarchly starts itself.
    Tinyasr,
    Off,
}

impl SttProvider {
    pub fn default_base_url(self) -> &'static str {
        match self {
            SttProvider::Groq => "https://api.groq.com/openai/v1",
            SttProvider::Openai => "https://api.openai.com/v1",
            SttProvider::WhisperCpp => "http://127.0.0.1:8080",
            SttProvider::OpenaiCompatible | SttProvider::Tinyasr | SttProvider::Off => "",
        }
    }

    /// The environment variable consulted when no key is saved.
    pub fn default_key_env(self) -> &'static str {
        match self {
            SttProvider::Groq => "GROQ_API_KEY",
            SttProvider::Openai => "OPENAI_API_KEY",
            _ => "",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SttConfig {
    pub provider: SttProvider,
    pub model: String,
    pub base_url: String,
    pub language: String,
    pub vocabulary: String,
    pub api_key_env: String,
    /// Use the offline helper when the chosen service fails.
    pub offline_fallback: bool,
}

impl Default for SttConfig {
    fn default() -> Self {
        SttConfig {
            provider: SttProvider::Groq,
            model: "whisper-large-v3-turbo".into(),
            base_url: String::new(),
            language: String::new(),
            vocabulary: String::new(),
            api_key_env: String::new(),
            offline_fallback: false,
        }
    }
}

impl SttConfig {
    pub fn effective_base_url(&self) -> String {
        let url = if self.base_url.trim().is_empty() {
            self.provider.default_base_url()
        } else {
            self.base_url.trim()
        };
        url.trim_end_matches('/').to_string()
    }

    pub fn effective_key_env(&self) -> String {
        if self.api_key_env.trim().is_empty() {
            self.provider.default_key_env().to_string()
        } else {
            self.api_key_env.trim().to_string()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum AudioBackend {
    #[default]
    Parec,
    PwRecord,
}

/// How speech is told apart from other sound.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum SpeechDetector {
    /// A small neural network, run on this computer.
    #[default]
    Ai,
    /// Anything clearly louder than the room.
    Loudness,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioConfig {
    pub capture_mic: bool,
    pub capture_system: bool,
    pub mic_device: String,
    pub system_device: String,
    pub backend: AudioBackend,
    pub detector: SpeechDetector,
    pub silence_ms: u32,
    pub max_segment_secs: u32,
    pub min_speech_ms: u32,
    pub sensitivity: f32,
}

impl Default for AudioConfig {
    fn default() -> Self {
        AudioConfig {
            capture_mic: true,
            capture_system: true,
            mic_device: "@DEFAULT_SOURCE@".into(),
            system_device: "@DEFAULT_MONITOR@".into(),
            backend: AudioBackend::Parec,
            detector: SpeechDetector::Ai,
            silence_ms: 700,
            max_segment_secs: 15,
            min_speech_ms: 350,
            sensitivity: 1.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AssistantConfig {
    pub mode: String,
    /// Live answers: suggest a reply when someone in the meeting asks something.
    pub auto_assist: bool,
    pub auto_assist_cooldown_secs: u32,
    pub include_screen: bool,
    pub transcript_chars: usize,
    pub answer_language: String,
    pub history_turns: usize,
    /// Allow questions when no session is running.
    pub chat_outside_sessions: bool,
    /// End a session after this many minutes with no speech and no
    /// questions (0: never).
    pub end_after_idle_mins: u32,
    /// Write a session's notes when it ends.
    pub auto_notes: bool,
    /// How answers sound (a personality): "default", "concise", "friendly",
    /// ... or one of your own from personalities.toml.
    pub personality: String,
    /// Make answers from every model sound like a person (`humanize`).
    pub humanize: bool,
    /// Let every model look things up on the web (`websearch`).
    pub web_search: bool,
    /// A search server of your own, in place of the built-in services.
    pub web_search_url: String,
}

impl Default for AssistantConfig {
    fn default() -> Self {
        AssistantConfig {
            mode: "meeting".into(),
            auto_assist: false,
            auto_assist_cooldown_secs: 10,
            include_screen: true,
            transcript_chars: 6000,
            answer_language: String::new(),
            history_turns: 8,
            chat_outside_sessions: true,
            end_after_idle_mins: 5,
            auto_notes: true,
            personality: "default".into(),
            humanize: true,
            web_search: true,
            web_search_url: String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum CaptureTarget {
    #[default]
    Monitor,
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum OverlayDuringCapture {
    #[default]
    Collapse,
    Hide,
    Keep,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScreenConfig {
    pub capture: CaptureTarget,
    pub max_width: u32,
    pub jpeg_quality: u8,
    pub overlay_during_capture: OverlayDuringCapture,
}

impl Default for ScreenConfig {
    fn default() -> Self {
        ScreenConfig {
            capture: CaptureTarget::Monitor,
            max_width: 1920,
            jpeg_quality: 80,
            overlay_during_capture: OverlayDuringCapture::Collapse,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PrivacyConfig {
    pub hide_from_screen_share: bool,
    /// The mouse goes through the overlay to the window under it; Omarchly's
    /// keys still work. Like GhostLayer's click-through mode.
    pub click_through: bool,
    /// What undetectable mode does while a whole-screen share or recording
    /// runs, where Hyprland can only cover Omarchly with a black box.
    pub whole_screen_share: ShareAction,
    pub save_sessions: bool,
    /// Delete saved sessions older than this many days (0: keep them).
    pub keep_days: u32,
    /// What meeting reminders show (with `experimental.privacy_controls`).
    pub notifications: NotificationPrivacy,
    /// Keep an application log (with `experimental.privacy_controls`), and
    /// for how many days (0: keep it all).
    pub app_log: bool,
    pub log_keep_days: u32,
}

/// See [`PrivacyConfig::notifications`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum NotificationPrivacy {
    /// The meeting's name when Omarchly is detectable, hidden when it isn't.
    #[default]
    Auto,
    /// Always the meeting's name.
    Full,
    /// Never the meeting's name.
    Private,
    /// No notifications.
    Off,
}

impl NotificationPrivacy {
    pub const ALL: [NotificationPrivacy; 4] =
        [NotificationPrivacy::Auto, NotificationPrivacy::Full, NotificationPrivacy::Private, NotificationPrivacy::Off];

    pub fn id(self) -> &'static str {
        match self {
            NotificationPrivacy::Auto => "auto",
            NotificationPrivacy::Full => "full",
            NotificationPrivacy::Private => "private",
            NotificationPrivacy::Off => "off",
        }
    }

    /// Whether a notification hides what it's about; None: don't send it.
    pub fn hides(self, undetectable: bool) -> Option<bool> {
        match self {
            NotificationPrivacy::Auto => Some(undetectable),
            NotificationPrivacy::Full => Some(false),
            NotificationPrivacy::Private => Some(true),
            NotificationPrivacy::Off => None,
        }
    }
}

impl Default for PrivacyConfig {
    fn default() -> Self {
        PrivacyConfig {
            hide_from_screen_share: true,
            click_through: false,
            whole_screen_share: ShareAction::Keep,
            save_sessions: true,
            keep_days: 0,
            notifications: NotificationPrivacy::Auto,
            app_log: true,
            log_keep_days: 14,
        }
    }
}

/// See [`PrivacyConfig::whole_screen_share`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ShareAction {
    /// Leave everything as it is (a black box the overlay's size).
    #[default]
    Keep,
    /// Shrink the overlay to its bar and close the dashboard: a small box.
    Bar,
    /// Hide the overlay and the dashboard: no box. Brought back when the
    /// share ends, or with the show key.
    Hide,
}

impl ShareAction {
    pub const ALL: [ShareAction; 3] = [ShareAction::Keep, ShareAction::Bar, ShareAction::Hide];

    pub fn id(self) -> &'static str {
        match self {
            ShareAction::Keep => "keep",
            ShareAction::Bar => "bar",
            ShareAction::Hide => "hide",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VoiceConfig {
    pub start_command: String,
    pub stop_command: String,
    pub auto_submit: bool,
    pub auto_submit_delay_ms: u32,
}

impl Default for VoiceConfig {
    fn default() -> Self {
        VoiceConfig {
            start_command: "omarchy-dictation start".into(),
            stop_command: "omarchy-dictation stop".into(),
            auto_submit: true,
            auto_submit_delay_ms: 1200,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiConfig {
    pub width: i32,
    pub max_answer_height: i32,
    pub opacity: f64,
    pub font_size: f64,
    pub follow_omarchy_theme: bool,
    /// "omarchy" (follow the Omarchy theme), "dark" or "light".
    pub theme: String,
    /// Hiding hides the whole overlay; off, it collapses to the bar.
    pub hide_everything: bool,
    /// An icon with a menu in the bar's tray.
    pub tray: bool,
    /// The overlay takes the keyboard only while you type in it.
    pub avoid_focus: bool,
}

impl Default for UiConfig {
    fn default() -> Self {
        UiConfig {
            width: 660,
            max_answer_height: 460,
            opacity: 0.96,
            font_size: 0.0,
            follow_omarchy_theme: true,
            theme: "omarchy".into(),
            hide_everything: true,
            tray: true,
            avoid_focus: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CustomMode {
    pub name: String,
    pub label: String,
    pub prompt: String,
    /// Sections for this mode's meeting notes (empty: the standard ones,
    /// unless `free_form_notes`).
    pub notes: Vec<NoteSection>,
    /// The template was removed: notes are written without fixed sections.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub free_form_notes: bool,
}

/// An answer style ("personality"): how answers sound, in any mode.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Personality {
    pub name: String,
    pub label: String,
    /// Added to the instructions; empty for Omarchly's usual style.
    pub prompt: String,
}

/// `~/.config/omarchly/personalities.toml`: your own answer styles.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PersonalitiesFile {
    pub personality: Vec<Personality>,
}

/// One section of a mode's notes template.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct NoteSection {
    pub title: String,
    pub instructions: String,
}

/// API keys saved from the settings panel (`secrets.toml`, mode 0600).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Secrets {
    pub anthropic_api_key: String,
    pub openai_api_key: String,
    pub gemini_api_key: String,
    pub openrouter_api_key: String,
    /// Groq: transcription and chat.
    pub groq_api_key: String,
    pub xai_api_key: String,
    pub deepseek_api_key: String,
    pub mistral_api_key: String,
    /// For a custom OpenAI-style server (chat and transcription).
    pub custom_api_key: String,
    /// Your calendar's private iCal address (Google: "Secret address in iCal format").
    pub calendar_ics_url: String,
    /// Google sign-in for calendars: your own "Desktop app" OAuth client...
    pub google_client_id: String,
    pub google_client_secret: String,
    /// ...and what signing in gave back.
    pub google_refresh_token: String,
    pub google_account: String,
}

impl Secrets {
    /// The error says where the mistake is, never what's there: TOML's own
    /// message quotes the line, which may hold a key.
    pub fn from_toml(text: &str) -> Result<Secrets, String> {
        toml::from_str(text).map_err(|e: toml::de::Error| {
            let before = e.span().and_then(|s| text.get(..s.start)).unwrap_or("");
            format!("there's a mistake on line {}", before.matches('\n').count() + 1)
        })
    }

    pub fn to_toml(&self) -> String {
        let body = toml::to_string(self).unwrap_or_default();
        format!("# Omarchly API keys. Keep this file private (chmod 600).\n{body}")
    }

    /// The saved key for a transcription provider, if any.
    pub fn stt_key(&self, provider: SttProvider) -> &str {
        match provider {
            SttProvider::Groq => &self.groq_api_key,
            SttProvider::Openai => &self.openai_api_key,
            SttProvider::OpenaiCompatible => &self.custom_api_key,
            SttProvider::WhisperCpp | SttProvider::Tinyasr | SttProvider::Off => "",
        }
    }
}

/// Line-based TOML key replacement: replaces `key = ...` inside `[section]`
/// (commented-out `# key = ...` lines count too), or appends the key to the
/// section, or appends the section.
pub fn edit_toml_keys(text: &str, edits: &[(&str, &str, String)]) -> String {
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    for (section, key, value) in edits {
        let header = format!("[{section}]");
        let start = lines.iter().position(|l| l.trim() == header);
        let new_line = format!("{key} = {value}");
        match start {
            None => {
                if lines.last().map(|l| !l.trim().is_empty()).unwrap_or(false) {
                    lines.push(String::new());
                }
                lines.push(header);
                lines.push(new_line);
            }
            Some(start) => {
                let end = lines[start + 1..]
                    .iter()
                    .position(|l| l.trim_start().starts_with('['))
                    .map(|i| start + 1 + i)
                    .unwrap_or(lines.len());
                let is_key = |l: &str| {
                    let t = l.trim_start().trim_start_matches('#').trim_start();
                    t.strip_prefix(*key).map(|rest| rest.trim_start().starts_with('=')).unwrap_or(false)
                };
                let live = (start + 1..end).find(|&i| !lines[i].trim_start().starts_with('#') && is_key(&lines[i]));
                let commented = (start + 1..end).find(|&i| is_key(&lines[i]));
                match live.or(commented) {
                    Some(i) => lines[i] = new_line,
                    None => {
                        // After the last non-blank line of the section.
                        let mut at = end;
                        while at > start + 1 && lines[at - 1].trim().is_empty() {
                            at -= 1;
                        }
                        lines.insert(at, new_line);
                    }
                }
            }
        }
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

pub fn toml_string(s: &str) -> String {
    toml::Value::String(s.to_string()).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_provider_keeps_its_own_effort() {
        let text = edit_toml_keys("[ai]\neffort = \"xhigh\"\nfast_mode = true\n", &[("tuning.openai", "effort", toml_string("low")), ("tuning.openai", "fast_mode", "true".into()), ("tuning.groq", "effort", toml_string("high"))]);
        let c = Config::from_toml(&text).unwrap();
        assert_eq!(c.effort(Provider::Anthropic, Use::Quick), "xhigh");
        assert_eq!(c.effort(Provider::Openai, Use::Quick), "low");
        assert_eq!(c.effort(Provider::Openai, Use::Notes), "auto");
        assert_eq!(c.effort(Provider::Ollama, Use::Quick), "auto");
        assert!(c.tuning(Provider::Openai).fast_mode && !c.tuning(Provider::Groq).fast_mode);
    }

    #[test]
    fn template_matches_defaults() {
        let parsed = Config::from_toml(DEFAULT_CONFIG_TOML).expect("template parses");
        assert_eq!(parsed, Config::default());
    }

    #[test]
    fn partial_config_keeps_defaults() {
        let parsed = Config::from_toml("[ai]\nfast_model = \"ollama:llama3.2\"\nsmart_mode = true\n").unwrap();
        assert_eq!(parsed.ai.fast_model, "ollama:llama3.2");
        assert!(parsed.ai.reasoning);
        assert_eq!(parsed.ai.effort, "low");
        assert_eq!(parsed.audio, AudioConfig::default());
    }

    #[test]
    fn custom_modes_and_enums_parse() {
        let parsed = Config::from_toml(
            "[transcription]\nprovider = \"whisper-cpp\"\n[screen]\noverlay_during_capture = \"hide\"\n[[modes]]\nname = \"standup\"\nprompt = \"x\"\n",
        )
        .unwrap();
        assert_eq!(parsed.transcription.provider, SttProvider::WhisperCpp);
        assert_eq!(parsed.transcription.effective_base_url(), "http://127.0.0.1:8080");
        assert_eq!(parsed.screen.overlay_during_capture, OverlayDuringCapture::Hide);
        assert_eq!(parsed.modes[0].name, "standup");
    }

    #[test]
    fn experimental_features_are_off_until_turned_on() {
        // A config from before the flags, with the settings behind them set.
        let mut cfg = Config::from_toml("[privacy]\nnotifications = \"off\"\n").unwrap();
        assert!(!cfg.experimental.interview_practice && !cfg.experimental.privacy_controls);
        assert_eq!(cfg.notifications(), NotificationPrivacy::Auto);
        assert!(!cfg.app_log());
        // The dashboard's switch adds the section.
        let text = edit_toml_keys("[privacy]\nnotifications = \"off\"\n", &[("experimental", "privacy_controls", "true".into())]);
        cfg = Config::from_toml(&text).unwrap();
        assert_eq!(cfg.notifications(), NotificationPrivacy::Off);
        assert!(cfg.app_log());
        assert!(!cfg.experimental.interview_practice);
    }

    #[test]
    fn notification_privacy_decides_what_shows() {
        use NotificationPrivacy::*;
        assert_eq!([Auto, Full, Private, Off].map(|n| n.hides(true)), [Some(true), Some(false), Some(true), None]);
        assert_eq!([Auto, Full, Private, Off].map(|n| n.hides(false)), [Some(false), Some(false), Some(true), None]);
        for n in NotificationPrivacy::ALL {
            let cfg = Config::from_toml(&format!("[privacy]\nnotifications = {}\n", toml_string(n.id()))).unwrap();
            assert_eq!(cfg.privacy.notifications, n);
        }
    }

    #[test]
    fn secrets_round_trip() {
        let secrets = Secrets { groq_api_key: "gsk_test".into(), ..Default::default() };
        let back = Secrets::from_toml(&secrets.to_toml()).unwrap();
        assert_eq!(back, secrets);
        assert_eq!(back.stt_key(SttProvider::Groq), "gsk_test");
    }

    #[test]
    fn edits_keep_comments_and_layout() {
        let text = "# top\n[ai]\n# The model\nfast_model = \"claude-opus-5-5\"\n\n[privacy]\n# save_sessions = true\n";
        let out = edit_toml_keys(
            text,
            &[
                ("ai", "fast_model", toml_string("claude-sonnet-5-5")),
                ("privacy", "save_sessions", "false".into()),
                ("assistant", "auto_assist", "true".into()),
                ("ai", "effort", toml_string("medium")),
            ],
        );
        assert!(out.contains("# The model\nfast_model = \"claude-sonnet-5-5\"\neffort = \"medium\"\n"));
        assert!(out.contains("[privacy]\nsave_sessions = false"));
        assert!(out.ends_with("[assistant]\nauto_assist = true\n"));
        let cfg = Config::from_toml(&out).unwrap();
        assert!(cfg.assistant.auto_assist);
        assert!(!cfg.privacy.save_sessions);
    }

    #[test]
    fn edits_the_shipped_template() {
        let out = edit_toml_keys(DEFAULT_CONFIG_TOML, &[("transcription", "provider", toml_string("whisper-cpp"))]);
        let cfg = Config::from_toml(&out).unwrap();
        assert_eq!(cfg.transcription.provider, SttProvider::WhisperCpp);
        assert!(!cfg.transcription.offline_fallback);
        let out = edit_toml_keys(&out, &[("transcription", "provider", toml_string("tinyasr")), ("transcription", "offline_fallback", "true".into())]);
        let cfg = Config::from_toml(&out).unwrap();
        assert_eq!(cfg.transcription.provider, SttProvider::Tinyasr);
        assert!(cfg.transcription.offline_fallback);
        assert_eq!(cfg.ai, Config::default().ai);
    }
}
