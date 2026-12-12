//! The engine: everything that isn't drawing. It runs on a tokio runtime,
//! takes `EngineCmd`s from the UI and sends back `UiEvent`s.

use crate::ai::{self, AiEvent, AiRequest};
use crate::capture::{self, CaptureMsg};
use crate::creds::CredentialCache;
use crate::{files, paths, screenshot, stt};
use omarchly_core::attach::{self, Attachment, RenderOptions};
use omarchly_core::models::{self, Profile};
use omarchly_core::audio::{duration_ms, wav_encode, SAMPLE_RATE};
use omarchly_core::claude::{ChatTurn, Role};
use omarchly_core::cli::Switch;
use omarchly_core::config::{Config, OverlayDuringCapture, Secrets, SttProvider};
use omarchly_core::prompts::{self, Action, Mode};
use omarchly_core::session::{Exchange, SessionLog};
use omarchly_core::transcript::{looks_like_question, Speaker, Transcript, Utterance};
use omarchly_core::vad::Segment;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, Mutex, Semaphore};
use tokio::task::JoinHandle;

/// Whether a request takes a screenshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreenUse {
    No,
    /// Follow `[assistant] include_screen`.
    Auto,
    Monitor,
    Region,
}

#[derive(Debug)]
pub enum EngineCmd {
    Act { action: Action, screen: ScreenUse },
    Listen(Switch),
    StopAnswer,
    Clear,
    SetMode(String),
    SetReasoning(Switch),
    /// Use this model for the current Fast/Reasoning slot.
    SetModel(String),
    Attach(Vec<PathBuf>),
    Detach(Detach),
    Reload,
    SaveSecrets(Secrets),
    /// (section, key, TOML value) edits from the settings panel.
    SaveConfig(Vec<(String, String, String)>),
    Quit(async_channel::Sender<()>),
}

#[derive(Debug, Clone)]
pub enum Detach {
    All,
    Id(u64),
    Name(String),
}

/// An attached file as the chips show it.
#[derive(Debug, Clone)]
pub struct AttachInfo {
    pub id: u64,
    pub name: String,
    pub summary: String,
    pub uploaded: bool,
}

#[derive(Debug)]
pub enum UiEvent {
    Config { config: Box<Config>, modes: Vec<Mode>, warning: Option<String> },
    Notice(String),
    Error(String),
    Listening(bool),
    Levels { you: f32, them: f32 },
    Line(Utterance),
    Busy(Option<String>),
    AnswerStart { title: String, request: String },
    AnswerModel(String),
    AnswerText(String),
    AnswerFallback { from: String, to: String },
    AnswerDone { stop: String },
    AnswerError(String),
    /// Get the overlay out of the screenshot, then reply on `ack`.
    BeginCapture { mode: OverlayDuringCapture, ack: async_channel::Sender<()> },
    EndCapture,
    Mode(String),
    Reasoning(bool),
    /// The model menu and the two chosen references.
    Models { menu: Vec<Profile>, fast: String, reasoning: String },
    Attachments(Vec<AttachInfo>),
    Credentials(String),
    SessionSaved(PathBuf),
    Cleared,
}

struct Finished {
    action: Action,
    at_ms: u64,
    answer: String,
    stop: String,
    ok: bool,
}

type SttResult = (Speaker, Segment, Result<String, String>);

/// Results of background work: reading files, uploads, discovery.
enum SideMsg {
    Loaded(Result<Attachment, String>),
    Uploaded { id: u64, result: Result<String, String> },
    Discovered(Vec<Profile>, Vec<String>),
}

pub struct Engine {
    cfg: Config,
    secrets: Secrets,
    mode: String,
    reasoning: bool,
    discovered: Vec<Profile>,
    attachments: Vec<Attachment>,
    next_attachment: u64,
    uploading: HashSet<u64>,
    side_tx: mpsc::UnboundedSender<SideMsg>,
    client: reqwest::Client,
    creds: Arc<Mutex<CredentialCache>>,
    ui: async_channel::Sender<UiEvent>,
    transcript: Transcript,
    log: SessionLog,
    history: Vec<ChatTurn>,
    session_start: Instant,
    sources: Vec<(Speaker, capture::Source)>,
    cap_tx: mpsc::UnboundedSender<CaptureMsg>,
    stt_tx: mpsc::UnboundedSender<SttResult>,
    stt_slots: Arc<Semaphore>,
    done_tx: mpsc::UnboundedSender<Finished>,
    answer: Option<JoinHandle<()>>,
    last_auto: Option<Instant>,
    last_stt_error: Option<Instant>,
    dirty: bool,
    last_save: Instant,
}

fn now_strings() -> (String, String) {
    match gtk::glib::DateTime::now_local() {
        Ok(dt) => (
            dt.format("%Y-%m-%d %H:%M").map(|s| s.to_string()).unwrap_or_default(),
            dt.format("%Y-%m-%d_%H-%M-%S").map(|s| s.to_string()).unwrap_or_else(|_| "session".into()),
        ),
        Err(_) => ("unknown time".into(), format!("session-{}", std::process::id())),
    }
}

impl Engine {
    pub fn new(ui: async_channel::Sender<UiEvent>) -> (Engine, EngineChannels) {
        let (cfg, warning) = paths::load_config();
        let secrets = paths::load_secrets();
        let (cap_tx, cap_rx) = mpsc::unbounded_channel();
        let (stt_tx, stt_rx) = mpsc::unbounded_channel();
        let (done_tx, done_rx) = mpsc::unbounded_channel();
        let (side_tx, side_rx) = mpsc::unbounded_channel();
        let (started, stem) = now_strings();
        let mode = cfg.assistant.mode.clone();
        let reasoning = cfg.ai.reasoning;
        let engine = Engine {
            log: SessionLog::new(started, stem, mode.clone()),
            mode,
            reasoning,
            discovered: Vec::new(),
            attachments: Vec::new(),
            next_attachment: 1,
            uploading: HashSet::new(),
            side_tx,
            secrets,
            client: ai::http_client(),
            creds: Arc::new(Mutex::new(CredentialCache::default())),
            ui,
            transcript: Transcript::new(),
            history: Vec::new(),
            session_start: Instant::now(),
            sources: Vec::new(),
            cap_tx,
            stt_tx,
            stt_slots: Arc::new(Semaphore::new(3)),
            done_tx,
            answer: None,
            last_auto: None,
            last_stt_error: None,
            dirty: false,
            last_save: Instant::now(),
            cfg,
        };
        engine.send_config(warning);
        (engine, EngineChannels { cap_rx, stt_rx, done_rx, side_rx })
    }

    fn send(&self, ev: UiEvent) {
        let _ = self.ui.try_send(ev);
    }

    fn send_config(&self, warning: Option<String>) {
        let modes = prompts::all_modes(&self.cfg.modes);
        self.send(UiEvent::Config { config: Box::new(self.cfg.clone()), modes, warning });
        self.send(UiEvent::Mode(self.mode.clone()));
        self.send(UiEvent::Reasoning(self.reasoning));
        self.send_models();
    }

    fn send_models(&self) {
        self.send(UiEvent::Models {
            menu: models::menu(&self.cfg, &self.discovered),
            fast: self.cfg.ai.fast_model.clone(),
            reasoning: self.cfg.ai.reasoning_model.clone(),
        });
    }

    /// The model answering now: the reasoning model when Reasoning is on.
    fn active_profile(&self) -> Result<Profile, String> {
        let r = if self.reasoning { &self.cfg.ai.reasoning_model } else { &self.cfg.ai.fast_model };
        models::resolve(&self.cfg, r)
    }

    fn uses_claude(&self) -> bool {
        [&self.cfg.ai.fast_model, &self.cfg.ai.reasoning_model]
            .iter()
            .any(|r| models::resolve(&self.cfg, r).map(|p| p.is_claude()).unwrap_or(false))
    }

    fn elapsed_ms(&self) -> u64 {
        self.session_start.elapsed().as_millis() as u64
    }

    fn listening(&self) -> bool {
        !self.sources.is_empty()
    }

    pub async fn run(mut self, cmds: async_channel::Receiver<EngineCmd>, mut ch: EngineChannels) {
        self.check_credentials();
        self.discover();
        let mut tick = tokio::time::interval(Duration::from_millis(200));
        loop {
            tokio::select! {
                cmd = cmds.recv() => match cmd {
                    Ok(EngineCmd::Quit(ack)) => {
                        self.shutdown();
                        let _ = ack.send(()).await;
                        break;
                    }
                    Ok(cmd) => self.handle(cmd).await,
                    Err(_) => { self.shutdown(); break; }
                },
                Some(msg) = ch.cap_rx.recv() => self.on_capture(msg),
                Some(res) = ch.stt_rx.recv() => self.on_transcribed(res),
                Some(done) = ch.done_rx.recv() => self.on_finished(done),
                Some(msg) = ch.side_rx.recv() => self.on_side(msg),
                _ = tick.tick() => self.on_tick(),
            }
        }
    }

    async fn handle(&mut self, cmd: EngineCmd) {
        match cmd {
            EngineCmd::Act { action, screen } => self.act(action, screen),
            EngineCmd::Listen(sw) => {
                let on = match sw {
                    Switch::On => true,
                    Switch::Off => false,
                    Switch::Toggle => !self.listening(),
                };
                if on {
                    self.start_listening();
                } else {
                    self.stop_listening();
                }
            }
            EngineCmd::StopAnswer => {
                if let Some(h) = self.answer.take() {
                    h.abort();
                    self.send(UiEvent::AnswerDone { stop: "stopped".into() });
                }
            }
            EngineCmd::Clear => self.clear(),
            EngineCmd::SetMode(name) => {
                let modes = prompts::all_modes(&self.cfg.modes);
                match modes.iter().find(|m| m.name == name || m.label.eq_ignore_ascii_case(&name)) {
                    Some(m) => {
                        self.mode = m.name.clone();
                        self.log.mode = m.label.clone();
                        let _ = paths::update_config_keys(&[("assistant", "mode", paths::toml_string(&m.name))]);
                        self.send(UiEvent::Mode(m.name.clone()));
                    }
                    None => {
                        let names: Vec<_> = modes.iter().map(|m| m.name.as_str()).collect();
                        self.send(UiEvent::Error(format!("No mode '{name}'. Modes: {}", names.join(", "))));
                    }
                }
            }
            EngineCmd::SetReasoning(sw) => {
                self.reasoning = match sw {
                    Switch::On => true,
                    Switch::Off => false,
                    Switch::Toggle => !self.reasoning,
                };
                self.cfg.ai.reasoning = self.reasoning;
                let _ = paths::update_config_keys(&[("ai", "reasoning", self.reasoning.to_string())]);
                self.send(UiEvent::Reasoning(self.reasoning));
                self.send_models();
                self.check_credentials();
            }
            EngineCmd::SetModel(reference) => self.set_model(&reference),
            EngineCmd::Attach(paths) => {
                for path in paths {
                    let id = self.next_attachment;
                    self.next_attachment += 1;
                    let tx = self.side_tx.clone();
                    tokio::spawn(async move {
                        let _ = tx.send(SideMsg::Loaded(files::load(id, &path).await));
                    });
                }
            }
            EngineCmd::Detach(what) => {
                let before = self.attachments.len();
                match &what {
                    Detach::All => self.attachments.clear(),
                    Detach::Id(id) => self.attachments.retain(|a| a.id != *id),
                    Detach::Name(n) => self.attachments.retain(|a| a.name != *n),
                }
                if self.attachments.len() == before && !matches!(what, Detach::All) {
                    self.send(UiEvent::Error("No attached file by that name.".into()));
                }
                self.send_attachments();
            }
            EngineCmd::Reload => self.reload().await,
            EngineCmd::SaveSecrets(secrets) => {
                match paths::save_secrets(&secrets) {
                    Ok(()) => {
                        self.secrets = secrets;
                        self.creds.lock().await.invalidate();
                        self.send(UiEvent::Notice("Keys saved.".into()));
                    }
                    Err(e) => self.send(UiEvent::Error(format!("Couldn't save keys: {e}"))),
                }
                self.check_credentials();
                self.discover();
                self.ensure_uploads();
            }
            EngineCmd::SaveConfig(edits) => {
                let refs: Vec<(&str, &str, String)> = edits.iter().map(|(s, k, v)| (s.as_str(), k.as_str(), v.clone())).collect();
                match paths::update_config_keys(&refs) {
                    Ok(()) => self.reload().await,
                    Err(e) => self.send(UiEvent::Error(e)),
                }
            }
            EngineCmd::Quit(_) => unreachable!("handled in run"),
        }
    }

    async fn reload(&mut self) {
        let (cfg, warning) = paths::load_config();
        let restart = self.listening() && cfg.audio != self.cfg.audio;
        self.cfg = cfg;
        self.secrets = paths::load_secrets();
        self.mode = self.cfg.assistant.mode.clone();
        self.reasoning = self.cfg.ai.reasoning;
        self.send_config(warning);
        self.discover();
        self.ensure_uploads();
        if restart {
            self.stop_listening();
            self.start_listening();
        }
        self.check_credentials();
    }

    /// Reports which credentials will be used, without holding up the engine
    /// (finding the `ant` sign-in runs a program).
    fn check_credentials(&self) {
        let (cfg, secrets, creds, ui) = (self.cfg.clone(), self.secrets.clone(), self.creds.clone(), self.ui.clone());
        let profile = self.active_profile();
        tokio::spawn(async move {
            let text = credentials_summary(&cfg, profile, &secrets, &creds).await;
            let _ = ui.try_send(UiEvent::Credentials(text));
        });
    }
}

async fn credentials_summary(cfg: &Config, profile: Result<Profile, String>, secrets: &Secrets, creds: &Mutex<CredentialCache>) -> String {
    let ai = match profile {
        Err(e) => e,
        Ok(p) if p.is_claude() => match creds.lock().await.resolve(secrets, p.key_env.as_deref()).await {
            Ok((_, source)) => format!("{}: {}", p.label, source.describe()),
            Err(_) => format!("{}: no credentials yet (run `ant auth login` or paste a key)", p.label),
        },
        Ok(p) if p.provider.is_local() => format!("{}: local server at {}", p.label, p.base_url(&cfg.providers)),
        Ok(p) => match ai::provider_key(&p, secrets) {
            Some(_) => format!("{}: key found", p.label),
            None => format!("{}: no {} key yet (Settings or {})", p.label, p.provider.label(), p.provider.key_env()),
        },
    };
    let t = &cfg.transcription;
    let speech = match t.provider {
        SttProvider::Off => "Transcription: off".to_string(),
        SttProvider::WhisperCpp => format!("Transcription: whisper.cpp at {}", t.effective_base_url()),
        p => match stt::api_key(t, secrets) {
            Some(_) => format!("Transcription: {p:?} key found"),
            None if p == SttProvider::OpenaiCompatible => format!("Transcription: {}", t.effective_base_url()),
            None => format!("Transcription: no {p:?} key ({} or Settings)", t.effective_key_env()),
        },
    };
    format!("{ai}\n{speech}")
}

impl Engine {
    // ----- models -----

    fn set_model(&mut self, reference: &str) {
        let profile = match models::resolve(&self.cfg, reference) {
            Ok(p) => p,
            Err(e) => return self.send(UiEvent::Error(e)),
        };
        let key = if self.reasoning { "reasoning_model" } else { "fast_model" };
        if self.reasoning {
            self.cfg.ai.reasoning_model = profile.reference.clone();
        } else {
            self.cfg.ai.fast_model = profile.reference.clone();
        }
        if let Err(e) = paths::update_config_keys(&[("ai", key, paths::toml_string(&profile.reference))]) {
            self.send(UiEvent::Error(e));
        }
        let slot = if self.reasoning { "Reasoning" } else { "Fast" };
        self.send(UiEvent::Notice(format!("{slot} model: {}", profile.label)));
        self.send_models();
        self.check_credentials();
        self.ensure_uploads();
    }

    fn discover(&self) {
        if !self.cfg.providers.discover {
            return;
        }
        let (client, cfg, secrets, creds, tx) = (self.client.clone(), self.cfg.clone(), self.secrets.clone(), self.creds.clone(), self.side_tx.clone());
        tokio::spawn(async move {
            let (found, notes) = ai::discover(&client, &cfg, &secrets, &creds).await;
            let _ = tx.send(SideMsg::Discovered(found, notes));
        });
    }

    // ----- attachments -----

    fn send_attachments(&self) {
        let infos = self
            .attachments
            .iter()
            .map(|a| AttachInfo { id: a.id, name: a.name.clone(), summary: a.summary.clone(), uploaded: a.file_id.is_some() })
            .collect();
        self.send(UiEvent::Attachments(infos));
    }

    /// Uploads data files for Claude's code execution when a Claude model is
    /// chosen and code execution is on.
    fn ensure_uploads(&mut self) {
        if !self.cfg.files.code_execution || !self.uses_claude() {
            return;
        }
        for a in &self.attachments {
            if !a.analyzable || a.file_id.is_some() || self.uploading.contains(&a.id) {
                continue;
            }
            self.uploading.insert(a.id);
            let (client, secrets, creds, tx) = (self.client.clone(), self.secrets.clone(), self.creds.clone(), self.side_tx.clone());
            let (id, path, name, media_type) = (a.id, a.path.clone(), a.name.clone(), a.media_type.clone());
            tokio::spawn(async move {
                let result = match tokio::fs::read(&path).await {
                    Ok(bytes) => ai::upload_to_claude(&client, &secrets, &creds, &name, &media_type, bytes).await,
                    Err(e) => Err(e.to_string()),
                };
                let _ = tx.send(SideMsg::Uploaded { id, result });
            });
        }
    }

    fn on_side(&mut self, msg: SideMsg) {
        match msg {
            SideMsg::Loaded(Ok(a)) => {
                let note = format!("Attached {} ({}).", a.name, a.summary);
                self.attachments.retain(|b| b.path != a.path);
                self.attachments.push(a);
                self.send(UiEvent::Notice(note));
                self.send_attachments();
                self.ensure_uploads();
            }
            SideMsg::Loaded(Err(e)) => self.send(UiEvent::Error(e)),
            SideMsg::Uploaded { id, result } => {
                self.uploading.remove(&id);
                match result {
                    Ok(file_id) => {
                        if let Some(a) = self.attachments.iter_mut().find(|a| a.id == id) {
                            a.file_id = Some(file_id);
                        }
                        self.send_attachments();
                    }
                    Err(e) => self.send(UiEvent::Error(format!(
                        "Couldn't upload the file for code execution, so Claude will see a preview instead: {e}"
                    ))),
                }
            }
            SideMsg::Discovered(found, notes) => {
                self.discovered = found;
                self.send_models();
                if !notes.is_empty() {
                    self.send(UiEvent::Notice(format!("Couldn't list some models: {}", notes.join("; "))));
                }
            }
        }
    }

    // ----- listening -----

    fn start_listening(&mut self) {
        if self.listening() {
            return;
        }
        let t = &self.cfg.transcription;
        if t.provider == SttProvider::Off {
            self.send(UiEvent::Error("Transcription is off ([transcription] provider = \"off\").".into()));
            return;
        }
        if matches!(t.provider, SttProvider::Groq | SttProvider::Openai) && stt::api_key(t, &self.secrets).is_none() {
            self.send(UiEvent::Error(format!(
                "Listening needs a transcription key: paste a {:?} key in Settings or set {}.",
                t.provider,
                t.effective_key_env()
            )));
            return;
        }
        let base = self.elapsed_ms();
        let mut wanted = Vec::new();
        if self.cfg.audio.capture_mic {
            wanted.push(Speaker::You);
        }
        if self.cfg.audio.capture_system {
            wanted.push(Speaker::Them);
        }
        if wanted.is_empty() {
            self.send(UiEvent::Error("Both capture_mic and capture_system are off in [audio].".into()));
            return;
        }
        for speaker in wanted {
            match capture::start(&self.cfg.audio, speaker, base, self.cap_tx.clone()) {
                Ok(src) => self.sources.push((speaker, src)),
                Err(e) => self.send(UiEvent::Error(e)),
            }
        }
        self.send(UiEvent::Listening(self.listening()));
    }

    fn stop_listening(&mut self) {
        if !self.listening() {
            return;
        }
        for (_, s) in self.sources.drain(..) {
            s.stop();
        }
        self.send(UiEvent::Listening(false));
        self.save_session();
    }

    fn on_capture(&mut self, msg: CaptureMsg) {
        match msg {
            CaptureMsg::Segment { speaker, segment } => {
                if duration_ms(segment.samples.len(), SAMPLE_RATE) < 300 || self.cfg.transcription.provider == SttProvider::Off {
                    return;
                }
                let client = self.client.clone();
                let cfg = self.cfg.transcription.clone();
                let secrets = self.secrets.clone();
                let tx = self.stt_tx.clone();
                let slots = self.stt_slots.clone();
                tokio::spawn(async move {
                    let _permit = slots.acquire_owned().await;
                    let wav = wav_encode(&segment.samples, SAMPLE_RATE);
                    let res = stt::transcribe(&client, &cfg, &secrets, wav).await;
                    let _ = tx.send((speaker, segment, res));
                });
            }
            CaptureMsg::Failed { speaker, error } => {
                self.sources.retain(|(s, _)| *s != speaker);
                self.send(UiEvent::Error(error));
                if !self.listening() {
                    self.send(UiEvent::Listening(false));
                }
            }
        }
    }

    fn on_transcribed(&mut self, (speaker, segment, res): SttResult) {
        match res {
            Ok(text) => {
                let u = Utterance { speaker, text, start_ms: segment.start_ms, end_ms: segment.end_ms };
                if let Some(stored) = self.transcript.push(u) {
                    self.dirty = true;
                    let ask = stored.speaker == Speaker::Them && looks_like_question(&stored.text);
                    self.send(UiEvent::Line(stored));
                    if ask {
                        self.maybe_auto_assist();
                    }
                }
            }
            Err(e) => {
                let quiet = self.last_stt_error.map(|t| t.elapsed() < Duration::from_secs(30)).unwrap_or(false);
                if !quiet {
                    self.last_stt_error = Some(Instant::now());
                    self.send(UiEvent::Error(e));
                }
            }
        }
    }

    fn maybe_auto_assist(&mut self) {
        let a = &self.cfg.assistant;
        if !a.auto_assist || self.answer.as_ref().map(|h| !h.is_finished()).unwrap_or(false) {
            return;
        }
        let cooldown = Duration::from_secs(a.auto_assist_cooldown_secs.max(3) as u64);
        if self.last_auto.map(|t| t.elapsed() < cooldown).unwrap_or(false) {
            return;
        }
        self.last_auto = Some(Instant::now());
        self.act(Action::Say, ScreenUse::Auto);
    }

    fn on_tick(&mut self) {
        if self.listening() {
            let level = |sp: Speaker| self.sources.iter().find(|(s, _)| *s == sp).map(|(_, src)| src.level()).unwrap_or(0.0);
            self.send(UiEvent::Levels { you: level(Speaker::You), them: level(Speaker::Them) });
        }
        if self.dirty && self.last_save.elapsed() > Duration::from_secs(60) {
            self.save_session();
        }
    }

    // ----- answers -----

    fn act(&mut self, action: Action, screen: ScreenUse) {
        let profile = match self.active_profile() {
            Ok(p) => p,
            Err(e) => return self.send(UiEvent::Error(e)),
        };
        let needs_transcript = matches!(action, Action::Notes | Action::Recap | Action::FollowUps);
        if needs_transcript && self.transcript.is_empty() {
            self.send(UiEvent::Notice("Nothing has been transcribed yet. Start listening first.".into()));
            return;
        }
        let mut take_screen = match screen {
            ScreenUse::No => None,
            ScreenUse::Monitor => Some(false),
            ScreenUse::Region => Some(true),
            ScreenUse::Auto => {
                let auto_kind = matches!(action, Action::Assist | Action::Say | Action::Ask(_));
                (auto_kind && self.cfg.assistant.include_screen).then_some(false)
            }
        };
        if take_screen.is_some() && !profile.vision {
            take_screen = None;
            if matches!(screen, ScreenUse::Monitor | ScreenUse::Region) {
                self.send(UiEvent::Notice(format!("{} can't see images, so it answers without the screen.", profile.label)));
            }
        }
        let has_files = !self.attachments.is_empty();
        if matches!(action, Action::Assist) && self.transcript.is_empty() && take_screen.is_none() && !has_files {
            self.send(UiEvent::Notice("Nothing to go on yet: start listening, attach a file, or turn on include_screen.".into()));
            return;
        }
        if let Some(h) = self.answer.take() {
            h.abort();
        }

        let mode = prompts::find_mode(&self.mode, &self.cfg.modes);
        let system = prompts::system_prompt(&mode, &paths::load_context_docs(), &self.cfg.assistant.answer_language);
        let max_chars = if matches!(action, Action::Notes) { 400_000 } else { self.cfg.assistant.transcript_chars.max(500) };
        let excerpt = self.transcript.excerpt(max_chars);
        let effort = if self.reasoning {
            self.cfg.ai.reasoning_effort.clone()
        } else if matches!(action, Action::Notes) {
            self.cfg.ai.notes_effort.clone()
        } else {
            self.cfg.ai.effort.clone()
        };
        let history = if matches!(action, Action::Notes) {
            Vec::new()
        } else {
            let keep = self.cfg.assistant.history_turns * 2;
            self.history[self.history.len().saturating_sub(keep)..].to_vec()
        };

        let code_execution = profile.is_claude() && self.cfg.files.code_execution && self.attachments.iter().any(|a| a.file_id.is_some());
        let budget = if profile.provider.is_local() { self.cfg.files.local_max_inline_chars } else { self.cfg.files.max_inline_chars };
        let files = attach::render(
            &self.attachments,
            RenderOptions { native_pdf: profile.is_claude(), vision: profile.vision, code_execution, budget },
        );
        let files_intro = attach::intro(&self.attachments, code_execution);

        let ctx = AnswerJob {
            profile,
            files,
            files_intro,
            code_execution,
            action,
            take_screen,
            excerpt,
            system,
            history,
            effort,
            at_ms: self.elapsed_ms(),
            cfg: self.cfg.clone(),
            secrets: self.secrets.clone(),
            client: self.client.clone(),
            creds: self.creds.clone(),
            ui: self.ui.clone(),
            done: self.done_tx.clone(),
        };
        self.answer = Some(tokio::spawn(ctx.run()));
    }

    fn on_finished(&mut self, f: Finished) {
        if !f.ok || f.stop == "refusal" || f.answer.trim().is_empty() {
            return;
        }
        let request = f.action.history_text();
        if matches!(f.action, Action::Notes) {
            self.log.notes = Some(f.answer.clone());
        } else {
            self.history.push(ChatTurn { role: Role::User, text: request.clone() });
            self.history.push(ChatTurn { role: Role::Assistant, text: f.answer.clone() });
            let cap = (self.cfg.assistant.history_turns.max(1) * 2) * 2;
            if self.history.len() > cap {
                let cut = self.history.len() - cap;
                self.history.drain(..cut);
            }
        }
        self.log.exchanges.push(Exchange { at_ms: f.at_ms, title: f.action.title().into(), request, answer: f.answer });
        self.dirty = true;
        self.save_session();
    }

    // ----- sessions -----

    fn save_session(&mut self) {
        self.last_save = Instant::now();
        if !self.cfg.privacy.save_sessions || !self.log.has_content(self.transcript.items()) {
            self.dirty = false;
            return;
        }
        let dir = paths::sessions_dir();
        let path = dir.join(format!("{}.md", self.log.file_stem));
        let text = self.log.render(self.transcript.items());
        let res = std::fs::create_dir_all(&dir).and_then(|_| paths::write_private(&path, text.as_bytes()));
        match res {
            Ok(()) => {
                self.dirty = false;
                self.send(UiEvent::SessionSaved(path));
            }
            Err(e) => self.send(UiEvent::Error(format!("Couldn't save the session: {e}"))),
        }
    }

    fn clear(&mut self) {
        if let Some(h) = self.answer.take() {
            h.abort();
        }
        let was_listening = self.listening();
        for (_, s) in self.sources.drain(..) {
            s.stop();
        }
        self.save_session();
        let (started, stem) = now_strings();
        let label = prompts::find_mode(&self.mode, &self.cfg.modes).label;
        self.log = SessionLog::new(started, stem, label);
        self.transcript.clear();
        self.history.clear();
        self.attachments.clear();
        self.uploading.clear();
        self.send_attachments();
        self.session_start = Instant::now();
        self.dirty = false;
        self.send(UiEvent::Cleared);
        if was_listening {
            self.start_listening();
        }
    }

    fn shutdown(&mut self) {
        if let Some(h) = self.answer.take() {
            h.abort();
        }
        for (_, s) in self.sources.drain(..) {
            s.stop();
        }
        self.save_session();
    }
}

pub struct EngineChannels {
    cap_rx: mpsc::UnboundedReceiver<CaptureMsg>,
    stt_rx: mpsc::UnboundedReceiver<SttResult>,
    done_rx: mpsc::UnboundedReceiver<Finished>,
    side_rx: mpsc::UnboundedReceiver<SideMsg>,
}

/// One answer: optional screenshot, then the streamed reply.
struct AnswerJob {
    profile: Profile,
    files: Vec<attach::Part>,
    files_intro: String,
    code_execution: bool,
    action: Action,
    take_screen: Option<bool>,
    excerpt: String,
    system: String,
    history: Vec<ChatTurn>,
    effort: String,
    at_ms: u64,
    cfg: Config,
    secrets: Secrets,
    client: reqwest::Client,
    creds: Arc<Mutex<CredentialCache>>,
    ui: async_channel::Sender<UiEvent>,
    done: mpsc::UnboundedSender<Finished>,
}

impl AnswerJob {
    async fn run(self) {
        let send = |ev: UiEvent| {
            let _ = self.ui.try_send(ev);
        };
        let request_preview = match &self.action {
            Action::Ask(q) | Action::Screen(Some(q)) => q.clone(),
            other => other.title().to_string(),
        };
        send(UiEvent::AnswerStart { title: self.action.title().into(), request: request_preview });

        let mut image = None;
        if let Some(region) = self.take_screen {
            send(UiEvent::Busy(Some(if region { "Select a region…".into() } else { "Capturing screen…".into() })));
            let mode = self.cfg.screen.overlay_during_capture;
            if mode != OverlayDuringCapture::Keep {
                let (ack_tx, ack_rx) = async_channel::bounded(1);
                send(UiEvent::BeginCapture { mode, ack: ack_tx });
                let _ = tokio::time::timeout(Duration::from_millis(1500), ack_rx.recv()).await;
            }
            let shot = screenshot::capture(&self.cfg.screen, region).await;
            if mode != OverlayDuringCapture::Keep {
                send(UiEvent::EndCapture);
            }
            send(UiEvent::Busy(None));
            match shot {
                Ok(Some(img)) => image = Some(img),
                Ok(None) => {
                    send(UiEvent::AnswerDone { stop: "cancelled".into() });
                    return;
                }
                Err(e) => {
                    // Answer without the screen rather than not at all.
                    send(UiEvent::Error(format!("Screenshot failed, answering without it: {e}")));
                }
            }
        }

        let user_text = prompts::user_message(&self.action, &self.excerpt, image.is_some());
        let req = AiRequest {
            system: self.system.clone(),
            history: self.history.clone(),
            user_text,
            image,
            effort: self.effort.clone(),
            files: self.files.clone(),
            files_intro: self.files_intro.clone(),
            code_execution: self.code_execution,
        };
        let ui = self.ui.clone();
        let mut running_code = false;
        let mut on_event = move |ev: AiEvent| {
            let msg = match ev {
                AiEvent::Model(m) => UiEvent::AnswerModel(m),
                AiEvent::Text(t) => {
                    if running_code {
                        running_code = false;
                        let _ = ui.try_send(UiEvent::Busy(None));
                    }
                    UiEvent::AnswerText(t)
                }
                AiEvent::Fallback { from, to } => UiEvent::AnswerFallback { from, to },
                AiEvent::Tool => {
                    running_code = true;
                    UiEvent::Busy(Some("running code on your data…".into()))
                }
            };
            let _ = ui.try_send(msg);
        };
        let result = ai::stream(&self.client, &self.cfg, &self.profile, &self.secrets, &self.creds, &req, &mut on_event).await;
        send(UiEvent::Busy(None));
        match result {
            Ok(r) => {
                send(UiEvent::AnswerDone { stop: r.stop.clone() });
                let _ = self.done.send(Finished { action: self.action, at_ms: self.at_ms, answer: r.text, stop: r.stop, ok: true });
            }
            Err(e) => {
                send(UiEvent::AnswerError(e));
                let _ = self.done.send(Finished { action: self.action, at_ms: self.at_ms, answer: String::new(), stop: String::new(), ok: false });
            }
        }
    }
}
