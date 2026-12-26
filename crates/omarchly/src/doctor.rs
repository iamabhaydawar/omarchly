//! `omarchly doctor`: checks everything Omarchly relies on and says how to
//! fix what's missing.

use crate::creds::CredentialCache;
use crate::{ai, hyprland, offline, paths, stt};
use gtk::glib::ExitCode;
use omarchly_core::config::SttProvider;
use omarchly_core::models::{self, Provider, ALL_PROVIDERS};
use std::path::PathBuf;

fn which(cmd: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(cmd)).find(|p| p.is_file())
}

struct Report {
    problems: usize,
}

impl Report {
    fn ok(&self, what: &str, detail: &str) {
        println!("  ok    {what}{}", if detail.is_empty() { String::new() } else { format!(": {detail}") });
    }
    fn warn(&mut self, what: &str, fix: &str) {
        println!("  warn  {what}\n        -> {fix}");
    }
    fn fail(&mut self, what: &str, fix: &str) {
        self.problems += 1;
        println!("  FAIL  {what}\n        -> {fix}");
    }
    fn tool(&mut self, cmd: &str, purpose: &str, package: &str, required: bool) {
        match which(cmd) {
            Some(p) => self.ok(cmd, &p.display().to_string()),
            None if required => self.fail(&format!("{cmd} not found ({purpose})"), &format!("sudo pacman -S {package}")),
            None => self.warn(&format!("{cmd} not found ({purpose})"), &format!("sudo pacman -S {package}")),
        }
    }
}

pub fn run() -> ExitCode {
    let mut r = Report { problems: 0 };
    println!("Omarchly {} doctor\n", env!("CARGO_PKG_VERSION"));

    println!("Desktop");
    if hyprland::running() {
        let version = hyprland::hyprctl_output(&["version", "-j"])
            .and_then(|j| serde_json::from_str::<serde_json::Value>(&j).ok())
            .and_then(|v| v["tag"].as_str().map(str::to_string))
            .unwrap_or_default();
        r.ok("Hyprland session", &version);
    } else {
        r.warn("not running under Hyprland", "Omarchly works best on Omarchy/Hyprland; window rules and focus control are Hyprland-only.");
    }
    // A bar with a tray owns this name on the session bus.
    let tray = std::process::Command::new("busctl").args(["--user", "status", "org.kde.StatusNotifierWatcher"]).output();
    match tray {
        Ok(o) if o.status.success() => r.ok("tray for the icon", "the bar has one"),
        Ok(_) => r.warn("no tray in the bar", "the tray icon can't show; everything in its menu is also a command (omarchly --help)"),
        Err(_) => {}
    }
    let hypr_dir = dirs::config_dir().unwrap_or_default().join("hypr");
    let lua = hypr_dir.join("hyprland.lua");
    if lua.exists() {
        let main = std::fs::read_to_string(&lua).unwrap_or_default();
        if main.contains("omarchly") && hypr_dir.join("omarchly.lua").exists() {
            r.ok("Hyprland rules and keybindings", &hypr_dir.join("omarchly.lua").display().to_string());
        } else {
            r.fail("Omarchly's Hyprland rules aren't loaded", "run ./install.sh again (it adds require(\"omarchly\") to hyprland.lua)");
        }
    } else if hypr_dir.join("hyprland.conf").exists() {
        r.warn("hyprlang config detected (pre-Lua Hyprland)", "install.sh targets Omarchy 4 Lua configs; add equivalent window rules and binds to hyprland.conf yourself");
    }
    if hyprland::running() {
        let plugin = dirs::home_dir().unwrap_or_default().join(".local/lib/omarchly/omarchly-capture.so");
        if hyprland::capture_plugin_loaded() {
            r.ok("capture plugin", "loaded: whole-screen shares show what's behind Omarchly");
        } else if plugin.exists() {
            r.warn(
                "capture plugin built but not loaded",
                "probably built for an older Hyprland: run ./install.sh --no-deps again. Until then whole-screen shares show Omarchly as a black box",
            );
        } else {
            r.warn("no capture plugin", "whole-screen shares show Omarchly as a black box; ./install.sh builds the plugin (needs Hyprland's headers)");
        }
    }
    if paths::theme_colors_file().is_some() {
        r.ok("Omarchy theme colors", &paths::theme_colors_file().unwrap().display().to_string());
    } else {
        r.warn("no Omarchy theme found", "Omarchly will use Tokyo Night colors");
    }

    println!("\nTools");
    r.tool("grim", "screenshots", "grim", true);
    r.tool("slurp", "region screenshots", "slurp", false);
    if which("parec").is_some() || which("pw-record").is_some() {
        r.tool(if which("parec").is_some() { "parec" } else { "pw-record" }, "audio capture", "libpulse", true);
    } else {
        r.fail("neither parec nor pw-record found (audio capture)", "sudo pacman -S libpulse");
    }
    r.tool("xdg-open", "opening files from Settings", "xdg-utils", false);
    r.tool("pdftotext", "PDF text for non-Claude models", "poppler", false);
    r.tool("notify-send", "meeting reminders", "libnotify", false);
    r.tool("pactl", "choosing and testing the microphone", "libpulse", false);

    let (cfg, warning) = paths::load_config();
    println!("\nConfig");
    match warning {
        Some(w) => r.fail(&w, &format!("fix {}", paths::config_file().display())),
        None => r.ok("config.toml", &paths::config_file().display().to_string()),
    }
    let docs = paths::load_context_docs();
    r.ok("context notes", &format!("{} file(s) in {}", docs.len(), paths::context_dir().display()));
    r.ok("dashboard modes", &format!("{} in {}", paths::load_modes().len(), paths::modes_dir().display()));
    r.ok("saved sessions", &format!("{} in {}", paths::list_sessions().len(), paths::sessions_dir().display()));
    let sec = paths::load_secrets();
    let google = !sec.google_refresh_token.trim().is_empty();
    match (google, !sec.calendar_ics_url.trim().is_empty()) {
        (false, false) if !sec.google_client_id.trim().is_empty() => r.ok("calendar", "Google client saved, not signed in (dashboard > Calendar)"),
        (false, false) => r.ok("calendar", "not linked (optional: dashboard > Calendar)"),
        (true, ics) => r.ok("calendar", &format!("signed in to Google as {}{}", sec.google_account, if ics { ", plus an iCal link" } else { "" })),
        (false, true) => r.ok("calendar", "linked (iCal)"),
    }
    if cfg.experimental.interview_practice {
        r.ok("interview practice", &format!("on, {} saved in {}", paths::list_practice().len(), paths::practice_dir().display()));
    }
    if cfg.app_log() {
        let keep = match cfg.privacy.log_keep_days {
            0 => "kept forever".to_string(),
            n => format!("kept {n} days"),
        };
        r.ok("application log", &format!("{}, {keep}", paths::logs_dir().display()));
    }
    if paths::no_autostart_file().exists() {
        r.ok("start at login", "off");
    }

    println!("\nVoice (Superwhisper through Omarchy dictation)");
    let start = cfg.voice.start_command.split_whitespace().next().unwrap_or("");
    if start.is_empty() {
        r.warn("no [voice] start_command", "set it to \"omarchy-dictation start\" or \"superwhisper start\"");
    } else if which(start).is_some() {
        r.ok(start, "");
        if start == "omarchy-dictation" {
            let backend = dirs::config_dir().unwrap_or_default().join("omarchy/defaults/dictation");
            match std::fs::read_to_string(&backend) {
                Ok(b) => r.ok("dictation backend", b.trim()),
                Err(_) => r.warn("no dictation backend chosen", "choose Superwhisper as the dictation backend in the Omarchy menu"),
            }
        }
    } else {
        r.warn(&format!("{start} not found"), "install Superwhisper for Linux and choose it as Omarchy's dictation backend");
    }
    if which("superwhisper").is_some() {
        r.ok("superwhisper", "");
    }

    println!("\nAI and transcription");
    if let Some(problem) = paths::secrets_problem() {
        r.fail("saved keys", &problem);
    }
    let secrets = paths::load_secrets();
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
    for (slot, reference) in [("fast model", &cfg.ai.fast_model), ("reasoning model", &cfg.ai.reasoning_model)] {
        match models::resolve(&cfg, reference) {
            Ok(p) => r.ok(slot, &p.label),
            Err(e) => r.fail(&format!("{slot} '{reference}'"), &e),
        }
    }
    let mut cache = CredentialCache::default();
    let uses = |prov: Provider| {
        [&cfg.ai.fast_model, &cfg.ai.reasoning_model].iter().any(|m| models::resolve(&cfg, m).map(|p| p.provider == prov).unwrap_or(false))
    };
    match rt.block_on(cache.resolve(&secrets, None)) {
        Ok((_, source)) => r.ok("Claude credentials", source.describe()),
        Err(_) if uses(Provider::Anthropic) => r.fail(
            "no Claude credentials",
            "run `ant auth login` (https://platform.claude.com/docs/en/cli-sdks-libraries/cli/quickstart), or paste an API key in Settings",
        ),
        Err(_) => r.warn("no Claude credentials", "only needed for Claude models"),
    }
    for prov in ALL_PROVIDERS.into_iter().filter(|p| !matches!(p, Provider::Anthropic)) {
        let probe = models::resolve(&cfg, &format!("{}:probe", prov.id())).expect("provider reference");
        if prov.is_local() {
            r.ok(prov.label(), &format!("server expected at {} (only if you use it)", prov.base_url(&cfg.providers)));
        } else if prov == Provider::Custom && cfg.providers.custom_url.trim().is_empty() {
            continue;
        } else if ai::provider_key(&probe, &secrets).is_some() {
            r.ok(&format!("{} key", prov.label()), "found");
        } else if uses(prov) {
            r.fail(&format!("no {} key", prov.label()), &format!("paste it in Settings or set {}", prov.key_env()));
        }
    }
    let t = &cfg.transcription;
    match t.provider {
        SttProvider::Off => r.warn("transcription is off", "listening won't work until [transcription] provider is set"),
        SttProvider::WhisperCpp => r.ok("transcription", &format!("whisper.cpp at {}", t.effective_base_url())),
        SttProvider::Tinyasr if paths::offline_helper().is_some() => r.ok("transcription", "tinyasr, on this computer"),
        SttProvider::Tinyasr => r.fail("no offline transcriber", offline::NOT_INSTALLED),
        p => match stt::api_key(t, &secrets) {
            Some(_) => r.ok("transcription key", &format!("{p:?}")),
            None if p == SttProvider::OpenaiCompatible => r.ok("transcription", &t.effective_base_url()),
            None => r.fail(&format!("no {p:?} transcription key"), &format!("set {} or paste it in Settings", t.effective_key_env())),
        },
    }

    if t.offline_fallback {
        match paths::offline_helper() {
            Some(p) => r.ok("offline fallback", &p.display().to_string()),
            None => r.warn("offline fallback is on, but there's no offline transcriber", offline::NOT_INSTALLED),
        }
    }

    println!();
    if r.problems == 0 {
        println!("All good.");
        ExitCode::SUCCESS
    } else {
        println!("{} problem(s) to fix.", r.problems);
        ExitCode::FAILURE
    }
}
