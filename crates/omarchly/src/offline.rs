//! The optional offline transcriber: a separate program (`offline-helper/`,
//! under its own licence) that Omarchly starts when it's needed and talks to
//! over localhost, the way it talks to whisper.cpp.

use crate::paths;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::{Child, Command};

pub const NOT_INSTALLED: &str = "The offline transcriber isn't installed: run offline-helper/install.sh in Omarchly's folder.";

/// How long the online service is left alone after it failed.
const REST: Duration = Duration::from_secs(60);

/// How much to ask of the online service for the next piece of speech.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Online {
    /// It works, as far as anyone knows.
    Up,
    /// It failed a while ago: one try, to see if it's back.
    Check,
    /// It failed just now.
    Down,
}

#[derive(Default)]
pub struct Offline {
    /// The program to run instead of the installed one (tests).
    program: Option<PathBuf>,
    /// The helper and its address, while it runs.
    running: tokio::sync::Mutex<Option<(Child, String)>>,
    /// Set while the online service is failing: when to ask it again.
    ask_again: std::sync::Mutex<Option<Instant>>,
}

impl Offline {
    fn program(&self) -> Option<PathBuf> {
        self.program.clone().or_else(paths::offline_helper)
    }

    pub fn installed(&self) -> bool {
        self.program().is_some()
    }

    pub fn online(&self) -> Online {
        match *self.ask_again.lock().unwrap() {
            None => Online::Up,
            Some(at) if at > Instant::now() => Online::Down,
            Some(_) => Online::Check,
        }
    }

    pub fn online_works(&self) {
        *self.ask_again.lock().unwrap() = None;
    }

    /// Notes that the online service failed, and how long it asked to be left
    /// alone, if it did. True if that's news.
    pub fn online_failed(&self, asked: Option<Duration>) -> bool {
        let rest = asked.unwrap_or(REST).clamp(REST, Duration::from_secs(3600));
        self.ask_again.lock().unwrap().replace(Instant::now() + rest).is_none()
    }

    /// The helper's address, starting it if it isn't running. It ends with
    /// Omarchly, whichever way that ends, because its input closes.
    pub async fn address(&self) -> Result<String, String> {
        let mut running = self.running.lock().await;
        if let Some((child, address)) = running.as_mut() {
            if matches!(child.try_wait(), Ok(None)) {
                return Ok(address.clone());
            }
        }
        *running = None;
        let program = self.program().ok_or(NOT_INSTALLED)?;
        let failed = |e: String| format!("The offline transcriber didn't start: {e}");
        let mut child = Command::new(program)
            .arg("--with-parent")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| failed(e.to_string()))?;
        let mut line = String::new();
        let mut out = BufReader::new(child.stdout.take().expect("piped"));
        match tokio::time::timeout(Duration::from_secs(20), out.read_line(&mut line)).await {
            Ok(Ok(n)) if n > 0 => {}
            Ok(_) => {
                let mut why = String::new();
                let _ = child.stderr.take().expect("piped").read_to_string(&mut why).await;
                return Err(failed(why.trim().to_string()));
            }
            Err(_) => return Err(failed("it took too long".into())),
        }
        let address = line.trim().to_string();
        *running = Some((child, address.clone()));
        Ok(address)
    }
}

#[cfg(test)]
impl Offline {
    /// Runs this shell script as the helper.
    pub fn script(name: &str, script: &str) -> Offline {
        let file = std::env::temp_dir().join(format!("omarchly-offline-test-{name}-{}", std::process::id()));
        // Written by another program: a file this one has open for writing can
        // be passed on to what other tests start, and then it can't be run.
        let write = r#"printf '#!/bin/sh\n%s\n' "$1" > "$0" && chmod 755 "$0""#;
        assert!(std::process::Command::new("sh").args(["-c", write]).arg(&file).arg(script).status().unwrap().success());
        Offline { program: Some(file), ..Default::default() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failing_service_is_left_alone_for_a_while() {
        let o = Offline::default();
        assert_eq!(o.online(), Online::Up);
        assert!(o.online_failed(None));
        assert_eq!(o.online(), Online::Down);
        assert!(!o.online_failed(Some(Duration::from_secs(900))), "said twice");
        assert!(o.ask_again.lock().unwrap().unwrap() > Instant::now() + Duration::from_secs(890));
        *o.ask_again.lock().unwrap() = Some(Instant::now());
        assert_eq!(o.online(), Online::Check);
        o.online_works();
        assert_eq!(o.online(), Online::Up);
    }

    #[tokio::test]
    async fn the_helper_is_started_once_and_again_after_a_crash() {
        let o = Offline::script("once", "echo http://$$; read wait");
        let first = o.address().await.unwrap();
        assert_eq!(o.address().await.unwrap(), first);
        o.running.lock().await.as_mut().unwrap().0.kill().await.unwrap();
        assert_ne!(o.address().await.unwrap(), first);
    }

    #[tokio::test]
    async fn a_helper_that_cant_start_says_why() {
        let o = Offline::script("broken", "echo 'no offline model' >&2; exit 1");
        assert_eq!(o.address().await.unwrap_err(), "The offline transcriber didn't start: no offline model");
    }
}
