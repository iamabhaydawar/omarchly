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

/// Meeting briefs, by meeting id: (key, text). The key changes when the
/// meeting does, so a stale brief is rewritten.
pub fn briefs_file() -> PathBuf {
    config_dir().join("briefs.json")
}

pub fn load_briefs() -> std::collections::HashMap<String, (String, String)> {
    fs::read_to_string(briefs_file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub fn save_brief(id: &str, key: &str, text: &str) {
    let mut all = load_briefs();
    all.insert(id.to_string(), (key.to_string(), text.to_string()));
    // Keep the file small: the newest few hundred are plenty.
    if all.len() > 300 {
        let extra: Vec<String> = all.keys().take(all.len() - 300).cloned().collect();
        for k in extra {
            all.remove(&k);
        }
    }
    if let Ok(text) = serde_json::to_string(&all) {
        let _ = fs::create_dir_all(config_dir());
        let _ = write_private(&briefs_file(), text.as_bytes());
    }
}

/// Your own answer styles.
pub fn personalities_file() -> PathBuf {
    config_dir().join("personalities.toml")
}

pub fn load_personalities() -> Vec<omarchly_core::config::Personality> {
    fs::read_to_string(personalities_file())
        .ok()
        .and_then(|t| toml::from_str::<omarchly_core::config::PersonalitiesFile>(&t).ok())
        .map(|f| f.personality)
        .unwrap_or_default()
}

pub fn save_personalities(list: &[omarchly_core::config::Personality]) -> Result<(), String> {
    let file = omarchly_core::config::PersonalitiesFile { personality: list.to_vec() };
    let text = toml::to_string(&file).map_err(|e| e.to_string())?;
    fs::create_dir_all(config_dir()).map_err(|e| e.to_string())?;
    fs::write(personalities_file(), format!("# Omarchly answer styles, edited in the dashboard (Settings > Profile).\n{text}")).map_err(|e| e.to_string())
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

// ----- dashboard data -----

/// Modes made in the dashboard: `modes/<slug>/mode.toml` plus `files/`.
pub fn modes_dir() -> PathBuf {
    config_dir().join("modes")
}

pub fn mode_files_dir(name: &str) -> PathBuf {
    modes_dir().join(omarchly_core::prompts::slug(name)).join("files")
}

/// Global shortcuts, read by `~/.config/hypr/omarchly.lua`.
pub fn keybinds_file() -> PathBuf {
    config_dir().join("keybinds.conf")
}

/// While this file exists, Hyprland doesn't start Omarchly at login.
pub fn no_autostart_file() -> PathBuf {
    config_dir().join("no-autostart")
}

/// install.sh writes the source folder here, for "Check for updates".
pub fn source_dir() -> Option<PathBuf> {
    let p = dirs::data_dir()?.join("omarchly").join("source");
    let dir = PathBuf::from(fs::read_to_string(p).ok()?.trim());
    dir.join(".git").exists().then_some(dir)
}

pub fn load_modes() -> Vec<omarchly_core::config::CustomMode> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(modes_dir()) else { return out };
    let mut dirs: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_dir()).collect();
    dirs.sort();
    for d in dirs {
        if let Ok(text) = fs::read_to_string(d.join("mode.toml")) {
            if let Ok(m) = toml::from_str::<omarchly_core::config::CustomMode>(&text) {
                if !m.name.trim().is_empty() {
                    out.push(m);
                }
            }
        }
    }
    out
}

pub fn save_mode(mode: &omarchly_core::config::CustomMode) -> Result<(), String> {
    let dir = modes_dir().join(omarchly_core::prompts::slug(&mode.name));
    fs::create_dir_all(dir.join("files")).map_err(|e| e.to_string())?;
    let text = toml::to_string(mode).map_err(|e| e.to_string())?;
    fs::write(dir.join("mode.toml"), format!("# Omarchly mode, edited in the dashboard (Manage modes).\n{text}")).map_err(|e| e.to_string())
}

/// Removes a dashboard mode and its reference files.
pub fn delete_mode(name: &str) -> Result<(), String> {
    let dir = modes_dir().join(omarchly_core::prompts::slug(name));
    if dir.exists() {
        fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn mode_has_folder(name: &str) -> bool {
    modes_dir().join(omarchly_core::prompts::slug(name)).join("mode.toml").exists()
}

/// A mode's reference files, sorted by name.
pub fn mode_files(name: &str) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(mode_files_dir(name)) else { return Vec::new() };
    let mut files: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_file()).collect();
    files.sort();
    files
}

/// Copies a file into a mode's reference files (20 MB at most).
pub fn add_mode_file(name: &str, src: &Path) -> Result<PathBuf, String> {
    let meta = fs::metadata(src).map_err(|e| format!("{}: {e}", src.display()))?;
    if meta.len() > 20 * 1024 * 1024 {
        return Err(format!("{} is over 20 MB.", src.display()));
    }
    let dir = mode_files_dir(name);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file_name = src.file_name().ok_or("not a file")?;
    let dest = dir.join(file_name);
    fs::copy(src, &dest).map_err(|e| e.to_string())?;
    Ok(dest)
}

pub fn load_keybinds() -> std::collections::BTreeMap<String, String> {
    omarchly_core::keybinds::parse(&fs::read_to_string(keybinds_file()).unwrap_or_default())
}

pub fn save_keybinds(map: &std::collections::BTreeMap<String, String>) -> Result<(), String> {
    fs::create_dir_all(config_dir()).map_err(|e| e.to_string())?;
    fs::write(keybinds_file(), omarchly_core::keybinds::render(map)).map_err(|e| e.to_string())
}

// ----- saved sessions -----

use omarchly_core::session::SessionRecord;

fn session_json(id: &str) -> PathBuf {
    sessions_dir().join(format!("{id}.json"))
}

pub fn session_markdown(id: &str) -> PathBuf {
    sessions_dir().join(format!("{id}.md"))
}

pub fn load_session(id: &str) -> Option<SessionRecord> {
    SessionRecord::from_json(&fs::read_to_string(session_json(id)).ok()?).ok()
}

/// Writes the record (JSON for the dashboard, Markdown to read).
pub fn write_session(rec: &SessionRecord) -> std::io::Result<PathBuf> {
    let dir = sessions_dir();
    fs::create_dir_all(&dir)?;
    write_private(&session_json(&rec.id), rec.to_json().as_bytes())?;
    let md = session_markdown(&rec.id);
    write_private(&md, rec.to_markdown().as_bytes())?;
    Ok(md)
}

/// Every saved session, newest first.
pub fn list_sessions() -> Vec<SessionRecord> {
    let Ok(entries) = fs::read_dir(sessions_dir()) else { return Vec::new() };
    let mut out: Vec<SessionRecord> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
        .filter_map(|p| SessionRecord::from_json(&fs::read_to_string(p).ok()?).ok())
        .collect();
    out.sort_by(|a, b| b.started_unix.cmp(&a.started_unix).then(b.id.cmp(&a.id)));
    out
}

pub fn delete_session(id: &str) {
    let _ = fs::remove_file(session_json(id));
    let _ = fs::remove_file(session_markdown(id));
}

/// Deletes sessions older than `days` days. Returns how many.
pub fn purge_sessions(days: u32, now_unix: i64) -> usize {
    if days == 0 {
        return 0;
    }
    let cutoff = now_unix - days as i64 * 86400;
    let old: Vec<String> = list_sessions().into_iter().filter(|s| s.started_unix > 0 && s.started_unix < cutoff).map(|s| s.id).collect();
    for id in &old {
        delete_session(id);
    }
    old.len()
}

pub fn delete_all_sessions() -> usize {
    let all = list_sessions();
    for s in &all {
        delete_session(&s.id);
    }
    all.len()
}
