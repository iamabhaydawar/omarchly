//! Where Omarchly keeps things, and loading/saving them.
//!
//! - `~/.config/omarchly/config.toml`   settings (commented template on first run)
//! - `~/.config/omarchly/secrets.toml`  API keys saved from the settings panel (0600)
//! - `~/.config/omarchly/context/*.md`  the user's notes, added to every prompt
//! - `~/.local/share/omarchly/sessions/` saved session transcripts and notes

use omarchly_core::config::{Config, Secrets, DEFAULT_CONFIG_TOML};
use omarchly_core::prompts::ContextDoc;
use std::fs;
use std::path::{Path, PathBuf};

fn home() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("/tmp"))
}

pub fn config_dir() -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| home().join(".config")).join("omarchly")
}

pub fn config_file() -> PathBuf {
    config_dir().join("config.toml")
}

pub fn secrets_file() -> PathBuf {
    config_dir().join("secrets.toml")
}

pub fn context_dir() -> PathBuf {
    config_dir().join("context")
}

pub fn sessions_dir() -> PathBuf {
    dirs::data_dir().unwrap_or_else(|| home().join(".local/share")).join("omarchly").join("sessions")
}

/// Omarchy's current theme colors: Omarchy 4 keeps the current theme in
/// `~/.local/state/omarchy`, Omarchy 3 in `~/.config/omarchy`.
pub fn theme_colors_file() -> Option<PathBuf> {
    let candidates = [
        dirs::state_dir().unwrap_or_else(|| home().join(".local/state")).join("omarchy/current/theme/colors.toml"),
        home().join(".config/omarchy/current/theme/colors.toml"),
    ];
    candidates.into_iter().find(|p| p.exists())
}

/// The theme's `shell.toml` (type scale and control states), next to its
/// `colors.toml`, then the user's overrides in `~/.config/omarchy/shell.toml`.
/// Only the ones that exist.
pub fn shell_files() -> Vec<PathBuf> {
    let mut files = Vec::new();
    if let Some(theme) = theme_colors_file().and_then(|p| p.parent().map(|d| d.join("shell.toml"))) {
        files.push(theme);
    }
    files.push(dirs::config_dir().unwrap_or_else(|| home().join(".config")).join("omarchy/shell.toml"));
    files.into_iter().filter(|p| p.is_file()).collect()
}

/// Loads the config, writing the commented template first if there is none.
/// A broken file falls back to defaults with a warning, so a typo never
/// stops the overlay from starting.
pub fn load_config() -> (Config, Option<String>) {
    let path = config_file();
    if !path.exists() {
        let _ = fs::create_dir_all(config_dir());
        let _ = fs::create_dir_all(context_dir());
        let _ = fs::write(&path, DEFAULT_CONFIG_TOML);
        return (Config::default(), None);
    }
    match fs::read_to_string(&path) {
        Ok(text) => match Config::from_toml(&text) {
            Ok(cfg) => (cfg, None),
            Err(e) => (Config::default(), Some(format!("config.toml has an error, using defaults: {e}"))),
        },
        Err(e) => (Config::default(), Some(format!("can't read {}: {e}", path.display()))),
    }
}

pub fn load_secrets() -> Secrets {
    fs::read_to_string(secrets_file()).ok().and_then(|t| Secrets::from_toml(&t).ok()).unwrap_or_default()
}

pub fn save_secrets(secrets: &Secrets) -> std::io::Result<()> {
    fs::create_dir_all(config_dir())?;
    write_private(&secrets_file(), secrets.to_toml().as_bytes())
}

/// Writes a file only the user can read.
pub fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let mut f = fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(path)?;
        f.write_all(bytes)?;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
        Ok(())
    }
    #[cfg(not(unix))]
    {
        let mut f = fs::File::create(path)?;
        f.write_all(bytes)
    }
}

/// Updates single keys in config.toml, keeping the user's comments and
/// layout. `edits` are (section, key, TOML value) triples.
pub use omarchly_core::config::toml_string;

pub fn update_config_keys(edits: &[(&str, &str, String)]) -> Result<(), String> {
    let path = config_file();
    let text = fs::read_to_string(&path).unwrap_or_else(|_| DEFAULT_CONFIG_TOML.to_string());
    let updated = omarchly_core::config::edit_toml_keys(&text, edits);
    Config::from_toml(&updated).map_err(|e| format!("refusing to save an invalid config: {e}"))?;
    fs::create_dir_all(config_dir()).map_err(|e| e.to_string())?;
    fs::write(&path, updated).map_err(|e| e.to_string())
}

/// The user's reference notes: `*.md` and `*.txt` in the context folder.
pub fn load_context_docs() -> Vec<ContextDoc> {
    let mut docs = Vec::new();
    let Ok(entries) = fs::read_dir(context_dir()) else { return docs };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| matches!(p.extension().and_then(|e| e.to_str()), Some("md" | "txt" | "markdown")))
        .collect();
    paths.sort();
    for p in paths {
        if let Ok(text) = fs::read_to_string(&p) {
            if !text.trim().is_empty() {
                let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                docs.push(ContextDoc { name, text });
            }
        }
    }
    docs
}
