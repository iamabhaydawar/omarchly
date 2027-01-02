//! Notes which commit this is built from, for "Check for updates": the
//! commit, with a + when the code had changes that weren't committed.
//! Empty when it isn't built from a git checkout.

use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn main() {
    let commit = git(&["rev-parse", "HEAD"]).unwrap_or_default();
    let edited = git(&["status", "--porcelain", "--", "../../crates", "../../Cargo.lock"]).is_some_and(|s| !s.is_empty());
    println!("cargo:rustc-env=OMARCHLY_COMMIT={commit}{}", if edited { "+" } else { "" });
    println!("cargo:rerun-if-changed=../../crates");
    // Written on every commit, checkout and pull.
    if let Some(log) = git(&["rev-parse", "--git-path", "logs/HEAD"]).filter(|p| std::path::Path::new(p).exists()) {
        println!("cargo:rerun-if-changed={log}");
    }
}
