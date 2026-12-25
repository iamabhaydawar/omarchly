//! The application log: what Omarchly did and what went wrong, by day, in
//! `~/.local/state/omarchly/logs/2026-12-25.log`. It's for finding out why
//! something failed, so it never holds what was said, asked or answered:
//! callers log events, and error texts go through [`redact`].
//!
//! It only ever touches its own files. The system journal and audit logs
//! are the system's, and Omarchly leaves them alone.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Longest message kept on one line.
const MAX_CHARS: usize = 300;

/// The local time, which the files and lines go by.
pub fn now() -> jiff::civil::DateTime {
    jiff::Timestamp::now().to_zoned_datetime(jiff::tz::TimeZone::system()).datetime()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Info,
    Error,
}

/// Takes keys, addresses and quoted text out of an error message, and puts
/// it on one line. Providers' errors can repeat parts of a request, which
/// they put in quotes.
pub fn redact(text: &str) -> String {
    let mut out = String::new();
    let mut quote: Option<char> = None;
    for c in text.chars() {
        match quote {
            Some(end) if c == end => {
                quote = None;
                out.push_str("[…]");
                out.push(c);
            }
            Some(_) => {}
            None => {
                let end = match c {
                    '"' | '`' => Some(c),
                    '\u{201c}' => Some('\u{201d}'),
                    _ => None,
                };
                quote = end;
                out.push(if c.is_control() { ' ' } else { c });
            }
        }
    }
    if quote.is_some() {
        out.push_str("[…]");
    }
    let words: Vec<String> = out.split_whitespace().map(redact_word).collect();
    let line = words.join(" ");
    if line.chars().count() > MAX_CHARS {
        line.chars().take(MAX_CHARS).collect::<String>() + "…"
    } else {
        line
    }
}

fn redact_word(w: &str) -> String {
    if let Some((scheme, rest)) = w.split_once("://") {
        // The host says which service it was; paths and queries can be secret.
        let host = rest.split(['/', '?', '#']).next().unwrap_or("");
        let host = host.rsplit('@').next().unwrap_or(host);
        return format!("{scheme}://{host}");
    }
    if w.contains('@') && w.contains('.') {
        return "[email]".into();
    }
    // Keys and tokens: long, with letters and digits mixed.
    let core: String = w.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')).collect();
    let digits = core.chars().filter(char::is_ascii_digit).count();
    let letters = core.chars().filter(char::is_ascii_alphabetic).count();
    if ["sk-", "gsk_", "AIza", "xai-"].iter().any(|p| core.starts_with(p)) || (core.len() >= 24 && digits >= 3 && letters >= 3) {
        return "[key]".into();
    }
    w.to_string()
}

pub fn format_line(clock: &str, level: Level, message: &str) -> String {
    let tag = match level {
        Level::Info => "info ",
        Level::Error => "error",
    };
    format!("{clock} {tag} {}\n", redact(message))
}

fn file_name(day: jiff::civil::Date) -> String {
    format!("{day}.log")
}

/// Appends one line to today's file, which only the user can read.
pub fn append(dir: &Path, now: jiff::civil::DateTime, level: Level, message: &str) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    let mut options = fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let clock = format!("{:02}:{:02}:{:02}", now.hour(), now.minute(), now.second());
    options.open(dir.join(file_name(now.date())))?.write_all(format_line(&clock, level, message).as_bytes())
}

/// The log files, oldest first. Anything else in the folder is ignored.
pub fn files(dir: &Path) -> Vec<(jiff::civil::Date, PathBuf)> {
    let Ok(entries) = fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<(jiff::civil::Date, PathBuf)> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter_map(|p| {
            let day = p.file_name()?.to_str()?.strip_suffix(".log")?.parse().ok()?;
            Some((day, p))
        })
        .collect();
    out.sort();
    out
}

/// Deletes files from before the last `keep_days` days (today is one of
/// them). 0 keeps everything. Returns how many went.
pub fn purge(dir: &Path, today: jiff::civil::Date, keep_days: u32) -> usize {
    if keep_days == 0 {
        return 0;
    }
    let cutoff = today.saturating_sub(jiff::Span::new().days(keep_days.min(36_500) as i64 - 1));
    files(dir).into_iter().filter(|(day, path)| *day < cutoff && fs::remove_file(path).is_ok()).count()
}

/// Deletes every log file.
pub fn clear(dir: &Path) -> usize {
    files(dir).into_iter().filter(|(_, path)| fs::remove_file(path).is_ok()).count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("omarchly-applog-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn redacts_keys_addresses_and_quoted_text() {
        let r = redact("401 from https://api.example.com/v1/chat?key=abc for me@example.com: bad key sk-ant-REDACTED\nin \"what did Dana say about pay\"");
        assert_eq!(r, "401 from https://api.example.com for [email] bad key [key] in \"[…]\"");
        assert!(!redact("the prompt \"half a quote").contains("half"));
        assert!(!redact("token ya29a0AfB4byC3xyzXYZ0123456789").contains("ya29"));
        assert_eq!(redact("Couldn't reach the server: timed out"), "Couldn't reach the server: timed out");
        assert!(redact(&"word ".repeat(200)).chars().count() <= MAX_CHARS + 1);
    }

    #[test]
    fn appends_by_day_and_keeps_only_recent_files() {
        let dir = temp("days");
        for d in 1..=5 {
            append(&dir, date(2026, 12, d).at(9, 5, 0, 0), Level::Info, "started").unwrap();
        }
        append(&dir, date(2026, 12, 5).at(9, 6, 7, 0), Level::Error, "no microphone").unwrap();
        fs::write(dir.join("notes.txt"), "mine").unwrap();
        assert_eq!(fs::read_to_string(dir.join("2026-12-05.log")).unwrap(), "09:05:00 info  started\n09:06:07 error no microphone\n");

        assert_eq!(purge(&dir, date(2026, 12, 5), 0), 0);
        assert_eq!(purge(&dir, date(2026, 12, 5), 2), 3);
        let left: Vec<_> = files(&dir).into_iter().map(|(d, _)| d).collect();
        assert_eq!(left, vec![date(2026, 12, 4), date(2026, 12, 5)]);
        assert_eq!(clear(&dir), 2);
        assert!(dir.join("notes.txt").exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
