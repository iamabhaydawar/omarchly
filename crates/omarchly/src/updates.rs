//! "Check for updates": compares the running build with the newest version
//! on GitHub, and installs that one in a terminal.

use std::path::Path;
use std::process::{Command, Output};

/// The commit this was built from, with a + if the code had been changed
/// (see build.rs). Empty when unknown.
const BUILT: &str = env!("OMARCHLY_COMMIT");
/// Where the newest version is fetched to. A ref of its own, so a check
/// changes nothing else in the folder.
const LATEST: &str = "refs/omarchly/latest";

#[derive(Debug, PartialEq)]
pub struct Found {
    /// Commits on GitHub that this build doesn't have.
    pub new: u32,
    /// This build has changes that aren't on GitHub.
    pub own_changes: bool,
}

/// "0.1.0 (6b8ba77)".
pub fn version() -> String {
    let version = env!("CARGO_PKG_VERSION");
    match BUILT.get(..7) {
        Some(short) => format!("{version} ({short}{})", if BUILT.ends_with('+') { ", changed" } else { "" }),
        None => version.into(),
    }
}

/// Fetches the newest version and compares this build with it.
pub fn check(dir: &Path) -> Result<Found, String> {
    compare(dir, BUILT)
}

fn git(dir: &Path, args: &[&str]) -> Result<Output, String> {
    // Nobody is there to answer a question about a password or a key.
    Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ASKPASS", "true")
        .env("GIT_SSH_COMMAND", "ssh -o BatchMode=yes -o ConnectTimeout=10")
        .output()
        .map_err(|e| format!("git: {e}"))
}

fn count(dir: &Path, range: &str) -> Result<u32, String> {
    let out = git(dir, &["rev-list", "--count", range])?;
    String::from_utf8_lossy(&out.stdout).trim().parse().map_err(|_| String::from_utf8_lossy(&out.stderr).trim().to_string())
}

/// The address anyone can fetch a public GitHub project from, for one that
/// was cloned with an SSH key.
fn public_url(url: &str) -> Option<String> {
    let path = url.strip_prefix("git@github.com:").or_else(|| url.strip_prefix("ssh://git@github.com/"))?;
    Some(format!("https://github.com/{path}"))
}

fn compare(dir: &Path, built: &str) -> Result<Found, String> {
    let out = git(dir, &["config", "--get", "remote.origin.url"])?;
    let url = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if url.is_empty() {
        return Err(format!("{} isn't linked to a GitHub project", dir.display()));
    }
    let mut error = String::new();
    // HEAD there is its main branch, whichever branch this folder is on.
    let fetched = public_url(&url).into_iter().chain([url]).any(|u| match git(dir, &["fetch", "--quiet", "--no-tags", &u, &format!("+HEAD:{LATEST}")]) {
        Ok(o) if o.status.success() => true,
        Ok(o) => {
            error = String::from_utf8_lossy(&o.stderr).trim().to_string();
            false
        }
        Err(e) => {
            error = e;
            false
        }
    });
    if !fetched {
        return Err(error);
    }
    let commit = built.trim_end_matches('+');
    let known = !commit.is_empty() && git(dir, &["cat-file", "-e", &format!("{commit}^{{commit}}")])?.status.success();
    let from = if known { commit } else { "HEAD" };
    Ok(Found { new: count(dir, &format!("{from}..{LATEST}"))?, own_changes: built.ends_with('+') || count(dir, &format!("{LATEST}..{from}"))? > 0 })
}

/// Opens a terminal that installs the version `check` fetched and restarts
/// Omarchly. False when there's no terminal to open.
pub fn install(dir: &Path) -> bool {
    let run = ["bash", "-c", include_str!("update.sh"), "omarchly-update"];
    let spawn = |terminal: &str, args: &[&str]| Command::new(terminal).args(args).args(run).arg(dir).spawn().is_ok();
    spawn("xdg-terminal-exec", &[]) || spawn("alacritty", &["-e"])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(dir: &Path, args: &[&str]) -> String {
        let id = ["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", "-c", "init.defaultBranch=main"];
        let out = Command::new("git").arg("-C").arg(dir).args(id).args(args).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    fn commit(dir: &Path, name: &str) -> String {
        run(dir, &["commit", "--quiet", "--allow-empty", "-m", name]);
        run(dir, &["rev-parse", "HEAD"])
    }

    #[test]
    fn finds_new_commits_whatever_the_folder_is_on() {
        let tmp = std::env::temp_dir().join(format!("omarchly-updates-{}", std::process::id()));
        let (hub, mine) = (tmp.join("hub"), tmp.join("mine"));
        std::fs::create_dir_all(&hub).unwrap();
        run(&hub, &["init", "--quiet"]);
        let first = commit(&hub, "one");
        run(&tmp, &["clone", "--quiet", "hub", "mine"]);
        assert_eq!(compare(&mine, &first), Ok(Found { new: 0, own_changes: false }));
        assert_eq!(compare(&mine, &format!("{first}+")), Ok(Found { new: 0, own_changes: true }));

        commit(&hub, "two");
        commit(&hub, "three");
        // On a branch GitHub doesn't have, with a commit of its own.
        run(&mine, &["checkout", "--quiet", "-b", "work"]);
        let own = commit(&mine, "mine");
        assert_eq!(compare(&mine, &first), Ok(Found { new: 2, own_changes: false }));
        assert_eq!(compare(&mine, &own), Ok(Found { new: 2, own_changes: true }));
        // Pulled but not installed yet: the running build is what counts.
        run(&mine, &["checkout", "--quiet", "main"]);
        run(&mine, &["pull", "--quiet"]);
        assert_eq!(compare(&mine, &first), Ok(Found { new: 2, own_changes: false }));
        // A build from nowhere known: the folder is the best guess.
        assert_eq!(compare(&mine, ""), Ok(Found { new: 0, own_changes: false }));
        assert_eq!(compare(&mine, "0123456789012345678901234567890123456789"), Ok(Found { new: 0, own_changes: false }));

        run(&mine, &["remote", "set-url", "origin", "/nowhere/at/all"]);
        assert!(compare(&mine, &first).is_err());
        run(&mine, &["remote", "remove", "origin"]);
        assert!(compare(&mine, &first).unwrap_err().contains("isn't linked"));
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn a_project_cloned_with_a_key_is_fetched_without_one() {
        let public = Some("https://github.com/me/omarchly.git".to_string());
        assert_eq!(public_url("git@github.com:me/omarchly.git"), public);
        assert_eq!(public_url("ssh://git@github.com/me/omarchly.git"), public);
        assert_eq!(public_url("https://github.com/me/omarchly.git"), None);
    }
}
