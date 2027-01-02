//! Where Omarchly keeps things, and loading/saving them.
//!
//! - `~/.config/omarchly/config.toml`   settings (commented template on first run)
//! - `~/.config/omarchly/secrets.toml`  API keys saved from the settings panel (0600)
//! - `~/.config/omarchly/context/*.md`  the user's notes, added to every prompt
//! - `~/.local/share/omarchly/sessions/` saved session transcripts and notes
//! - `~/.local/share/omarchly/practice/` mock interviews, and the last setup
//! - `~/.local/state/omarchly/logs/`     the application log, a file a day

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

/// What was found about people you're meeting, by email address. It stays on
/// this computer, and old entries are dropped.
fn people_file() -> PathBuf {
    config_dir().join("people.json")
}

pub type People = std::collections::HashMap<String, omarchly_core::people::Person>;

pub fn load_people() -> People {
    let now = jiff::Timestamp::now().as_second();
    let mut all: People = fs::read_to_string(people_file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    all.retain(|_, p| p.fresh(now));
    all
}

/// Adds people to the file; two meetings can be looked up at once.
pub fn save_people(found: People) {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _lock = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = load_people();
    all.extend(found);
    if let Ok(text) = serde_json::to_string(&all) {
        let _ = fs::create_dir_all(config_dir());
        let _ = write_private(&people_file(), text.as_bytes());
    }
}

pub fn forget_people() -> std::io::Result<()> {
    match fs::remove_file(people_file()) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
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
    write_whole(&personalities_file(), format!("# Omarchly answer styles, edited in the dashboard (Settings > Profile).\n{text}").as_bytes(), false).map_err(|e| e.to_string())
}

pub fn sessions_dir() -> PathBuf {
    dirs::data_dir().unwrap_or_else(|| home().join(".local/share")).join("omarchly").join("sessions")
}

pub fn practice_dir() -> PathBuf {
    dirs::data_dir().unwrap_or_else(|| home().join(".local/share")).join("omarchly").join("practice")
}

/// The optional offline transcriber, if it's installed.
pub fn offline_helper() -> Option<PathBuf> {
    let name = "omarchly-offline";
    let installed = home().join(".local/lib/omarchly").join(name);
    let on_path = std::env::var_os("PATH").into_iter().flat_map(|p| std::env::split_paths(&p).map(|d| d.join(name)).collect::<Vec<_>>());
    std::iter::once(installed).chain(on_path).find(|p| p.is_file())
}

pub fn logs_dir() -> PathBuf {
    dirs::state_dir().unwrap_or_else(|| home().join(".local/state")).join("omarchly").join("logs")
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
        let _ = write_whole(&path, DEFAULT_CONFIG_TOML.as_bytes(), false);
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
    save_secrets_at(&secrets_file(), secrets)
}

fn save_secrets_at(path: &Path, secrets: &Secrets) -> std::io::Result<()> {
    if secrets_problem_at(path).is_some() {
        // Keep keys that couldn't be read, so they can be rescued by hand.
        fs::rename(path, path.with_file_name("secrets.toml.bak"))?;
    }
    write_private(path, secrets.to_toml().as_bytes())
}

/// What's wrong with the saved keys, if the file is there but unusable.
pub fn secrets_problem() -> Option<String> {
    secrets_problem_at(&secrets_file())
}

fn secrets_problem_at(path: &Path) -> Option<String> {
    let why = match fs::read_to_string(path) {
        Ok(text) => Secrets::from_toml(&text).err()?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(e) => e.to_string(),
    };
    Some(format!("Your saved keys can't be read ({}): {why}", path.display()))
}

/// Writes a file only the user can read.
pub fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    write_whole(path, bytes, true)
}

/// Writes a file in one step: the new version is written next to it, then
/// takes its place. A crash or a full disk leaves the old version, never half
/// a file. A link (dotfiles) keeps pointing where it did.
fn write_whole(path: &Path, bytes: &[u8], private: bool) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNT: AtomicU64 = AtomicU64::new(0);

    let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let mode = if private { 0o600 } else { fs::metadata(&path).map(|m| m.permissions().mode() & 0o777).unwrap_or(0o644) };
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let new = path.with_file_name(format!(".{name}.new-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)));
    let write = || {
        let mut f = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&new)?;
        f.write_all(bytes)?;
        f.set_permissions(fs::Permissions::from_mode(mode))?;
        f.sync_all()?;
        fs::rename(&new, &path)
    };
    write().inspect_err(|_| {
        let _ = fs::remove_file(&new);
    })
}

/// Updates single keys in config.toml, keeping the user's comments and
/// layout. `edits` are (section, key, TOML value) triples.
pub use omarchly_core::config::toml_string;

pub fn update_config_keys(edits: &[(&str, &str, String)]) -> Result<(), String> {
    let path = config_file();
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => DEFAULT_CONFIG_TOML.to_string(),
        // Never replace settings that are there but can't be read.
        Err(e) => return Err(format!("Not saved: can't read {}: {e}", path.display())),
    };
    let updated = omarchly_core::config::edit_toml_keys(&text, edits);
    Config::from_toml(&updated).map_err(|e| format!("refusing to save an invalid config: {e}"))?;
    fs::create_dir_all(config_dir()).map_err(|e| e.to_string())?;
    write_whole(&path, updated.as_bytes(), false).map_err(|e| e.to_string())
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
    write_whole(&dir.join("mode.toml"), format!("# Omarchly mode, edited in the dashboard (Manage modes).\n{text}").as_bytes(), false).map_err(|e| e.to_string())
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
    write_whole(&keybinds_file(), omarchly_core::keybinds::render(map).as_bytes(), false).map_err(|e| e.to_string())
}

// ----- saved sessions -----

use omarchly_core::session::SessionRecord;

fn session_json(id: &str) -> PathBuf {
    sessions_dir().join(format!("{id}.json"))
}

pub fn session_markdown(id: &str) -> PathBuf {
    sessions_dir().join(format!("{id}.md"))
}

/// Held while a saved session is read and written back, so one deleted from
/// the dashboard at that moment isn't put back.
pub fn sessions_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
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
    let _lock = sessions_lock();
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

/// Returns the ids of the deleted sessions.
pub fn delete_all_sessions() -> Vec<String> {
    let all: Vec<String> = list_sessions().into_iter().map(|s| s.id).collect();
    for id in &all {
        delete_session(id);
    }
    all
}

// ----- interview practice -----

use omarchly_core::practice::{Interview, Saved};

fn practice_json(id: &str) -> PathBuf {
    practice_dir().join("interviews").join(format!("{id}.json"))
}

fn practice_setup_file() -> PathBuf {
    practice_dir().join("setup.json")
}

pub fn write_practice(i: &Interview) -> std::io::Result<()> {
    let path = practice_json(&i.id);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    write_private(&path, i.to_json().as_bytes())
}

pub fn load_practice(id: &str) -> Option<Interview> {
    Interview::from_json(&fs::read_to_string(practice_json(id)).ok()?).ok()
}

/// Every saved mock interview, newest first.
pub fn list_practice() -> Vec<Interview> {
    let Ok(entries) = fs::read_dir(practice_dir().join("interviews")) else { return Vec::new() };
    let mut out: Vec<Interview> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
        .filter_map(|p| Interview::from_json(&fs::read_to_string(p).ok()?).ok())
        .collect();
    out.sort_by(|a, b| b.started_unix.cmp(&a.started_unix).then(b.id.cmp(&a.id)));
    out
}

pub fn delete_practice(id: &str) {
    let _ = fs::remove_file(practice_json(id));
}

/// Deletes mock interviews older than `days` days, like `purge_sessions`.
pub fn purge_practice(days: u32, now_unix: i64) -> usize {
    if days == 0 {
        return 0;
    }
    let cutoff = now_unix - days as i64 * 86400;
    let old: Vec<Interview> = list_practice().into_iter().filter(|i| i.started_unix > 0 && i.started_unix < cutoff).collect();
    for i in &old {
        delete_practice(&i.id);
    }
    old.len()
}

/// Deletes every mock interview, and the résumé and job description kept
/// for the next one. Your interviewer instructions stay.
pub fn delete_all_practice() -> usize {
    let all = list_practice();
    for i in &all {
        delete_practice(&i.id);
    }
    if practice_setup_file().exists() {
        let mut saved = load_practice_setup();
        saved.setup = Default::default();
        let _ = save_practice_setup(&saved);
    }
    all.len()
}

pub fn load_practice_setup() -> Saved {
    fs::read_to_string(practice_setup_file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub fn save_practice_setup(saved: &Saved) -> std::io::Result<()> {
    fs::create_dir_all(practice_dir())?;
    write_private(&practice_setup_file(), serde_json::to_string_pretty(saved).unwrap_or_default().as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("omarchly-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn mode(p: &Path) -> u32 {
        fs::metadata(p).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn files_are_replaced_whole() {
        let d = folder("whole");
        let f = d.join("a.json");
        write_private(&f, b"one").unwrap();
        write_private(&f, b"two").unwrap();
        assert_eq!((fs::read_to_string(&f).unwrap(), mode(&f)), ("two".into(), 0o600));
        // Settings keep the permissions they had.
        fs::set_permissions(&f, fs::Permissions::from_mode(0o640)).unwrap();
        write_whole(&f, b"three", false).unwrap();
        assert_eq!(mode(&f), 0o640);
        assert_eq!(fs::read_dir(&d).unwrap().count(), 1, "nothing left behind");
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_linked_file_stays_a_link() {
        let d = folder("link");
        fs::create_dir(d.join("dotfiles")).unwrap();
        fs::write(d.join("dotfiles/config.toml"), "old").unwrap();
        std::os::unix::fs::symlink(d.join("dotfiles/config.toml"), d.join("config.toml")).unwrap();
        write_whole(&d.join("config.toml"), b"new", false).unwrap();
        assert!(fs::symlink_metadata(d.join("config.toml")).unwrap().is_symlink());
        assert_eq!(fs::read_to_string(d.join("dotfiles/config.toml")).unwrap(), "new");
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn damaged_keys_are_kept_aside() {
        let d = folder("keys");
        let f = d.join("secrets.toml");
        assert_eq!(secrets_problem_at(&f), None, "no file yet is fine");
        save_secrets_at(&f, &Secrets::default()).unwrap();
        assert_eq!((secrets_problem_at(&f), d.join("secrets.toml.bak").exists()), (None, false));
        fs::write(&f, "# keys\ngroq = \"made-up-key").unwrap();
        let problem = secrets_problem_at(&f).unwrap();
        assert!(problem.contains("line 2") && !problem.contains("made-up"), "{problem}");
        save_secrets_at(&f, &Secrets::default()).unwrap();
        assert_eq!(fs::read_to_string(d.join("secrets.toml.bak")).unwrap(), "# keys\ngroq = \"made-up-key");
        assert_eq!(secrets_problem_at(&f), None);
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_failed_write_keeps_the_old_file() {
        let d = folder("full");
        // The new version's longer name doesn't fit next to this one. (A
        // read-only folder wouldn't stop root, which runs the tests on GitHub.)
        let f = d.join("a".repeat(250));
        fs::write(&f, "old").unwrap();
        assert!(write_private(&f, b"new").is_err());
        assert_eq!(fs::read_to_string(&f).unwrap(), "old");
        assert_eq!(fs::read_dir(&d).unwrap().count(), 1, "nothing left behind");
        fs::remove_dir_all(&d).unwrap();
    }
}
