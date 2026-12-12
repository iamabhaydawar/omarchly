//! Finding credentials for Claude.
//!
//! Order: a key saved in Settings, then `ANTHROPIC_API_KEY` (or the variable
//! a `[[models]]` entry names), then `ANTHROPIC_AUTH_TOKEN`, then the
//! browser sign-in from `ant auth login` via
//! `ant auth print-credentials --access-token`.

use omarchly_core::config::Secrets;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Credential {
    /// Sent as `x-api-key`.
    ApiKey(String),
    /// Sent as `Authorization: Bearer`.
    Bearer(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Settings,
    Env,
    AuthToken,
    AntCli,
}

impl Source {
    pub fn describe(self) -> &'static str {
        match self {
            Source::Settings => "API key from Settings",
            Source::Env => "API key from the environment",
            Source::AuthToken => "ANTHROPIC_AUTH_TOKEN",
            Source::AntCli => "`ant auth login` sign-in",
        }
    }
}

#[derive(Default)]
pub struct CredentialCache {
    ant: Option<(String, Instant)>,
}

const ANT_TOKEN_TTL: Duration = Duration::from_secs(5 * 60);

fn env_nonempty(name: &str) -> Option<String> {
    std::env::var(name).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

impl CredentialCache {
    /// Forget the cached `ant` token (after a 401).
    pub fn invalidate(&mut self) {
        self.ant = None;
    }

    pub async fn resolve(&mut self, secrets: &Secrets, key_env: Option<&str>) -> Result<(Credential, Source), String> {
        if !secrets.anthropic_api_key.trim().is_empty() {
            return Ok((Credential::ApiKey(secrets.anthropic_api_key.trim().to_string()), Source::Settings));
        }
        let env_name = key_env.map(str::trim).filter(|k| !k.is_empty()).unwrap_or("ANTHROPIC_API_KEY");
        if let Some(k) = env_nonempty(env_name) {
            return Ok((Credential::ApiKey(k), Source::Env));
        }
        if let Some(t) = env_nonempty("ANTHROPIC_AUTH_TOKEN") {
            return Ok((Credential::Bearer(t), Source::AuthToken));
        }
        if let Some((token, at)) = &self.ant {
            if at.elapsed() < ANT_TOKEN_TTL {
                return Ok((Credential::Bearer(token.clone()), Source::AntCli));
            }
        }
        match ant_access_token().await {
            Ok(token) => {
                self.ant = Some((token.clone(), Instant::now()));
                Ok((Credential::Bearer(token), Source::AntCli))
            }
            Err(e) => Err(format!(
                "No Claude credentials. Run `ant auth login` in a terminal, or paste an API key in Settings. ({e})"
            )),
        }
    }
}

async fn ant_access_token() -> Result<String, String> {
    let out = tokio::time::timeout(
        Duration::from_secs(20),
        tokio::process::Command::new("ant").args(["auth", "print-credentials", "--access-token"]).output(),
    )
    .await
    .map_err(|_| "`ant auth print-credentials` timed out".to_string())?
    .map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { "the `ant` CLI isn't installed".to_string() } else { e.to_string() })?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() { "`ant` has no active sign-in".into() } else { err });
    }
    let token = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if token.is_empty() {
        Err("`ant` printed no token".into())
    } else {
        Ok(token)
    }
}
