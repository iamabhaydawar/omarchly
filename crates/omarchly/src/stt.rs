//! Speech to text for meeting audio: a Whisper API (Groq, OpenAI or any
//! OpenAI-compatible server), a local whisper.cpp server, or the offline
//! helper, which can also step in when the chosen service fails.

use crate::offline::{Offline, Online};
use omarchly_core::config::{Secrets, SttConfig, SttProvider};
use reqwest::multipart::{Form, Part};
use std::time::Duration;
use tokio::sync::watch;

/// A failed request, and whether asking again could help.
struct Failure {
    message: String,
    /// `Some`: worth another try, after this long if the service said so.
    again: Option<Option<Duration>>,
}

impl From<String> for Failure {
    fn from(message: String) -> Self {
        Failure { message, again: None }
    }
}

impl From<&str> for Failure {
    fn from(message: &str) -> Self {
        message.to_string().into()
    }
}

/// Waits between tries. Speech can't be asked for twice, so a dropped
/// connection or a limit per minute shouldn't leave a hole in the transcript.
const WAITS: [Duration; 4] = [Duration::from_secs(1), Duration::from_secs(3), Duration::from_secs(8), Duration::from_secs(20)];
/// A service asking for a longer wait than this won't help in time.
const LONGEST_WAIT: Duration = Duration::from_secs(30);
/// The wait when Omarchly is about to quit.
const HURRIED_WAIT: Duration = Duration::from_millis(300);

/// Tries after the first one when the offline helper can step in: the longer
/// waits would only hold up a live transcript.
const TRIES_BEFORE_OFFLINE: usize = 2;
/// How long an answer that's on its way may still take when quitting, if the
/// offline helper can step in.
const LAST_CHANCE: Duration = Duration::from_millis(1200);

/// What was said, and anything the user should know about how it was heard.
#[derive(Debug, PartialEq)]
pub struct Heard {
    pub text: String,
    pub notice: Option<String>,
}

/// How long to wait before try number `tried + 1`, or `None` to give up.
fn next_wait(tried: usize, again: Option<Option<Duration>>) -> Option<Duration> {
    let asked = again?;
    let wait = *WAITS.get(tried)?;
    match asked {
        Some(a) if a > LONGEST_WAIT => None,
        Some(a) => Some(a.max(wait)),
        None => Some(wait),
    }
}

/// Ends `after` this long once quitting; never before.
async fn quitting(hurry: &mut watch::Receiver<bool>, after: Duration) {
    if hurry.wait_for(|h| *h).await.is_err() {
        std::future::pending::<()>().await;
    }
    tokio::time::sleep(after).await;
}

/// Turns speech into text, trying again when the network or the service
/// fails for a moment. When `hurry` turns true (quitting), it stops waiting
/// and makes its remaining tries right away. With `offline_fallback`, speech
/// the service can't take goes to the offline helper, and so does what
/// follows until the service has had a rest.
pub async fn transcribe(client: &reqwest::Client, cfg: &SttConfig, secrets: &Secrets, offline: &Offline, wav: Vec<u8>, mut hurry: watch::Receiver<bool>) -> Result<Heard, String> {
    let backup = cfg.offline_fallback && !matches!(cfg.provider, SttProvider::Tinyasr | SttProvider::Off) && offline.installed();
    let online = if backup { offline.online() } else { Online::Up };
    if online == Online::Down {
        return hear_offline(client, cfg, offline, wav).await.map(|text| Heard { text, notice: None });
    }
    let tries = match online {
        Online::Up if backup => TRIES_BEFORE_OFFLINE,
        Online::Up => WAITS.len(),
        _ => 0,
    };
    let mut tried = 0;
    let failed = loop {
        let mut leaving = hurry.clone();
        let heard = tokio::select! {
            r = transcribe_once(client, cfg, secrets, offline, wav.clone()) => r,
            _ = quitting(&mut leaving, LAST_CHANCE), if backup => Err("The transcription service took too long.".into()),
        };
        match heard {
            Ok(text) => {
                offline.online_works();
                return Ok(Heard { text, notice: None });
            }
            Err(f) => match next_wait(tried, f.again).filter(|_| tried < tries && !(backup && *hurry.borrow())) {
                Some(wait) => {
                    tried += 1;
                    tokio::select! {
                        _ = tokio::time::sleep(wait) => {}
                        _ = quitting(&mut hurry, HURRIED_WAIT) => {}
                    }
                }
                None => break f,
            },
        }
    };
    if !backup {
        return Err(failed.message);
    }
    let news = offline.online_failed(failed.again.flatten());
    match hear_offline(client, cfg, offline, wav).await {
        Ok(text) => Ok(Heard { text, notice: news.then(|| format!("Speech is being written down on this computer for now. {}", failed.message)) }),
        Err(e) => Err(format!("{} {e}", failed.message)),
    }
}

/// Asks the offline helper, once more if it broke down.
async fn hear_offline(client: &reqwest::Client, cfg: &SttConfig, offline: &Offline, wav: Vec<u8>) -> Result<String, String> {
    let again = match ask_helper(client, cfg, offline, wav.clone()).await {
        Err(f) if f.again.is_some() => ask_helper(client, cfg, offline, wav).await,
        r => r,
    };
    again.map_err(|f| f.message)
}

async fn ask_helper(client: &reqwest::Client, cfg: &SttConfig, offline: &Offline, wav: Vec<u8>) -> Result<String, Failure> {
    let base = offline.address().await?;
    ask_local(client, &base, cfg, wav, "The offline transcriber stopped").await
}

/// whisper.cpp's way of asking, which the offline helper shares.
async fn ask_local(client: &reqwest::Client, base: &str, cfg: &SttConfig, wav: Vec<u8>, failed: &str) -> Result<String, Failure> {
    let mut form = Form::new()
        .part("file", Part::bytes(wav).file_name("audio.wav").mime_str("audio/wav").map_err(|e| e.to_string())?)
        .text("response_format", "json")
        .text("temperature", "0.0");
    if !cfg.language.trim().is_empty() {
        form = form.text("language", cfg.language.trim().to_string());
    }
    if !cfg.vocabulary.trim().is_empty() {
        form = form.text("prompt", cfg.vocabulary.trim().to_string());
    }
    // A slow computer can take a while over a long sentence.
    let resp = send(client.post(format!("{base}/inference")).multipart(form), Duration::from_secs(180), failed).await?;
    read_text(resp).await
}

/// A request that never came through is worth another try.
async fn send(rb: reqwest::RequestBuilder, limit: Duration, failed: &str) -> Result<reqwest::Response, Failure> {
    rb.timeout(limit).send().await.map_err(|e| Failure { message: format!("{failed}: {e}"), again: (!e.is_builder()).then_some(None) })
}

async fn transcribe_once(client: &reqwest::Client, cfg: &SttConfig, secrets: &Secrets, offline: &Offline, wav: Vec<u8>) -> Result<String, Failure> {
    let base = cfg.effective_base_url();
    match cfg.provider {
        SttProvider::Off => Err("transcription is off".into()),
        SttProvider::WhisperCpp => ask_local(client, &base, cfg, wav, &format!("whisper.cpp server at {base} isn't reachable")).await,
        SttProvider::Tinyasr => ask_helper(client, cfg, offline, wav).await,
        SttProvider::Groq | SttProvider::Openai | SttProvider::OpenaiCompatible => {
            if base.is_empty() {
                return Err("[transcription] base_url is empty".into());
            }
            let key = api_key(cfg, secrets);
            if key.is_none() && cfg.provider != SttProvider::OpenaiCompatible {
                let env = cfg.effective_key_env();
                return Err(format!("No transcription key: paste one in Settings or set {env}.").into());
            }
            let mut form = Form::new()
                .part("file", Part::bytes(wav).file_name("audio.wav").mime_str("audio/wav").map_err(|e| e.to_string())?)
                .text("model", cfg.model.clone())
                .text("response_format", "json")
                .text("temperature", "0");
            if !cfg.language.trim().is_empty() {
                form = form.text("language", cfg.language.trim().to_string());
            }
            if !cfg.vocabulary.trim().is_empty() {
                form = form.text("prompt", cfg.vocabulary.trim().to_string());
            }
            let mut rb = client.post(format!("{base}/audio/transcriptions")).multipart(form);
            if let Some(k) = key {
                rb = rb.bearer_auth(k);
            }
            let resp = send(rb, Duration::from_secs(60), "Couldn't reach the transcription service").await?;
            read_text(resp).await
        }
    }
}

pub fn api_key(cfg: &SttConfig, secrets: &Secrets) -> Option<String> {
    let saved = secrets.stt_key(cfg.provider).trim();
    if !saved.is_empty() {
        return Some(saved.to_string());
    }
    let env = cfg.effective_key_env();
    if env.is_empty() {
        return None;
    }
    std::env::var(env).ok().map(|k| k.trim().to_string()).filter(|k| !k.is_empty())
}

async fn read_text(resp: reqwest::Response) -> Result<String, Failure> {
    let status = resp.status();
    let asked = resp.headers().get("retry-after").and_then(|v| v.to_str().ok()?.trim().parse::<f64>().ok()).and_then(|s| Duration::try_from_secs_f64(s).ok());
    let body = resp.text().await.map_err(|e| Failure { message: format!("The transcription reply broke off: {e}"), again: Some(None) })?;
    if crate::ai::out_of_credit(status.as_u16(), &body) {
        return Err("Your transcription account is out of credit. Add credit there, or pick another service in Settings > Models & keys.".into());
    }
    if !status.is_success() {
        let passing = matches!(status.as_u16(), 408 | 429) || status.is_server_error();
        return Err(Failure {
            message: format!("transcription failed ({status}): {}", body.chars().take(240).collect::<String>()),
            again: passing.then_some(asked),
        });
    }
    let v: serde_json::Value = serde_json::from_str(&body).map_err(|_| format!("unexpected transcription reply: {}", body.chars().take(120).collect::<String>()))?;
    Ok(v["text"].as_str().unwrap_or("").trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    /// A transcription service that gives these replies, one per request.
    fn serve(replies: Vec<&'static str>) -> (SttConfig, std::thread::JoinHandle<usize>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let cfg = SttConfig { provider: SttProvider::OpenaiCompatible, base_url: format!("http://{}", listener.local_addr().unwrap()), ..Default::default() };
        let server = std::thread::spawn(move || {
            let mut served = 0;
            for reply in replies {
                let (mut s, _) = listener.accept().unwrap();
                let (mut got, mut buf) = (Vec::new(), [0u8; 4096]);
                // The form ends with "--boundary--".
                while !got.ends_with(b"--\r\n") {
                    match s.read(&mut buf) {
                        Ok(n) if n > 0 => got.extend_from_slice(&buf[..n]),
                        _ => break,
                    }
                }
                let _ = s.write_all(reply.as_bytes());
                served += 1;
            }
            served
        });
        (cfg, server)
    }

    const OK: &str = "HTTP/1.1 200 OK\r\ncontent-length: 16\r\nconnection: close\r\n\r\n{\"text\":\"hello\"}";
    const LIMITED: &str = "HTTP/1.1 429 Too Many Requests\r\nretry-after: 1\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{}";
    const LONG_LIMIT: &str = "HTTP/1.1 429 Too Many Requests\r\nretry-after: 900\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{}";
    const NO_CREDIT: &str = "HTTP/1.1 429 Too Many Requests\r\ncontent-length: 39\r\nconnection: close\r\n\r\n{\"error\":{\"type\":\"insufficient_quota\"}}";
    const BAD_KEY: &str = "HTTP/1.1 401 Unauthorized\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{}";

    async fn ask(replies: Vec<&'static str>) -> (Result<String, String>, usize) {
        let (cfg, server) = serve(replies);
        let r = transcribe(&reqwest::Client::new(), &cfg, &Secrets::default(), &Offline::default(), vec![0; 64], watch::channel(false).1).await.map(|h| h.text);
        (r, server.join().unwrap())
    }

    #[tokio::test]
    async fn a_limit_and_a_dropped_connection_are_tried_again() {
        assert_eq!(ask(vec![LIMITED, "", OK]).await, (Ok("hello".into()), 3));
    }

    #[tokio::test]
    async fn a_refusal_is_final() {
        for reply in [BAD_KEY, LONG_LIMIT, NO_CREDIT] {
            let (r, asked) = ask(vec![reply]).await;
            assert!(r.is_err());
            assert_eq!(asked, 1);
        }
    }

    #[tokio::test]
    async fn quitting_cuts_the_waits_short() {
        // Three failures would wait 12 seconds.
        let (cfg, server) = serve(vec!["", "", "", OK]);
        let (quit, hurry) = watch::channel(false);
        let asked = std::time::Instant::now();
        let (client, secrets, offline) = (reqwest::Client::new(), Secrets::default(), Offline::default());
        let heard = transcribe(&client, &cfg, &secrets, &offline, vec![0; 64], hurry);
        let quitting = async {
            tokio::time::sleep(Duration::from_millis(200)).await;
            quit.send_replace(true);
        };
        let (heard, _) = tokio::join!(heard, quitting);
        assert_eq!(heard.map(|h| h.text), Ok("hello".into()));
        assert!(asked.elapsed() < Duration::from_millis(2000), "{:?}", asked.elapsed());
        assert_eq!(server.join().unwrap(), 4);
    }

    /// The helper: another service like the one above, started by a script.
    fn helper(name: &str, replies: Vec<&'static str>) -> (Offline, std::thread::JoinHandle<usize>) {
        let (cfg, server) = serve(replies);
        (Offline::script(name, &format!("echo {}; read wait", cfg.base_url)), server)
    }

    const LOCAL: &str = "HTTP/1.1 200 OK\r\ncontent-length: 16\r\nconnection: close\r\n\r\n{\"text\":\"local\"}";

    #[tokio::test]
    async fn speech_goes_to_the_offline_helper_while_the_service_fails() {
        // The second piece of speech doesn't bother the service at all.
        for (name, replies) in [("dropped", vec!["", "", ""]), ("limit", vec![LONG_LIMIT]), ("key", vec![BAD_KEY])] {
            let tries = replies.len();
            let ((mut cfg, server), (offline, local)) = (serve(replies), helper(name, vec![LOCAL, LOCAL]));
            cfg.offline_fallback = true;
            let (client, secrets) = (reqwest::Client::new(), Secrets::default());
            let first = transcribe(&client, &cfg, &secrets, &offline, vec![0; 64], watch::channel(false).1).await.unwrap();
            assert_eq!(first.text, "local");
            assert!(first.notice.unwrap().contains("on this computer"));
            let second = transcribe(&client, &cfg, &secrets, &offline, vec![0; 64], watch::channel(false).1).await;
            assert_eq!(second, Ok(Heard { text: "local".into(), notice: None }));
            assert_eq!((server.join().unwrap(), local.join().unwrap()), (tries, 2));
        }
    }

    #[tokio::test]
    async fn quitting_turns_to_the_offline_helper_at_once() {
        // A service that never answers.
        let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let cfg = SttConfig { provider: SttProvider::OpenaiCompatible, base_url: format!("http://{}", silent.local_addr().unwrap()), offline_fallback: true, ..Default::default() };
        let (offline, _local) = helper("quit", vec![LOCAL]);
        let asked = std::time::Instant::now();
        let heard = transcribe(&reqwest::Client::new(), &cfg, &Secrets::default(), &offline, vec![0; 64], watch::channel(true).1).await;
        assert_eq!(heard.unwrap().text, "local");
        assert!(asked.elapsed() < Duration::from_millis(2000), "{:?}", asked.elapsed());
    }

    #[tokio::test]
    async fn the_offline_helper_can_be_the_only_one() {
        let (offline, local) = helper("only", vec![LOCAL]);
        let cfg = SttConfig { provider: SttProvider::Tinyasr, ..Default::default() };
        let heard = transcribe(&reqwest::Client::new(), &cfg, &Secrets::default(), &offline, vec![0; 64], watch::channel(false).1).await;
        assert_eq!((heard.unwrap().text.as_str(), local.join().unwrap()), ("local", 1));
    }

    #[test]
    fn waits_grow_and_end() {
        let s = |n| Some(Duration::from_secs(n));
        assert_eq!(next_wait(0, None), None);
        assert_eq!(next_wait(0, Some(None)), s(1));
        assert_eq!(next_wait(0, Some(s(5))), s(5));
        assert_eq!(next_wait(3, Some(s(5))), s(20));
        assert_eq!(next_wait(4, Some(None)), None);
        assert_eq!(next_wait(0, Some(s(31))), None);
    }
}
