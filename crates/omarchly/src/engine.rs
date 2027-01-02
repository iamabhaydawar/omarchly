//! The engine: everything that isn't drawing. It runs on a tokio runtime,
//! takes `EngineCmd`s from the UI and sends back `UiEvent`s.

mod practice;

pub use practice::{PracticeCmd, PracticeDoc, PracticeView};

use crate::ai::{self, AiEvent, AiRequest};
use crate::capture::{self, CaptureMsg};
use crate::creds::CredentialCache;
use crate::{files, offline, paths, screenshot, stt};
use omarchly_core::attach::{self, Attachment, RenderOptions};
use omarchly_core::models::{self, Profile, ProviderInfo, ALL_PROVIDERS};
use omarchly_core::audio::{duration_ms, wav_encode, SAMPLE_RATE};
use omarchly_core::claude::{ChatTurn, Role};
use omarchly_core::cli::Switch;
use omarchly_core::calendar::{self, Meeting};
use omarchly_core::google;
use omarchly_core::people;
use omarchly_core::config::{Config, CustomMode, OverlayDuringCapture, Secrets, SttProvider};
use omarchly_core::prompts::{self, Action, Mode};
use omarchly_core::retrieve::Query;
use omarchly_core::session::{self as sessions, Exchange, IdlePhase, SessionLog};
use omarchly_core::effort::Use;
use omarchly_core::live::Live;
use omarchly_core::transcript::{Speaker, Transcript, Utterance};
use omarchly_core::vad::Segment;
use std::collections::{HashMap, HashSet};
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
    /// Ask about a saved session (from the dashboard).
    SessionAsk { id: String, kind: SessionAsk },
    /// Show the microphone's level for a while (Settings > Audio).
    TestMic { on: bool, device: Option<String> },
    RefreshCalendar,
    /// Sign in with Google in the browser to read your calendars.
    GoogleSignIn,
    GoogleSignOut,
    /// Write (or fetch the saved) brief for a meeting; `force` rewrites it.
    MeetingBrief { id: String, force: bool },
    /// Look up who's in a meeting on the web.
    LookUpPeople(String),
    /// A mode was saved or deleted in the dashboard.
    ModesChanged,
    /// Pause listening without ending the session (On), or pick it up (Off).
    Pause(Switch),
    /// Continue a saved session (its id, or the newest).
    Resume(Option<String>),
    /// These saved sessions were deleted in the dashboard.
    SessionsDeleted(Vec<String>),
    /// "I'm still here": dismisses the idle warning.
    KeepAlive,
    /// Ask the last request again.
    Retry,
    /// A question across every saved session (the dashboard's home).
    AskHistory(String),
    /// Mock interviews (the dashboard's Interview practice page).
    Practice(PracticeCmd),
    Quit(async_channel::Sender<()>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum SessionAsk {
    Notes,
    /// Notes for a session that just ended. They don't replace edited ones.
    AutoNotes,
    Email,
    Title,
    Question(String),
}

impl SessionAsk {
    pub fn label(&self) -> &'static str {
        match self {
            SessionAsk::Notes | SessionAsk::AutoNotes => "notes",
            SessionAsk::Email => "email",
            SessionAsk::Title => "title",
            SessionAsk::Question(_) => "question",
        }
    }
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
    /// The screenshot (JPEG) this answer looks at.
    AnswerScreen(Vec<u8>),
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
    Models { menu: Vec<Profile>, fast: String, reasoning: String, providers: Vec<ProviderInfo> },
    Attachments(Vec<AttachInfo>),
    Credentials(String),
    SessionSaved(PathBuf),
    /// Saved sessions changed (a title was written, notes were added, ...).
    SessionsChanged,
    /// A reply about a saved session; `text` is everything so far.
    SessionReply { id: String, kind: String, text: String, done: bool, error: Option<String> },
    /// The microphone test's level; None when the test stops.
    MicLevel(Option<f32>),
    /// Upcoming meetings, and the last 90 days' for "previous meetings".
    Meetings { linked: bool, result: Result<Vec<Meeting>, String>, past: Vec<Meeting> },
    /// A meeting's brief, as it's written.
    MeetingBrief { id: String, text: String, done: bool, error: Option<String> },
    /// The people in this meeting are being looked up, or that's done.
    LookingUp { id: String, done: bool, error: Option<String> },
    /// Google sign-in finished, or you signed out (`account` empty).
    GoogleAccount { account: String, error: Option<String> },
    /// Show the overlay (a reminder's "Start" was clicked).
    Show,
    /// A question was turned down before it was asked: put it back.
    Unsent,
    /// The session is paused (capture off, session kept) or not.
    Paused(bool),
    /// "Are you still there?": the session ends in this many seconds.
    /// None: the warning is over.
    IdleWarning(Option<u64>),
    /// A saved session was picked back up: its lines and answers, and how
    /// long it ran.
    SessionLoaded { lines: Vec<Utterance>, exchanges: Vec<Exchange>, elapsed_ms: u64, title: String },
    /// The answer to a question across sessions; `sources` are (id, title)
    /// of the sessions it was given in full.
    HistoryReply { text: String, done: bool, error: Option<String>, sources: Vec<(String, String)> },
    /// The mock interview changed.
    Practice(Box<PracticeView>),
    /// What's being written for it, so far.
    PracticeText(String),
    /// Part of a spoken answer to question number `turn`.
    PracticeHeard { turn: usize, text: String },
    /// A résumé or job description was read from a file.
    PracticeDoc { doc: PracticeDoc, result: Result<String, String> },
    Cleared { deleted: bool },
}

struct Finished {
    action: Action,
    at_ms: u64,
    /// The transcript's lines when it was asked.
    lines: usize,
    answer: String,
    stop: String,
    ok: bool,
}

/// The session (see `Engine::epoch`), who spoke, the audio and its text.
type SttResult = (u64, Speaker, Segment, Result<stt::Heard, String>);

/// A session another one has replaced, kept until its last words are in.
struct Ending {
    epoch: u64,
    log: SessionLog,
    transcript: Transcript,
    /// It has a file. If that disappears, the user deleted it.
    saved: bool,
    since: Instant,
}

/// Results of background work: reading files, uploads, discovery.
enum SideMsg {
    Loaded(Result<Attachment, String>),
    Uploaded { id: u64, result: Result<String, String> },
    Discovered(Vec<Profile>, Vec<String>, Vec<ProviderInfo>),
    ModeFiles(String, Vec<Attachment>),
    Meetings(Result<(Vec<Meeting>, Vec<Meeting>), String>),
    BriefDone(String),
    /// People in this meeting were looked up, and whether anyone new was found.
    PeopleDone { id: String, found: bool, asked: bool },
    /// Notes for this session are written, or failed.
    NotesDone(String),
    /// (refresh token, email) from signing in with Google.
    GoogleSignedIn(Result<(String, String), String>),
    StartFromReminder,
    Practice(practice::PracticeDone),
    PracticeMicFailed(String),
    /// Everything said into the practice microphone is written down.
    PracticeHeardAll(u64),
}

struct MicTest {
    source: capture::Source,
    rx: mpsc::UnboundedReceiver<CaptureMsg>,
    started: Instant,
}

pub struct Engine {
    cfg: Config,
    secrets: Secrets,
    mode: String,
    reasoning: bool,
    discovered: Vec<Profile>,
    /// How each provider stands: from what's set up, then from discovery.
    providers: Vec<ProviderInfo>,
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
    offline: Arc<offline::Offline>,
    /// True once quitting: transcription stops waiting between tries.
    quitting: tokio::sync::watch::Sender<bool>,
    /// Pieces of speech being turned into text now, by session (see `epoch`).
    transcribing: HashMap<u64, usize>,
    /// Sessions that ended while their last words were still being written down.
    ending: Vec<Ending>,
    done_tx: mpsc::UnboundedSender<Finished>,
    answer: Option<JoinHandle<()>>,
    live: Live,
    last_stt_error: Option<Instant>,
    dirty: bool,
    last_save: Instant,
    /// Modes from config.toml and the dashboard.
    custom_modes: Vec<CustomMode>,
    /// The current mode's reference files.
    mode_files: Vec<Attachment>,
    mode_files_for: String,
    mic_test: Option<MicTest>,
    meetings: Vec<Meeting>,
    last_calendar: Option<Instant>,
    /// Bumped by each Google sign-in, so an older one waiting on the browser gives up.
    google_attempt: Arc<std::sync::atomic::AtomicU64>,
    past_meetings: Vec<Meeting>,
    /// Briefs being written now, by meeting id.
    briefs_running: std::collections::HashSet<String>,
    /// Meetings whose people are being looked up.
    lookups_running: HashSet<String>,
    /// Sessions whose notes are being written.
    notes_running: HashSet<String>,
    /// The session ended at this time and its notes wait for the last words.
    notes_due: Option<Instant>,
    reminded: HashSet<String>,
    last_activity: Instant,
    /// The question across sessions being answered.
    history_answer: Option<JoinHandle<()>>,
    /// Bumped when another session takes over, so speech from the last one
    /// that's still being transcribed is saved there and not added to it.
    epoch: u64,
    /// Capture stopped, session kept.
    paused: bool,
    /// The "Are you still there?" warning is showing.
    idle_warned: bool,
    /// The last request, for Retry.
    last_request: Option<(Action, ScreenUse)>,
    practice: practice::PracticeState,
    /// When old application logs were last cleared out.
    last_log_purge: Instant,
}

/// How long "Are you still there?" waits before ending the session.
const IDLE_GRACE_SECS: u64 = 60;

fn now_strings() -> (String, String) {
    match gtk::glib::DateTime::now_local() {
        Ok(dt) => (
            dt.format("%Y-%m-%d %H:%M").map(|s| s.to_string()).unwrap_or_default(),
            dt.format("%Y-%m-%d_%H-%M-%S").map(|s| s.to_string()).unwrap_or_else(|_| "session".into()),
        ),
        Err(_) => ("unknown time".into(), format!("session-{}", std::process::id())),
    }
}

fn now_unix() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn new_log(mode_label: String) -> SessionLog {
    let (started, stem) = now_strings();
    let mut log = SessionLog::new(started, stem, mode_label);
    log.started_unix = now_unix();
    log
}

/// Clears out old application logs, unless the log is off.
fn purge_logs(cfg: &Config) {
    if cfg.app_log() {
        omarchly_core::applog::purge(&paths::logs_dir(), omarchly_core::applog::now().date(), cfg.privacy.log_keep_days);
    }
}

fn compute_modes(cfg: &Config) -> Vec<CustomMode> {
    let mut v = cfg.modes.clone();
    v.extend(paths::load_modes());
    v
}

impl Engine {
    pub fn new(ui: async_channel::Sender<UiEvent>) -> (Engine, EngineChannels) {
        let (cfg, warning) = paths::load_config();
        let warning = warning.or_else(paths::secrets_problem);
        let secrets = paths::load_secrets();
        let (cap_tx, cap_rx) = mpsc::unbounded_channel();
        let (stt_tx, stt_rx) = mpsc::unbounded_channel();
        let (done_tx, done_rx) = mpsc::unbounded_channel();
        let (side_tx, side_rx) = mpsc::unbounded_channel();
        let mode = cfg.assistant.mode.clone();
        let reasoning = cfg.ai.reasoning;
        let custom_modes = compute_modes(&cfg);
        let purged = paths::purge_sessions(cfg.privacy.keep_days, now_unix());
        let purged_practice = paths::purge_practice(cfg.privacy.keep_days, now_unix());
        purge_logs(&cfg);
        let engine = Engine {
            log: new_log(prompts::find_mode(&mode, &custom_modes).label),
            custom_modes,
            mode_files: Vec::new(),
            mode_files_for: String::new(),
            mic_test: None,
            meetings: Vec::new(),
            last_calendar: None,
            google_attempt: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            past_meetings: Vec::new(),
            briefs_running: std::collections::HashSet::new(),
            lookups_running: HashSet::new(),
            notes_running: HashSet::new(),
            notes_due: None,
            reminded: HashSet::new(),
            last_activity: Instant::now(),
            history_answer: None,
            epoch: 0,
            paused: false,
            idle_warned: false,
            last_request: None,
            practice: Default::default(),
            last_log_purge: Instant::now(),
            mode,
            reasoning,
            discovered: Vec::new(),
            providers: Vec::new(),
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
            offline: Default::default(),
            quitting: tokio::sync::watch::channel(false).0,
            transcribing: HashMap::new(),
            ending: Vec::new(),
            done_tx,
            answer: None,
            live: Live::default(),
            last_stt_error: None,
            dirty: false,
            last_save: Instant::now(),
            cfg,
        };
        engine.send_config(warning);
        if purged > 0 {
            engine.send(UiEvent::Notice(format!("Deleted {purged} session(s) older than {} days.", engine.cfg.privacy.keep_days)));
        }
        if purged_practice > 0 {
            engine.send(UiEvent::Notice(format!("Deleted {purged_practice} mock interview(s) older than {} days.", engine.cfg.privacy.keep_days)));
        }
        (engine, EngineChannels { cap_rx, stt_rx, done_rx, side_rx })
    }

    fn send(&self, ev: UiEvent) {
        let _ = self.ui.try_send(ev);
    }

    fn send_config(&self, warning: Option<String>) {
        let modes = prompts::all_modes(&self.custom_modes);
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
            providers: if self.providers.is_empty() { self.initial_providers() } else { self.providers.clone() },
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

    /// A session is going: listening, or paused.
    fn in_session(&self) -> bool {
        self.listening() || self.paused
    }

    /// Something happened (speech, a question): the session isn't idle.
    fn touch(&mut self) {
        self.last_activity = Instant::now();
        if self.idle_warned {
            self.idle_warned = false;
            self.send(UiEvent::IdleWarning(None));
        }
    }

    pub async fn run(mut self, cmds: async_channel::Receiver<EngineCmd>, mut ch: EngineChannels) {
        self.check_credentials();
        self.discover();
        self.load_mode_files();
        if !self.calendar_linked() {
            self.send(UiEvent::Meetings { linked: false, result: Ok(Vec::new()), past: Vec::new() });
        }
        let mut tick = tokio::time::interval(Duration::from_millis(200));
        loop {
            tokio::select! {
                cmd = cmds.recv() => match cmd {
                    Ok(EngineCmd::Quit(ack)) => {
                        self.last_words(&mut ch).await;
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

    /// Before quitting: stops recording and waits a moment for what was just
    /// said to be written down, so the end of a meeting is saved too. The
    /// overlay waits 3 seconds for the engine; this takes at most 2.5.
    async fn last_words(&mut self, ch: &mut EngineChannels) {
        if self.sources.is_empty() && self.transcribing.is_empty() {
            return;
        }
        for (_, s) in self.sources.drain(..) {
            s.stop();
        }
        self.quitting.send_replace(true);
        let start = tokio::time::Instant::now();
        // The recorders hand over their last piece right after stopping.
        let (handed_over, give_up) = (start + Duration::from_millis(200), start + Duration::from_millis(2500));
        loop {
            let until = if self.transcribing.is_empty() { handed_over } else { give_up };
            tokio::select! {
                Some(msg) = ch.cap_rx.recv() => self.on_capture(msg),
                Some(res) = ch.stt_rx.recv() => self.on_transcribed(res),
                _ = tokio::time::sleep_until(until) => break,
            }
        }
    }

    async fn handle(&mut self, cmd: EngineCmd) {
        match cmd {
            EngineCmd::Act { action, screen } => self.act(action, screen),
            EngineCmd::Listen(sw) => {
                // Toggling a paused session ends it; `pause off` resumes it.
                let on = match sw {
                    Switch::On => true,
                    Switch::Off => false,
                    Switch::Toggle => !self.in_session(),
                };
                if on {
                    self.start_listening();
                } else {
                    self.stop_listening();
                }
            }
            EngineCmd::StopAnswer => {
                if self.abort_answer() {
                    self.send(UiEvent::AnswerDone { stop: "stopped".into() });
                }
            }
            EngineCmd::Clear => self.clear(),
            EngineCmd::SetMode(name) => {
                let modes = prompts::all_modes(&self.custom_modes);
                match modes.iter().find(|m| m.name == name || m.label.eq_ignore_ascii_case(&name)) {
                    Some(m) => {
                        self.mode = m.name.clone();
                        self.cfg.assistant.mode = m.name.clone();
                        self.log.mode = m.label.clone();
                        let _ = paths::update_config_keys(&[("assistant", "mode", paths::toml_string(&m.name))]);
                        self.send(UiEvent::Mode(m.name.clone()));
                        self.load_mode_files();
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
            EngineCmd::SessionAsk { id, kind } => self.session_ask(id, kind),
            EngineCmd::TestMic { on, device } => self.test_mic(on, device),
            EngineCmd::RefreshCalendar => self.refresh_calendar(),
            EngineCmd::GoogleSignIn => self.google_sign_in(),
            EngineCmd::GoogleSignOut => self.google_sign_out(),
            EngineCmd::MeetingBrief { id, force } => self.meeting_brief(id, force),
            EngineCmd::LookUpPeople(id) => self.look_up_people(id, true),
            EngineCmd::ModesChanged => {
                self.custom_modes = compute_modes(&self.cfg);
                self.mode_files_for.clear();
                self.send_config(None);
                self.load_mode_files();
            }
            EngineCmd::Pause(sw) => self.pause(sw),
            EngineCmd::Resume(id) => self.resume_session(id),
            EngineCmd::SessionsDeleted(ids) => self.forget_sessions(&ids),
            EngineCmd::KeepAlive => self.touch(),
            EngineCmd::Retry => match self.last_request.clone() {
                Some((action, screen)) => self.act(action, screen),
                None => self.send(UiEvent::Notice("Nothing to ask again yet.".into())),
            },
            EngineCmd::AskHistory(q) => self.ask_history(q),
            EngineCmd::Practice(cmd) => self.practice(cmd),
            EngineCmd::Quit(_) => unreachable!("handled in run"),
        }
    }

    async fn reload(&mut self) {
        let (cfg, warning) = paths::load_config();
        let restart = self.listening() && cfg.audio != self.cfg.audio;
        self.cfg = cfg;
        purge_logs(&self.cfg);
        if !self.cfg.experimental.interview_practice {
            self.practice_make_way();
        }
        self.secrets = paths::load_secrets();
        self.mode = self.cfg.assistant.mode.clone();
        self.reasoning = self.cfg.ai.reasoning;
        self.custom_modes = compute_modes(&self.cfg);
        self.mode_files_for.clear();
        self.load_mode_files();
        self.last_calendar = None;
        if !self.calendar_linked() {
            self.meetings.clear();
            self.send(UiEvent::Meetings { linked: false, result: Ok(Vec::new()), past: Vec::new() });
        }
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
        SttProvider::Tinyasr if paths::offline_helper().is_some() => "Transcription: tinyasr, on this computer".to_string(),
        SttProvider::Tinyasr => offline::NOT_INSTALLED.to_string(),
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

    /// Provider statuses from what's set up, before (or without) discovery.
    fn initial_providers(&self) -> Vec<ProviderInfo> {
        ALL_PROVIDERS
            .into_iter()
            .map(|provider| {
                let probe = Profile { provider, ..models::resolve(&self.cfg, "anthropic:x").expect("valid reference") };
                let has_key = ai::provider_key(&probe, &self.secrets).is_some();
                let has_url = !provider.base_url(&self.cfg.providers).is_empty();
                // Claude's sign-in is checked by discovery; assume it until then.
                ProviderInfo { provider, status: models::initial_status(provider, has_key, has_url, true) }
            })
            .collect()
    }

    fn discover(&mut self) {
        self.providers = self.initial_providers();
        if !self.cfg.providers.discover {
            return;
        }
        let (client, cfg, secrets, creds, tx) = (self.client.clone(), self.cfg.clone(), self.secrets.clone(), self.creds.clone(), self.side_tx.clone());
        tokio::spawn(async move {
            let (found, notes, providers) = ai::discover(&client, &cfg, &secrets, &creds).await;
            let _ = tx.send(SideMsg::Discovered(found, notes, providers));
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
            SideMsg::ModeFiles(name, files) => {
                if name == self.mode {
                    self.mode_files = files;
                }
            }
            SideMsg::Meetings(result) => {
                let result = match result {
                    Ok((upcoming, past)) => {
                        self.meetings = upcoming.clone();
                        self.past_meetings = past;
                        Ok(upcoming)
                    }
                    Err(e) => Err(e),
                };
                self.send(UiEvent::Meetings { linked: true, result, past: self.past_meetings.clone() });
                // The people in the next meeting, then a brief, before it
                // starts.
                if let Some(next) = omarchly_core::meetings::next_meeting(&self.meetings, jiff::Timestamp::now()) {
                    let id = next.id.clone();
                    if self.cfg.calendar.look_people_up && !self.lookups_running.contains(&id) && !self.not_looked_up(next).is_empty() {
                        self.look_up_people(id, false);
                    } else if self.cfg.calendar.briefs {
                        self.meeting_brief(id, false);
                    }
                }
            }
            SideMsg::NotesDone(id) => {
                self.notes_running.remove(&id);
            }
            SideMsg::PeopleDone { id, found, asked } => {
                self.lookups_running.remove(&id);
                // A brief from before didn't know them.
                if self.cfg.calendar.briefs || (asked && found) {
                    self.meeting_brief(id, found);
                }
            }
            SideMsg::BriefDone(id) => {
                self.briefs_running.remove(&id);
            }
            SideMsg::GoogleSignedIn(result) => match result {
                Ok((refresh, email)) => {
                    self.secrets.google_refresh_token = refresh;
                    self.secrets.google_account = email.clone();
                    if let Err(e) = paths::save_secrets(&self.secrets) {
                        self.send(UiEvent::GoogleAccount { account: String::new(), error: Some(format!("Signed in, but couldn't save it: {e}")) });
                        return;
                    }
                    self.send(UiEvent::GoogleAccount { account: email, error: None });
                    self.refresh_calendar();
                }
                Err(e) => {
                    let account = self.secrets.google_account.clone();
                    let linked = !self.secrets.google_refresh_token.trim().is_empty();
                    self.send(UiEvent::GoogleAccount { account: if linked { account } else { String::new() }, error: Some(e) });
                }
            },
            SideMsg::Practice(done) => self.on_practice_done(done),
            SideMsg::PracticeMicFailed(e) => self.on_practice_mic_failed(e),
            SideMsg::PracticeHeardAll(gen) => self.on_practice_heard_all(gen),
            SideMsg::StartFromReminder => {
                self.send(UiEvent::Show);
                self.start_listening();
            }
            SideMsg::Discovered(found, notes, providers) => {
                self.discovered = found;
                self.providers = providers;
                self.send_models();
                if !notes.is_empty() {
                    self.send(UiEvent::Notice(format!("Couldn't list some models: {}", notes.join("; "))));
                }
            }
        }
    }

    // ----- listening -----

    /// Whether speech can be turned into text, or what's missing.
    fn transcription_ready(&self) -> Result<(), String> {
        let t = &self.cfg.transcription;
        if t.provider == SttProvider::Off {
            return Err("Transcription is off ([transcription] provider = \"off\").".into());
        }
        if t.provider == SttProvider::Tinyasr && !self.offline.installed() {
            return Err(offline::NOT_INSTALLED.into());
        }
        if matches!(t.provider, SttProvider::Groq | SttProvider::Openai) && stt::api_key(t, &self.secrets).is_none() {
            return Err(format!(
                "Listening needs a transcription key: paste a {:?} key in Settings or set {}.",
                t.provider,
                t.effective_key_env()
            ));
        }
        Ok(())
    }

    fn start_listening(&mut self) {
        if self.listening() {
            return;
        }
        if let Err(e) = self.transcription_ready() {
            self.send(UiEvent::Error(e));
            return;
        }
        self.practice_make_way();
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
            match capture::start(&self.cfg.audio, speaker, base, self.epoch, self.cap_tx.clone()) {
                Ok(src) => self.sources.push((speaker, src)),
                Err(e) => self.send(UiEvent::Error(e)),
            }
        }
        self.touch();
        self.notes_due = None;
        if self.listening() && self.paused {
            self.paused = false;
            self.send(UiEvent::Paused(false));
        }
        self.attach_meeting();
        self.send(UiEvent::Listening(self.listening()));
    }

    /// Pauses capture without ending the session, or picks it back up.
    fn pause(&mut self, sw: Switch) {
        if !self.in_session() {
            self.send(UiEvent::Notice("No session to pause. Start one first.".into()));
            return;
        }
        let pause = match sw {
            Switch::On => true,
            Switch::Off => false,
            Switch::Toggle => !self.paused,
        };
        if pause == self.paused {
            return;
        }
        if pause {
            for (_, s) in self.sources.drain(..) {
                s.stop();
            }
            self.paused = true;
            self.touch();
            self.save_session();
            self.send(UiEvent::Listening(false));
            self.send(UiEvent::Paused(true));
            self.send(UiEvent::Notice("Paused. Nothing is being recorded; resume to keep going in the same session.".into()));
        } else {
            self.start_listening();
        }
    }

    /// A session started during a calendar meeting (or just before it)
    /// belongs to it: it's named after it, and answers know who's there.
    fn attach_meeting(&mut self) {
        if self.log.meeting.is_some() {
            return;
        }
        let now = jiff::Timestamp::now();
        let Some(m) = omarchly_core::meetings::current_meeting(&self.meetings, now) else { return };
        let brief = paths::load_briefs().get(&m.id).map(|(_, t)| t.clone()).unwrap_or_default();
        let when = calendar::when_label(m, now, &jiff::tz::TimeZone::system());
        self.log.meeting = Some(sessions::MeetingRef {
            id: m.id.clone(),
            title: m.title.clone(),
            when,
            attendees: m.attendees.clone(),
            description: m.description.clone(),
            brief,
        });
        self.send(UiEvent::Notice(format!("Session for \u{201c}{}\u{201d} from your calendar.", m.title)));
    }

    fn meeting_context(&self, m: Option<&sessions::MeetingRef>) -> String {
        m.map(|m| omarchly_core::meetings::meeting_context(&m.title, &m.when, &m.attendees, &m.description, &m.brief)).unwrap_or_default()
    }

    fn guests<'a>(&self, m: &'a Meeting) -> Vec<&'a calendar::Attendee> {
        omarchly_core::meetings::guests(m, &self.secrets.google_account, &self.cfg.profile.name)
    }

    /// What's known about the people in a meeting, by name.
    fn looked_up(&self, m: &Meeting) -> Vec<(String, people::Person)> {
        let all = paths::load_people();
        self.guests(m).into_iter().filter_map(|a| Some((omarchly_core::meetings::display_name(a), all.get(&a.email.to_lowercase())?.clone()))).collect()
    }

    /// Who in a meeting can be looked up and hasn't been lately.
    fn not_looked_up(&self, m: &Meeting) -> Vec<(String, people::Lookup)> {
        let all = paths::load_people();
        self.guests(m)
            .into_iter()
            .filter(|a| !all.contains_key(&a.email.to_lowercase()))
            .filter_map(|a| Some((a.email.to_lowercase(), people::Lookup::new(a)?)))
            .take(people::MOST)
            .collect()
    }

    /// Looks the people in a meeting up on the web, by name and company.
    /// `asked`: you clicked for it, so say when it doesn't work.
    fn look_up_people(&mut self, id: String, asked: bool) {
        let Some(m) = self.meetings.iter().chain(self.past_meetings.iter()).find(|m| m.id == id).cloned() else {
            return self.send(UiEvent::LookingUp { id, done: true, error: None });
        };
        let who = self.not_looked_up(&m);
        if who.is_empty() {
            return self.send(UiEvent::LookingUp { id, done: true, error: None });
        }
        let profile = match models::resolve(&self.cfg, &self.cfg.ai.fast_model) {
            Ok(p) => p,
            Err(e) => return self.send(UiEvent::LookingUp { id, done: true, error: asked.then_some(e) }),
        };
        if !self.lookups_running.insert(id.clone()) {
            return;
        }
        self.send(UiEvent::LookingUp { id: id.clone(), done: false, error: None });
        let language = self.cfg.assistant.answer_language.trim().to_string();
        let effort = self.cfg.effort(profile.provider, Use::Small);
        let (client, cfg, secrets, creds, ui, tx) = (self.client.clone(), self.cfg.clone(), self.secrets.clone(), self.creds.clone(), self.ui.clone(), self.side_tx.clone());
        tokio::spawn(async move {
            let (mut found, mut error) = (paths::People::new(), None);
            for (email, lookup) in who {
                let hits = ai::search(&client, &cfg, &lookup.query()).await;
                if hits.is_empty() {
                    // No answer at all: not the same as finding nobody.
                    error = Some("The web search didn't answer. Try again in a while.".to_string());
                    continue;
                }
                let now = jiff::Timestamp::now().as_second();
                let hits = lookup.about_them(hits);
                if hits.is_empty() {
                    found.insert(email, people::Person { looked_up: now, ..Default::default() });
                    continue;
                }
                let mut user_text = lookup.request(&hits);
                if !language.is_empty() {
                    user_text.push_str(&format!(" Keep the labels as they are and write the rest in {language}."));
                }
                let req = AiRequest { system: people::SYSTEM.into(), history: Vec::new(), user_text, image: None, effort: effort.clone(), think: false, files: Vec::new(), files_intro: String::new(), code_execution: false, humanize: false, web: false };
                match ai::stream(&client, &cfg, &profile, &secrets, &creds, &req, &mut |_| {}).await {
                    Ok(r) => {
                        found.insert(email, people::parse(&r.text, &hits, now));
                    }
                    Err(e) => error = Some(e),
                }
            }
            let any = found.values().any(people::Person::known);
            if !found.is_empty() {
                paths::save_people(found);
            }
            let _ = ui.try_send(UiEvent::LookingUp { id: id.clone(), done: true, error: error.filter(|_| asked) });
            let _ = tx.send(SideMsg::PeopleDone { id, found: any, asked });
        });
    }

    /// A short brief before a meeting, written with the fast model from the
    /// invite, the people and earlier sessions with them; saved, so it's
    /// written once per version of the meeting.
    fn meeting_brief(&mut self, id: String, force: bool) {
        let Some(m) = self.meetings.iter().chain(self.past_meetings.iter()).find(|m| m.id == id).cloned() else {
            self.send(UiEvent::MeetingBrief { id, text: String::new(), done: true, error: Some("That meeting isn't in your calendar any more.".into()) });
            return;
        };
        let key = omarchly_core::meetings::brief_key(&m);
        if !force {
            if let Some((k, text)) = paths::load_briefs().get(&id) {
                if *k == key {
                    let text = text.clone();
                    self.send(UiEvent::MeetingBrief { id, text, done: true, error: None });
                    return;
                }
            }
        }
        if !self.briefs_running.insert(id.clone()) {
            return;
        }
        let profile = match models::resolve(&self.cfg, &self.cfg.ai.fast_model) {
            Ok(p) => p,
            Err(e) => {
                self.briefs_running.remove(&id);
                return self.send(UiEvent::MeetingBrief { id, text: String::new(), done: true, error: Some(e) });
            }
        };
        // What earlier meetings with these people were about.
        let me = self.secrets.google_account.clone();
        let people: Vec<String> = omarchly_core::meetings::others(&m, &me).iter().map(|a| a.email.clone()).collect();
        let mut history = Vec::new();
        for rec in paths::list_sessions().iter().filter(|r| people.iter().any(|e| r.with_person(e))).take(5) {
            history.push(format!("- {} ({}): {}", rec.display_title(), rec.started, rec.overview.trim()));
        }
        for p in self.past_meetings.iter().filter(|p| p.id != m.id && people.iter().any(|e| p.attendees.iter().any(|a| a.email.eq_ignore_ascii_case(e)))).take(8) {
            history.push(format!("- calendar: {} on {}", p.title, p.start.to_zoned_datetime(jiff::tz::TimeZone::system()).strftime("%a %d %b")));
        }
        let when = calendar::when_label(&m, jiff::Timestamp::now(), &jiff::tz::TimeZone::system());
        let about = prompts::about_user(&self.cfg.profile.name, &self.cfg.profile.about);
        let system = format!(
            "You are Omarchly, a meeting assistant. You prepare short, factual briefs before meetings.{about}{}",
            if self.cfg.assistant.answer_language.trim().is_empty() { String::new() } else { format!("\nWrite in {}.", self.cfg.assistant.answer_language.trim()) }
        );
        let found = people::for_brief(&self.looked_up(&m));
        let user_text = omarchly_core::meetings::brief_request(&m, &when, &me, &history.join("\n"), &found);
        let req = AiRequest { system, history: Vec::new(), user_text, image: None, effort: self.cfg.effort(profile.provider, Use::Small), think: false, files: Vec::new(), files_intro: String::new(), code_execution: false, humanize: self.cfg.assistant.humanize, web: false };
        let (client, cfg, secrets, creds, ui, tx) = (self.client.clone(), self.cfg.clone(), self.secrets.clone(), self.creds.clone(), self.ui.clone(), self.side_tx.clone());
        tokio::spawn(async move {
            let mut text = String::new();
            let mut last_sent = Instant::now();
            let (ui2, id2) = (ui.clone(), id.clone());
            let mut on_event = |ev: AiEvent| {
                if let AiEvent::Text(t) = ev {
                    text.push_str(&t);
                    if last_sent.elapsed() > Duration::from_millis(150) {
                        last_sent = Instant::now();
                        let _ = ui2.try_send(UiEvent::MeetingBrief { id: id2.clone(), text: text.clone(), done: false, error: None });
                    }
                }
            };
            match ai::stream(&client, &cfg, &profile, &secrets, &creds, &req, &mut on_event).await {
                Ok(r) => {
                    let reply = if r.text.trim().is_empty() { text.clone() } else { r.text };
                    let reply = reply.trim().to_string();
                    if !reply.is_empty() {
                        paths::save_brief(&id, &key, &reply);
                    }
                    let _ = ui.try_send(UiEvent::MeetingBrief { id: id.clone(), text: reply, done: true, error: None });
                }
                Err(e) => {
                    let _ = ui.try_send(UiEvent::MeetingBrief { id: id.clone(), text, done: true, error: Some(e) });
                }
            }
            let _ = tx.send(SideMsg::BriefDone(id));
        });
    }

    fn stop_listening(&mut self) {
        if !self.in_session() {
            return;
        }
        for (_, s) in self.sources.drain(..) {
            s.stop();
        }
        if self.paused {
            self.paused = false;
            self.send(UiEvent::Paused(false));
        }
        if self.idle_warned {
            self.idle_warned = false;
            self.send(UiEvent::IdleWarning(None));
        }
        self.send(UiEvent::Listening(false));
        self.save_session();
        self.title_session(self.log.file_stem.clone());
        self.notes_due = Some(Instant::now());
    }

    fn on_capture(&mut self, msg: CaptureMsg) {
        match msg {
            CaptureMsg::Segment { epoch, speaker, segment } => {
                if epoch == self.epoch {
                    self.touch();
                } else if !self.ending.iter().any(|e| e.epoch == epoch) {
                    return;
                }
                if duration_ms(segment.samples.len(), SAMPLE_RATE) < 300 || self.cfg.transcription.provider == SttProvider::Off {
                    return;
                }
                let client = self.client.clone();
                let cfg = self.cfg.transcription.clone();
                let secrets = self.secrets.clone();
                let tx = self.stt_tx.clone();
                let slots = self.stt_slots.clone();
                let offline = self.offline.clone();
                let quitting = self.quitting.subscribe();
                *self.transcribing.entry(epoch).or_default() += 1;
                tokio::spawn(async move {
                    let _permit = slots.acquire_owned().await;
                    let wav = wav_encode(&segment.samples, SAMPLE_RATE);
                    let res = stt::transcribe(&client, &cfg, &secrets, &offline, wav, quitting).await;
                    let _ = tx.send((epoch, speaker, segment, res));
                });
            }
            CaptureMsg::Failed { speaker, error } => {
                self.sources.retain(|(s, _)| *s != speaker);
                self.send(UiEvent::Error(error));
                if !self.listening() {
                    self.touch();
                    self.send(UiEvent::Listening(false));
                }
            }
        }
    }

    fn on_transcribed(&mut self, (epoch, speaker, segment, res): SttResult) {
        let res = res.map(|heard| {
            if let Some(n) = heard.notice {
                self.send(UiEvent::Notice(n));
            }
            heard.text
        });
        if let Some(n) = self.transcribing.get_mut(&epoch) {
            *n -= 1;
            if *n == 0 {
                self.transcribing.remove(&epoch);
            }
        }
        if epoch != self.epoch {
            let Some(stem) = self.ending.iter().find(|e| e.epoch == epoch).map(|e| e.log.file_stem.clone()) else { return };
            // Unless it was picked back up: then its last words belong here.
            if stem != self.log.file_stem {
                // Picked up and left again: its latest copy has the most in it.
                let Some(e) = self.ending.iter_mut().rev().find(|e| e.log.file_stem == stem) else { return };
                let epoch = e.epoch;
                return match res {
                    Ok(text) => {
                        let added = e.transcript.push(Utterance { speaker, text, start_ms: segment.start_ms, end_ms: segment.end_ms });
                        if added.is_some() {
                            self.save_ending(epoch);
                        }
                    }
                    Err(e) => self.speech_lost(e),
                };
            }
        }
        match res {
            Ok(text) => {
                let u = Utterance { speaker, text, start_ms: segment.start_ms, end_ms: segment.end_ms };
                if let Some(stored) = self.transcript.push(u) {
                    self.dirty = true;
                    if self.cfg.assistant.auto_assist {
                        self.live.heard(&stored, Instant::now());
                    }
                    self.send(UiEvent::Line(stored));
                }
            }
            Err(e) => self.speech_lost(e),
        }
    }

    fn speech_lost(&mut self, e: String) {
        let quiet = self.last_stt_error.map(|t| t.elapsed() < Duration::from_secs(30)).unwrap_or(false);
        if !quiet {
            self.last_stt_error = Some(Instant::now());
            self.send(UiEvent::Error(format!("Some of what was said is missing from the transcript. {e}")));
        }
    }

    /// Another session takes over: saves this one, and keeps it around for
    /// the words still being written down.
    fn let_end(&mut self) {
        // `finish_ending` has them written.
        self.notes_due = None;
        // Looked up before saving: it can be deleted right after.
        let on_disk = paths::load_session(&self.log.file_stem).is_some();
        let path = self.write_session();
        let saved = on_disk || path.is_some();
        if let Some(path) = path {
            self.send(UiEvent::SessionSaved(path));
        }
        self.ending.push(Ending {
            epoch: self.epoch,
            log: self.log.clone(),
            transcript: self.transcript.clone(),
            saved,
            since: Instant::now(),
        });
        self.epoch += 1;
    }

    /// Saves a replaced session again, with the words that came in late.
    fn save_ending(&mut self, epoch: u64) {
        let Some(e) = self.ending.iter_mut().find(|e| e.epoch == epoch) else { return };
        let _lock = paths::sessions_lock();
        let on_disk = paths::load_session(&e.log.file_stem);
        if !self.cfg.privacy.save_sessions || (e.saved && on_disk.is_none()) {
            return;
        }
        let mut rec = e.log.record(e.transcript.items());
        if let Some(saved) = on_disk {
            rec.merge_saved(&saved);
        }
        let result = paths::write_session(&rec);
        e.saved |= result.is_ok();
        match result {
            Ok(path) => self.send(UiEvent::SessionSaved(path)),
            Err(e) => self.send(UiEvent::Error(format!("Couldn't save the session: {e}"))),
        }
    }

    /// Replaced sessions whose last words are all in get their title now.
    fn finish_ending(&mut self) {
        // The recorders hand over their last piece right after stopping.
        let handed_over = Duration::from_secs(1);
        let busy: HashSet<String> = self.ending.iter().filter(|e| self.transcribing.contains_key(&e.epoch)).map(|e| e.log.file_stem.clone()).collect();
        let (done, waiting) = std::mem::take(&mut self.ending)
            .into_iter()
            .partition(|e: &Ending| e.since.elapsed() > handed_over && !busy.contains(&e.log.file_stem));
        self.ending = waiting;
        let done: Vec<Ending> = done;
        for e in done {
            if e.log.file_stem != self.log.file_stem {
                self.title_session(e.log.file_stem.clone());
                self.auto_notes(e.log.file_stem);
            }
        }
    }

    /// Live answers, while a session is listening. No screenshot: it would
    /// be taken without you asking, and the answer would come later.
    fn live_answer(&mut self) {
        if !self.cfg.assistant.auto_assist || !self.listening() {
            return self.live.clear();
        }
        let busy = self.answer.as_ref().is_some_and(|h| !h.is_finished());
        let pause = Duration::from_secs(self.cfg.assistant.auto_assist_cooldown_secs.max(3) as u64);
        if let Some(question) = self.live.next(Instant::now(), busy, pause) {
            self.act(Action::Live(question), ScreenUse::No);
        }
    }

    fn on_tick(&mut self) {
        if self.listening() {
            let level = |sp: Speaker| self.sources.iter().find(|(s, _)| *s == sp).map(|(_, src)| src.level()).unwrap_or(0.0);
            self.send(UiEvent::Levels { you: level(Speaker::You), them: level(Speaker::Them) });
        }
        if self.dirty && self.last_save.elapsed() > AUTOSAVE {
            if self.listening() {
                self.autosave();
            } else {
                self.save_session();
            }
        }
        self.live_answer();
        self.finish_ending();
        // The recorders hand over their last piece right after stopping.
        let waited = self.notes_due.is_some_and(|t| t.elapsed() > Duration::from_secs(1));
        if waited && !self.transcribing.contains_key(&self.epoch) {
            self.notes_due = None;
            self.auto_notes(self.log.file_stem.clone());
        }
        let idle = self.cfg.assistant.end_after_idle_mins;
        if self.listening() {
            match sessions::idle_phase(self.last_activity.elapsed().as_secs(), idle, IDLE_GRACE_SECS) {
                IdlePhase::Active => {}
                IdlePhase::Warn(left) => {
                    if !self.idle_warned {
                        self.idle_warned = true;
                        self.send(UiEvent::IdleWarning(Some(left)));
                    }
                }
                IdlePhase::End => {
                    self.stop_listening();
                    self.send(UiEvent::Notice(format!("Session ended: no speech or questions for {idle} minutes. It was saved.")));
                }
            }
        }
        self.tick_mic_test();
        self.tick_calendar();
        if self.last_log_purge.elapsed() > Duration::from_secs(6 * 3600) {
            self.last_log_purge = Instant::now();
            purge_logs(&self.cfg);
        }
    }

    // ----- answers -----

    fn act(&mut self, action: Action, screen: ScreenUse) {
        self.last_request = Some((action.clone(), screen));
        let profile = match self.active_profile() {
            Ok(p) => p,
            Err(e) => {
                self.send(UiEvent::Error(e));
                return self.send(UiEvent::Unsent);
            }
        };
        self.touch();
        if !self.cfg.assistant.chat_outside_sessions && !self.in_session() && !matches!(action, Action::Notes) {
            self.send(UiEvent::Notice("Start a session first (chatting outside sessions is off in Settings > General).".into()));
            self.send(UiEvent::Unsent);
            return;
        }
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
        self.abort_answer();

        let mode = prompts::find_mode(&self.mode, &self.custom_modes);
        let about = prompts::about_user(&self.cfg.profile.name, &self.cfg.profile.about) + &self.meeting_context(self.log.meeting.as_ref());
        let personality = prompts::find_personality(&self.cfg.assistant.personality, &paths::load_personalities());
        // What to look for in files too long to send whole: the question, or
        // what was said and asked last.
        let asked = match &action {
            Action::Ask(q) | Action::Screen(Some(q)) | Action::Live(q) => q.as_str(),
            _ => "",
        };
        let lately = self.history.last().map(|t| t.text.chars().take(1_000).collect::<String>()).unwrap_or_default();
        let query = Query::new(asked, &format!("{lately}\n{}", self.transcript.excerpt(3_000)));
        let docs = prompts::fit_docs(paths::load_context_docs(), &query);
        let system = prompts::system_prompt(&mode, &personality, &docs, &self.cfg.assistant.answer_language, &(about + &prompts::running_on(&profile.label)));
        let notes_sections = mode.notes.clone();
        let max_chars = if matches!(action, Action::Notes) { 400_000 } else { self.cfg.assistant.transcript_chars.max(500) };
        let excerpt = self.transcript.excerpt(max_chars);
        let what_for = if self.reasoning {
            Use::Reasoning
        } else if matches!(action, Action::Notes) {
            Use::Notes
        } else {
            Use::Quick
        };
        let effort = self.cfg.effort(profile.provider, what_for);
        let history = if matches!(action, Action::Notes) {
            Vec::new()
        } else {
            let keep = self.cfg.assistant.history_turns * 2;
            self.history[self.history.len().saturating_sub(keep)..].to_vec()
        };

        let code_execution = profile.is_claude() && self.cfg.files.code_execution && self.attachments.iter().any(|a| a.file_id.is_some());
        let budget = if profile.provider.is_local() { self.cfg.files.local_max_inline_chars } else { self.cfg.files.max_inline_chars };
        let all_files: Vec<Attachment> = self.mode_files.iter().chain(self.attachments.iter()).cloned().collect();
        let options = RenderOptions { native_pdf: profile.is_claude(), vision: profile.vision, code_execution, budget };
        let files_intro = if all_files.is_empty() { String::new() } else { attach::intro(&all_files, code_execution) };

        let ctx = AnswerJob {
            notes_sections,
            profile,
            files: all_files,
            options,
            query,
            files_intro,
            code_execution,
            action,
            take_screen,
            excerpt,
            system,
            history,
            effort,
            think: self.reasoning,
            at_ms: self.elapsed_ms(),
            lines: self.transcript.items().len(),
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
            self.log.notes_lines = f.lines;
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
        if let Some(path) = self.write_session() {
            self.send(UiEvent::SessionSaved(path));
        }
    }

    /// Saves without a word, so the dashboard isn't redrawn every few
    /// seconds; only a session's first save is announced.
    fn autosave(&mut self) {
        let new = paths::load_session(&self.log.file_stem).is_none();
        if let Some(path) = self.write_session().filter(|_| new) {
            self.send(UiEvent::SessionSaved(path));
        }
    }

    fn write_session(&mut self) -> Option<PathBuf> {
        self.last_save = Instant::now();
        if !self.cfg.privacy.save_sessions || !self.log.has_content(self.transcript.items()) {
            self.dirty = false;
            return None;
        }
        let mut rec = self.log.record(self.transcript.items());
        let _lock = paths::sessions_lock();
        if let Some(saved) = paths::load_session(&rec.id) {
            rec.merge_saved(&saved);
        }
        match paths::write_session(&rec) {
            Ok(path) => {
                self.dirty = false;
                // The saved session has them now, and you may edit them there.
                self.log.notes = None;
                Some(path)
            }
            Err(e) => {
                self.send(UiEvent::Error(format!("Couldn't save the session: {e}")));
                None
            }
        }
    }

    /// Drops the answer being written, if any, and whatever it said it was
    /// doing (it can't take that back itself any more).
    fn abort_answer(&mut self) -> bool {
        let Some(h) = self.answer.take() else { return false };
        h.abort();
        self.send(UiEvent::Busy(None));
        true
    }

    fn clear(&mut self) {
        self.start_over(false);
    }

    /// Lets go of deleted sessions, so nothing saves them again. The one
    /// going now is thrown away and a new one takes over.
    fn forget_sessions(&mut self, ids: &[String]) {
        self.ending.retain(|e| !ids.contains(&e.log.file_stem));
        if ids.contains(&self.log.file_stem) {
            self.start_over(true);
        }
        // Again: one may have been saved before this arrived.
        for id in ids {
            paths::delete_session(id);
        }
        self.send(UiEvent::SessionsChanged);
    }

    fn start_over(&mut self, deleted: bool) {
        self.abort_answer();
        let was_listening = self.listening();
        for (_, s) in self.sources.drain(..) {
            s.stop();
        }
        if self.paused {
            self.paused = false;
            self.send(UiEvent::Paused(false));
        }
        if deleted {
            // Not kept in `ending`: words still being written down are dropped.
            self.epoch += 1;
        } else {
            self.let_end();
        }
        let label = prompts::find_mode(&self.mode, &self.custom_modes).label;
        self.touch();
        self.log = new_log(label);
        self.transcript.clear();
        self.history.clear();
        self.attachments.clear();
        self.uploading.clear();
        self.send_attachments();
        self.session_start = Instant::now();
        self.dirty = false;
        self.send(UiEvent::Cleared { deleted });
        if was_listening {
            self.start_listening();
        }
    }

    fn shutdown(&mut self) {
        self.practice_put_away();
        self.abort_answer();
        for (_, s) in self.sources.drain(..) {
            s.stop();
        }
        self.save_session();
    }

    /// Picks a saved session back up: its transcript, answers and meeting
    /// come back, recording starts again, and new lines carry on after the
    /// old ones in the same file.
    fn resume_session(&mut self, id: Option<String>) {
        let id = match id {
            Some(id) => id,
            None => match paths::list_sessions().first() {
                Some(r) => r.id.clone(),
                None => return self.send(UiEvent::Notice("No saved sessions to resume yet.".into())),
            },
        };
        if id == self.log.file_stem {
            // It's the session going now (or just paused).
            if !self.listening() {
                self.start_listening();
            }
            return;
        }
        self.save_session();
        let Some(rec) = paths::load_session(&id) else {
            return self.send(UiEvent::Error("That session isn't saved any more.".into()));
        };
        self.abort_answer();
        for (_, s) in self.sources.drain(..) {
            s.stop();
        }
        if self.paused {
            self.paused = false;
            self.send(UiEvent::Paused(false));
        }
        self.touch();
        self.let_end();
        self.log = SessionLog::from_record(&rec);
        self.transcript.restore(rec.transcript.clone());
        let keep = self.cfg.assistant.history_turns * 2;
        let mut turns = Vec::new();
        for e in rec.exchanges.iter().filter(|e| e.title != "Notes") {
            turns.push(ChatTurn { role: Role::User, text: e.request.clone() });
            turns.push(ChatTurn { role: Role::Assistant, text: e.answer.clone() });
        }
        self.history = turns[turns.len().saturating_sub(keep)..].to_vec();
        self.attachments.clear();
        self.uploading.clear();
        self.send_attachments();
        // New lines are timed after the old ones (a little gap between).
        let ran = Duration::from_millis(rec.duration_ms + 2_000);
        self.session_start = Instant::now().checked_sub(ran).unwrap_or_else(Instant::now);
        let modes = prompts::all_modes(&self.custom_modes);
        if let Some(m) = modes.iter().find(|m| m.label == rec.mode || m.name == rec.mode) {
            if m.name != self.mode {
                self.mode = m.name.clone();
                self.send(UiEvent::Mode(m.name.clone()));
                self.load_mode_files();
            }
        }
        self.dirty = false;
        self.send(UiEvent::SessionLoaded { lines: rec.transcript.clone(), exchanges: rec.exchanges.clone(), elapsed_ms: ran.as_millis() as u64, title: rec.display_title() });
        self.start_listening();
    }

    /// Answers a question from every saved session: the best matches in
    /// full, an index of the rest.
    fn ask_history(&mut self, question: String) {
        let reply = |text: String, done: bool, error: Option<String>, sources: Vec<(String, String)>| UiEvent::HistoryReply { text, done, error, sources };
        let question = question.trim().to_string();
        if question.is_empty() {
            return;
        }
        self.save_session();
        let sessions_list = paths::list_sessions();
        if sessions_list.is_empty() {
            return self.send(reply(String::new(), true, Some("No saved sessions yet. Start one and it will be searchable here.".into()), Vec::new()));
        }
        let profile = match self.active_profile() {
            Ok(p) => p,
            Err(e) => return self.send(reply(String::new(), true, Some(e), Vec::new())),
        };
        let budget = if profile.provider.is_local() { 24_000 } else { 160_000 };
        let (context, used) = omarchly_core::history::context(&sessions_list, &question, budget);
        let sources: Vec<(String, String)> =
            used.iter().filter_map(|id| sessions_list.iter().find(|r| &r.id == id)).map(|r| (r.id.clone(), r.display_title())).collect();
        let about = prompts::about_user(&self.cfg.profile.name, &self.cfg.profile.about);
        let lang = self.cfg.assistant.answer_language.trim();
        let system = format!(
            "You are Omarchly, a meeting assistant. You answer questions about the user's past meetings from their saved sessions, briefly and exactly.{about}{}",
            if lang.is_empty() { String::new() } else { format!("\nWrite in {lang}.") }
        );
        let effort = self.cfg.effort(profile.provider, if self.reasoning { Use::Reasoning } else { Use::Quick });
        let req = AiRequest {
            system,
            history: Vec::new(),
            user_text: omarchly_core::history::request(&question, &context),
            image: None,
            effort,
            think: self.reasoning,
            files: Vec::new(),
            files_intro: String::new(),
            code_execution: false,
            humanize: self.cfg.assistant.humanize,
            web: false,
        };
        if let Some(h) = self.history_answer.take() {
            h.abort();
        }
        self.send(reply(String::new(), false, None, sources.clone()));
        let (client, cfg, secrets, creds, ui) = (self.client.clone(), self.cfg.clone(), self.secrets.clone(), self.creds.clone(), self.ui.clone());
        self.history_answer = Some(tokio::spawn(async move {
            let mut text = String::new();
            let mut last_sent = Instant::now();
            let (ui2, src2) = (ui.clone(), sources.clone());
            let mut on_event = |ev: AiEvent| {
                if let AiEvent::Text(t) = ev {
                    text.push_str(&t);
                    if last_sent.elapsed() > Duration::from_millis(120) {
                        last_sent = Instant::now();
                        let _ = ui2.try_send(UiEvent::HistoryReply { text: text.clone(), done: false, error: None, sources: src2.clone() });
                    }
                }
            };
            let result = ai::stream(&client, &cfg, &profile, &secrets, &creds, &req, &mut on_event).await;
            let ev = match result {
                Ok(r) => UiEvent::HistoryReply { text: if r.text.trim().is_empty() { text } else { r.text }, done: true, error: None, sources },
                Err(e) => UiEvent::HistoryReply { text, done: true, error: Some(e), sources },
            };
            let _ = ui.try_send(ev);
        }));
    }
}

// ----- dashboard support: mode files, calendar, mic test, saved sessions -----

impl Engine {
    /// Reads the current mode's reference files in the background.
    fn load_mode_files(&mut self) {
        if self.mode_files_for == self.mode {
            return;
        }
        self.mode_files_for = self.mode.clone();
        self.mode_files.clear();
        let label = prompts::find_mode(&self.mode, &self.custom_modes).label;
        let files: Vec<PathBuf> = [paths::mode_files(&self.mode), paths::mode_files(&label)].concat();
        if files.is_empty() {
            return;
        }
        let (name, tx) = (self.mode.clone(), self.side_tx.clone());
        tokio::spawn(async move {
            let mut out = Vec::new();
            for (i, path) in files.iter().enumerate() {
                match files::load(1_000_000 + i as u64, path).await {
                    Ok(a) => out.push(a),
                    Err(e) => eprintln!("omarchly: mode file {}: {e}", path.display()),
                }
            }
            let _ = tx.send(SideMsg::ModeFiles(name, out));
        });
    }

    fn calendar_url(&self) -> Option<String> {
        let url = self.secrets.calendar_ics_url.trim();
        if url.is_empty() {
            return None;
        }
        // Calendar apps hand out webcal:// links; they are plain HTTPS.
        Some(url.strip_prefix("webcal://").map(|r| format!("https://{r}")).unwrap_or_else(|| url.to_string()))
    }

    /// Signed in with Google (and the client is still there).
    fn google_linked(&self) -> bool {
        let g = &self.secrets;
        !g.google_refresh_token.trim().is_empty() && !g.google_client_id.trim().is_empty() && !g.google_client_secret.trim().is_empty()
    }

    fn calendar_linked(&self) -> bool {
        self.calendar_url().is_some() || self.google_linked()
    }

    fn refresh_calendar(&mut self) {
        if !self.calendar_linked() {
            self.send(UiEvent::Meetings { linked: false, result: Ok(Vec::new()), past: Vec::new() });
            return;
        }
        self.last_calendar = Some(Instant::now());
        let (client, tx, days) = (self.client.clone(), self.side_tx.clone(), self.cfg.calendar.days_ahead.max(1) as i64);
        let ics_url = self.calendar_url();
        let google = self.google_linked().then(|| {
            let g = &self.secrets;
            (g.google_client_id.trim().to_string(), g.google_client_secret.trim().to_string(), g.google_refresh_token.trim().to_string())
        });
        tokio::spawn(async move {
            let (mut list, mut past) = (Vec::new(), Vec::new());
            let mut errors = Vec::new();
            if let Some(url) = ics_url {
                match ics_meetings(&client, url, days).await {
                    Ok((m, p)) => (list, past) = (m, p),
                    Err(e) => errors.push(e),
                }
            }
            if let Some((id, secret, refresh)) = google {
                match google_meetings(&client, &id, &secret, &refresh, days).await {
                    Ok((m, p)) => {
                        list = google::merge(list, m);
                        past = google::merge(past, p);
                    }
                    Err(e) => errors.push(e),
                }
            }
            past.reverse();
            let result = if errors.is_empty() { Ok((list, past)) } else { Err(errors.join(" ")) };
            let _ = tx.send(SideMsg::Meetings(result));
        });
    }

    /// Opens Google's sign-in page in the browser and waits for it to come
    /// back to a loopback address (OAuth for desktop apps, with PKCE).
    fn google_sign_in(&mut self) {
        let (id, secret) = (self.secrets.google_client_id.trim().to_string(), self.secrets.google_client_secret.trim().to_string());
        if id.is_empty() || secret.is_empty() {
            self.send(UiEvent::GoogleAccount { account: String::new(), error: Some("Add your Google client first (the last setup step).".into()) });
            return;
        }
        use std::sync::atomic::Ordering;
        let attempt = self.google_attempt.fetch_add(1, Ordering::SeqCst) + 1;
        let (client, tx, current) = (self.client.clone(), self.side_tx.clone(), self.google_attempt.clone());
        tokio::spawn(async move {
            let result = google_sign_in(&client, &id, &secret, current, attempt).await;
            let _ = tx.send(SideMsg::GoogleSignedIn(result));
        });
    }

    fn google_sign_out(&mut self) {
        self.google_attempt.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let token = std::mem::take(&mut self.secrets.google_refresh_token);
        self.secrets.google_account.clear();
        if let Err(e) = paths::save_secrets(&self.secrets) {
            self.send(UiEvent::Error(format!("Couldn't save: {e}")));
        }
        // Also tell Google, so the access is gone from your account too.
        if !token.is_empty() {
            let client = self.client.clone();
            tokio::spawn(async move {
                let _ = client
                    .post("https://oauth2.googleapis.com/revoke")
                    .header("content-type", "application/x-www-form-urlencoded")
                    .body(google::form(&[("token", &token)]))
                    .send()
                    .await;
            });
        }
        self.meetings.clear();
        self.send(UiEvent::GoogleAccount { account: String::new(), error: None });
        self.refresh_calendar();
    }

    fn tick_calendar(&mut self) {
        if !self.calendar_linked() {
            return;
        }
        let every = Duration::from_secs(self.cfg.calendar.refresh_minutes.max(2) as u64 * 60);
        if self.last_calendar.map(|t| t.elapsed() >= every).unwrap_or(true) {
            self.refresh_calendar();
        }
        let remind = self.cfg.calendar.remind_minutes as i64;
        if remind == 0 {
            return;
        }
        let Some(private) = self.cfg.notifications().hides(self.cfg.privacy.hide_from_screen_share) else { return };
        let now = jiff::Timestamp::now().as_second();
        let due: Vec<Meeting> = self
            .meetings
            .iter()
            .filter(|m| !m.all_day && m.start.as_second() - now <= remind * 60 && m.start.as_second() > now - 60)
            .filter(|m| !self.reminded.contains(&format!("{}@{}", m.title, m.start)))
            .cloned()
            .collect();
        for m in due {
            self.reminded.insert(format!("{}@{}", m.title, m.start));
            let mins = ((m.start.as_second() - now) as f64 / 60.0).round().max(0.0) as i64;
            let (app, summary, body) = omarchly_core::calendar::reminder_text(&m.title, mins, &people::for_reminder(&self.looked_up(&m)), private);
            let mut args = vec![format!("--app-name={app}")];
            if private {
                // Not kept in the notification history either.
                args.extend(["--icon=appointment-soon".into(), "--hint=int:transient:1".into(), "--action=start=Start".into()]);
            } else {
                args.extend(["--icon=dev.omarchly.Omarchly".into(), "--action=start=Start Omarchly".into()]);
            }
            args.extend([summary.to_string(), body]);
            let tx = self.side_tx.clone();
            tokio::spawn(async move {
                let out = tokio::process::Command::new("notify-send").args(&args).output().await;
                if let Ok(o) = out {
                    if String::from_utf8_lossy(&o.stdout).trim() == "start" {
                        let _ = tx.send(SideMsg::StartFromReminder);
                    }
                }
            });
        }
    }

    fn test_mic(&mut self, on: bool, device: Option<String>) {
        if let Some(t) = self.mic_test.take() {
            t.source.stop();
        }
        if !on {
            self.send(UiEvent::MicLevel(None));
            return;
        }
        let mut audio = self.cfg.audio.clone();
        if let Some(d) = device.filter(|d| !d.trim().is_empty()) {
            audio.mic_device = d;
        }
        let (tx, rx) = mpsc::unbounded_channel();
        match capture::start(&audio, Speaker::You, 0, 0, tx) {
            Ok(source) => self.mic_test = Some(MicTest { source, rx, started: Instant::now() }),
            Err(e) => {
                self.send(UiEvent::Error(e));
                self.send(UiEvent::MicLevel(None));
            }
        }
    }

    fn tick_mic_test(&mut self) {
        let Some(t) = self.mic_test.as_mut() else { return };
        let mut failed = None;
        while let Ok(msg) = t.rx.try_recv() {
            if let CaptureMsg::Failed { error, .. } = msg {
                failed = Some(error);
            }
        }
        let level = t.source.level();
        let expired = t.started.elapsed() > Duration::from_secs(30);
        if failed.is_some() || expired {
            if let Some(e) = failed {
                self.send(UiEvent::Error(e));
            }
            self.test_mic(false, None);
        } else {
            self.send(UiEvent::MicLevel(Some(level)));
        }
    }

    /// Gives a finished session a title and overview, unless it has one.
    fn title_session(&mut self, id: String) {
        match paths::load_session(&id) {
            Some(rec) if rec.title.trim().is_empty() && rec.worth_titling() => self.session_ask(id, SessionAsk::Title),
            _ => {}
        }
    }

    /// Runs a request about a saved session and stores what it produces.
    /// Writes the notes of a session that ended, when they're wanted.
    fn auto_notes(&mut self, id: String) {
        if !self.cfg.assistant.auto_notes || self.notes_running.contains(&id) {
            return;
        }
        if id == self.log.file_stem && self.dirty {
            self.save_session();
        }
        if paths::load_session(&id).is_some_and(|rec| rec.wants_notes()) {
            self.session_ask(id, SessionAsk::AutoNotes);
        }
    }

    fn session_ask(&mut self, id: String, kind: SessionAsk) {
        if id == self.log.file_stem {
            self.save_session();
        }
        let Some(rec) = paths::load_session(&id) else {
            self.send(UiEvent::SessionReply { id, kind: kind.label().into(), text: String::new(), done: true, error: Some("That session isn't saved.".into()) });
            return;
        };
        let reference = if kind == SessionAsk::Title || !self.reasoning { &self.cfg.ai.fast_model } else { &self.cfg.ai.reasoning_model };
        let profile = match models::resolve(&self.cfg, reference) {
            Ok(p) => p,
            Err(e) => return self.send(UiEvent::SessionReply { id, kind: kind.label().into(), text: String::new(), done: true, error: Some(e) }),
        };
        let modes = prompts::all_modes(&self.custom_modes);
        let mode = modes.iter().find(|m| m.label == rec.mode || m.name == rec.mode).cloned().unwrap_or_else(|| modes[0].clone());
        let about = prompts::about_user(&self.cfg.profile.name, &self.cfg.profile.about) + &self.meeting_context(rec.meeting.as_ref());
        let personality = prompts::find_personality(&self.cfg.assistant.personality, &paths::load_personalities());
        let system = prompts::system_prompt(&mode, &personality, &paths::load_context_docs(), &self.cfg.assistant.answer_language, &about);
        let transcript: String = {
            let t = rec.transcript_text();
            let cap = if kind == SessionAsk::Title { 12_000 } else { 400_000 };
            t.chars().take(cap).collect()
        };
        let wrapped = if transcript.is_empty() { String::new() } else { format!("<transcript>\n{transcript}\n</transcript>\n\n") };
        let log: String = rec
            .exchanges
            .iter()
            .map(|e| format!("<exchange title=\"{}\">\nRequest: {}\nAnswer: {}\n</exchange>\n", e.title, e.request, e.answer))
            .collect::<String>()
            .chars()
            .take(60_000)
            .collect();
        let log = if log.is_empty() { String::new() } else { format!("<assistant_log>\n{log}</assistant_log>\n\n") };
        let user_text = match &kind {
            SessionAsk::Notes | SessionAsk::AutoNotes => prompts::user_message(&Action::Notes, &transcript, false, &mode.notes),
            SessionAsk::Email => format!(
                "{wrapped}Draft a short follow-up email I could send after this meeting. First line: \"Subject: ...\". Then the body: thank them briefly, recap what was decided, and list next steps with owners and dates if they were said. Plain text, no Markdown, no placeholders for facts that weren't said."
            ),
            SessionAsk::Title => format!(
                "{wrapped}{log}Give this session a short title of 2 to 6 words in Title Case on the first line, with no quotes and no label. On the second line, write one or two plain sentences on what it was about."
            ),
            SessionAsk::Question(q) => format!("{wrapped}{log}About this past session: {}", q.trim()),
        };
        let what_for = match kind {
            SessionAsk::Title => Use::Small,
            SessionAsk::Notes | SessionAsk::AutoNotes => Use::Notes,
            _ if self.reasoning => Use::Reasoning,
            _ => Use::Quick,
        };
        let effort = self.cfg.effort(profile.provider, what_for);
        let think = self.reasoning && kind != SessionAsk::Title;
        // A title is a label with a set format, not something to say.
        let humanize = self.cfg.assistant.humanize && kind != SessionAsk::Title;
        let req = AiRequest { system, history: Vec::new(), user_text, image: None, effort, think, files: Vec::new(), files_intro: String::new(), code_execution: false, humanize, web: false };
        let (client, cfg, secrets, creds, ui) = (self.client.clone(), self.cfg.clone(), self.secrets.clone(), self.creds.clone(), self.ui.clone());
        let lines = rec.transcript.len();
        let notes = matches!(kind, SessionAsk::Notes | SessionAsk::AutoNotes);
        if notes {
            self.notes_running.insert(id.clone());
            // An open session page says they're being written.
            self.send(UiEvent::SessionReply { id: id.clone(), kind: kind.label().into(), text: String::new(), done: false, error: None });
        }
        let side = self.side_tx.clone();
        tokio::spawn(async move {
            let label = kind.label().to_string();
            let session = id.clone();
            let mut text = String::new();
            let mut last_sent = Instant::now();
            let ui2 = ui.clone();
            let (id2, label2) = (id.clone(), label.clone());
            let mut on_event = |ev: AiEvent| {
                if let AiEvent::Text(t) = ev {
                    text.push_str(&t);
                    if label2 != "title" && last_sent.elapsed() > Duration::from_millis(120) {
                        last_sent = Instant::now();
                        let _ = ui2.try_send(UiEvent::SessionReply { id: id2.clone(), kind: label2.clone(), text: text.clone(), done: false, error: None });
                    }
                }
            };
            let result = ai::stream(&client, &cfg, &profile, &secrets, &creds, &req, &mut on_event).await;
            match result {
                Ok(r) => {
                    let reply = if r.text.trim().is_empty() { text.clone() } else { r.text };
                    let lock = paths::sessions_lock();
                    if let Some(mut rec) = paths::load_session(&id) {
                        let changed = match &kind {
                            // Edited while these were being written.
                            SessionAsk::AutoNotes if rec.notes_edited => false,
                            SessionAsk::Notes | SessionAsk::AutoNotes if !reply.trim().is_empty() => {
                                rec.set_notes(&reply, lines);
                                true
                            }
                            SessionAsk::Title => {
                                let (title, overview) = sessions::parse_title_reply(&reply);
                                // A meeting's session keeps the meeting's name.
                                let title = rec.meeting.as_ref().map(|m| m.title.trim().to_string()).filter(|t| !t.is_empty()).unwrap_or(title);
                                if !title.is_empty() {
                                    rec.title = title;
                                    rec.overview = overview;
                                }
                                !rec.title.is_empty()
                            }
                            _ => false,
                        };
                        if changed && paths::write_session(&rec).is_ok() {
                            let _ = ui.try_send(UiEvent::SessionsChanged);
                        }
                    }
                    drop(lock);
                    let _ = ui.try_send(UiEvent::SessionReply { id, kind: label, text: reply, done: true, error: None });
                }
                Err(e) => {
                    let _ = ui.try_send(UiEvent::SessionReply { id, kind: label, text, done: true, error: Some(e) });
                }
            }
            if notes {
                let _ = side.send(SideMsg::NotesDone(session));
            }
        });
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
    notes_sections: Vec<omarchly_core::config::NoteSection>,
    profile: Profile,
    files: Vec<Attachment>,
    options: RenderOptions,
    /// What to look for in the files that are too long.
    query: Query,
    files_intro: String,
    code_execution: bool,
    action: Action,
    take_screen: Option<bool>,
    excerpt: String,
    system: String,
    history: Vec<ChatTurn>,
    effort: String,
    think: bool,
    at_ms: u64,
    lines: usize,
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
                Ok(Some(img)) => {
                    if let Ok(jpeg) = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, &img.base64) {
                        send(UiEvent::AnswerScreen(jpeg));
                    }
                    image = Some(img);
                }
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

        let user_text = prompts::user_message(&self.action, &self.excerpt, image.is_some(), &self.notes_sections);
        // Searching a huge file takes a moment: not where everything waits.
        let (files, options, query) = (self.files.clone(), self.options, self.query.clone());
        let files = tokio::task::spawn_blocking(move || attach::render(&files, options, &query)).await.unwrap_or_default();
        let req = AiRequest {
            system: self.system.clone(),
            history: self.history.clone(),
            user_text,
            image,
            effort: self.effort.clone(),
            think: self.think,
            files,
            files_intro: self.files_intro.clone(),
            code_execution: self.code_execution,
            humanize: self.cfg.assistant.humanize,
            // Notes, recaps and follow-ups come from what was said.
            web: self.cfg.assistant.web_search && matches!(self.action, Action::Assist | Action::Say | Action::Live(_) | Action::Ask(_)),
        };
        // A dropped connection before any text arrived is tried again (twice,
        // a few seconds apart), as the network comes back.
        let mut attempt = 0;
        let result = loop {
            let got_text = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let ui = self.ui.clone();
            let got = got_text.clone();
            let mut busy = false;
            let mut on_event = move |ev: AiEvent| {
                let msg = match ev {
                    AiEvent::Model(m) => UiEvent::AnswerModel(m),
                    AiEvent::Text(t) => {
                        got.store(true, std::sync::atomic::Ordering::Relaxed);
                        if busy {
                            busy = false;
                            let _ = ui.try_send(UiEvent::Busy(None));
                        }
                        UiEvent::AnswerText(t)
                    }
                    AiEvent::Fallback { from, to } => UiEvent::AnswerFallback { from, to },
                    AiEvent::Tool => {
                        busy = true;
                        UiEvent::Busy(Some("running code on your data…".into()))
                    }
                    AiEvent::Search(q) => {
                        busy = true;
                        UiEvent::Busy(Some(format!("searching the web: {q}")))
                    }
                };
                let _ = ui.try_send(msg);
            };
            let result = ai::stream(&self.client, &self.cfg, &self.profile, &self.secrets, &self.creds, &req, &mut on_event).await;
            match &result {
                Err(e) if attempt < 2 && !got_text.load(std::sync::atomic::Ordering::Relaxed) && connection_dropped(e) => {
                    attempt += 1;
                    send(UiEvent::Busy(Some(format!("connection dropped, trying again ({attempt}/2)…"))));
                    tokio::time::sleep(Duration::from_secs(if attempt == 1 { 2 } else { 6 })).await;
                }
                _ => break result,
            }
        };
        send(UiEvent::Busy(None));
        match result {
            Ok(r) => {
                send(UiEvent::AnswerDone { stop: r.stop.clone() });
                let _ = self.done.send(Finished { action: self.action, at_ms: self.at_ms, lines: self.lines, answer: r.text, stop: r.stop, ok: true });
            }
            Err(e) => {
                send(UiEvent::AnswerError(e));
                let _ = self.done.send(Finished { action: self.action, at_ms: self.at_ms, lines: self.lines, answer: String::new(), stop: String::new(), ok: false });
            }
        }
    }
}

/// Whether an error is the network going away (worth trying again), not
/// the model or the key refusing.
fn connection_dropped(e: &str) -> bool {
    e.starts_with("Couldn't reach") || e.starts_with("The answer stream broke off")
}

// ----- calendars: an iCal link and Google sign-in -----

async fn ics_meetings(client: &reqwest::Client, url: String, days: i64) -> Result<(Vec<Meeting>, Vec<Meeting>), String> {
    let resp = client.get(&url).send().await.map_err(|e| format!("Couldn't reach the calendar: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("The calendar address returned {} (check it in Settings > Calendar).", resp.status()));
    }
    let text = resp.text().await.map_err(|e| e.to_string())?;
    if !text.contains("BEGIN:VCALENDAR") {
        return Err("That address isn't an iCal feed (it should end in .ics).".to_string());
    }
    tokio::task::spawn_blocking(move || {
        let (now, tz) = (jiff::Timestamp::now(), jiff::tz::TimeZone::system());
        let mut past = omarchly_core::meetings::past_from_ics(&text, now, PAST_DAYS, &tz);
        past.reverse();
        (calendar::upcoming(&text, now, days, &tz), past)
    })
    .await
    .map_err(|e| e.to_string())
}

/// How far back "previous meetings" look.
const PAST_DAYS: i64 = 90;

/// How long a new line waits to be saved: the most a crash can lose.
const AUTOSAVE: Duration = Duration::from_secs(3);

fn random_bytes(n: usize) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let mut buf = vec![0u8; n];
    std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut buf)).map_err(|e| format!("No randomness for sign-in: {e}"))?;
    Ok(buf)
}

async fn google_sign_in(
    client: &reqwest::Client,
    id: &str,
    secret: &str,
    current: Arc<std::sync::atomic::AtomicU64>,
    attempt: u64,
) -> Result<(String, String), String> {
    let verifier = google::verifier(&random_bytes(48)?);
    let state = google::verifier(&random_bytes(16)?);
    let listener = std::net::TcpListener::bind("127.0.0.1:0").map_err(|e| format!("Couldn't open a local port for sign-in: {e}"))?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let redirect = format!("http://127.0.0.1:{port}");
    let url = google::auth_url(id, &redirect, &google::challenge(&verifier), &state);
    tokio::process::Command::new("xdg-open").arg(&url).spawn().map_err(|e| format!("Couldn't open the browser: {e}"))?;
    let code = tokio::task::spawn_blocking(move || wait_for_code(listener, &state, &current, attempt)).await.map_err(|e| e.to_string())??;
    let body = google::form(&[
        ("code", &code),
        ("client_id", id),
        ("client_secret", secret),
        ("redirect_uri", &redirect),
        ("grant_type", "authorization_code"),
        ("code_verifier", &verifier),
    ]);
    let resp = client
        .post(google::TOKEN_URL)
        .header("content-type", "application/x-www-form-urlencoded")
        .body(body)
        .send()
        .await
        .map_err(|e| format!("Couldn't reach Google: {e}"))?;
    let status = resp.status();
    let text = resp.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(google::token_error(status.as_u16(), &text));
    }
    let v: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let refresh = v.get("refresh_token").and_then(|t| t.as_str()).unwrap_or_default().to_string();
    if refresh.is_empty() {
        return Err("Google didn't hand out a lasting sign-in. Remove Omarchly at myaccount.google.com/permissions and sign in again.".into());
    }
    let email = v.get("id_token").and_then(|t| t.as_str()).and_then(google::email_from_id_token).unwrap_or_else(|| "your Google account".into());
    Ok((refresh, email))
}

/// Waits (up to 5 minutes) for the browser to come back with the code.
fn wait_for_code(listener: std::net::TcpListener, state: &str, current: &std::sync::atomic::AtomicU64, attempt: u64) -> Result<String, String> {
    use std::io::{Read, Write};
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let deadline = Instant::now() + Duration::from_secs(300);
    let page = |title: &str, body: &str| {
        let html = format!(
            "<!doctype html><meta charset=utf-8><title>Omarchly</title>\
             <body style=\"background:#111;color:#ddd;font:16px monospace;display:grid;place-items:center;height:90vh\">\
             <div><h2>{title}</h2><p>{body}</p></div>"
        );
        format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}", html.len())
    };
    loop {
        if current.load(std::sync::atomic::Ordering::SeqCst) != attempt {
            return Err("Sign-in was cancelled.".into());
        }
        if Instant::now() > deadline {
            return Err("Sign-in timed out. Click Sign in with Google to try again.".into());
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let mut buf = vec![0u8; 8192];
                let n = stream.read(&mut buf).unwrap_or(0);
                let request = String::from_utf8_lossy(&buf[..n]).to_string();
                let first = request.lines().next().unwrap_or_default().to_string();
                match google::parse_callback(&first, state) {
                    google::Callback::Code(code) => {
                        let _ = stream.write_all(page("Signed in", "Omarchly can now see your calendars. You can close this tab.").as_bytes());
                        return Ok(code);
                    }
                    google::Callback::Denied(msg) => {
                        let _ = stream.write_all(page("Not signed in", &msg).as_bytes());
                        return Err(msg);
                    }
                    google::Callback::Other => {
                        let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(100)),
            Err(e) => return Err(format!("Sign-in failed: {e}")),
        }
    }
}

/// Google's error message from an API reply, in words.
fn google_api_error(status: reqwest::StatusCode, body: &str) -> String {
    let v: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
    let msg = v.pointer("/error/message").and_then(|m| m.as_str()).unwrap_or_default();
    if body.contains("SERVICE_DISABLED") || body.contains("accessNotConfigured") || msg.contains("has not been used in project") {
        return "The Google Calendar API isn't turned on in your Google Cloud project (setup step 2).".into();
    }
    if status.as_u16() == 401 || status.as_u16() == 403 {
        return format!("Google refused to share your calendars ({status}). Sign in again in Settings > Calendar.");
    }
    if msg.is_empty() {
        format!("Google Calendar returned {status}.")
    } else {
        format!("Google Calendar: {msg}")
    }
}

async fn google_meetings(client: &reqwest::Client, id: &str, secret: &str, refresh: &str, days: i64) -> Result<(Vec<Meeting>, Vec<Meeting>), String> {
    let body = google::form(&[("client_id", id), ("client_secret", secret), ("refresh_token", refresh), ("grant_type", "refresh_token")]);
    let resp = client
        .post(google::TOKEN_URL)
        .header("content-type", "application/x-www-form-urlencoded")
        .body(body)
        .send()
        .await
        .map_err(|e| format!("Couldn't reach Google: {e}"))?;
    let status = resp.status();
    let text = resp.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(google::token_error(status.as_u16(), &text));
    }
    let v: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let token = v.get("access_token").and_then(|t| t.as_str()).ok_or("Google sent no access token.")?.to_string();
    let get = |url: String| {
        let (client, token) = (client.clone(), token.clone());
        async move {
            let resp = client.get(&url).bearer_auth(&token).send().await.map_err(|e| format!("Couldn't reach Google Calendar: {e}"))?;
            let status = resp.status();
            let text = resp.text().await.map_err(|e| e.to_string())?;
            if !status.is_success() {
                return Err(google_api_error(status, &text));
            }
            serde_json::from_str::<serde_json::Value>(&text).map_err(|e| e.to_string())
        }
    };
    let list = get(format!("{}/users/me/calendarList?minAccessRole=reader&maxResults=250", google::API)).await?;
    let now = jiff::Timestamp::now();
    let until = jiff::Timestamp::from_second(now.as_second() + days * 86400).map_err(|e| e.to_string())?;
    let since = jiff::Timestamp::from_second(now.as_second() - PAST_DAYS * 86400).map_err(|e| e.to_string())?;
    let tz = jiff::tz::TimeZone::system();
    let events = |cal: &str, from: jiff::Timestamp, to: jiff::Timestamp| {
        format!(
            "{}/calendars/{}/events?singleEvents=true&orderBy=startTime&maxResults=250&timeMin={}&timeMax={}",
            google::API,
            google::enc(cal),
            google::enc(&from.to_string()),
            google::enc(&to.to_string())
        )
    };
    let (mut all, mut past) = (Vec::new(), Vec::new());
    for cal in google::calendars_to_read(&list) {
        let reply = get(events(&cal, now, until)).await?;
        all = google::merge(all, google::meetings_from_events(&reply, now, &tz));
        // The last 90 days, for "previous meetings" with each person.
        let reply = get(events(&cal, since, now)).await?;
        let earlier: Vec<Meeting> = google::meetings_from_events(&reply, since, &tz).into_iter().filter(|m| m.start < now).collect();
        past = google::merge(past, earlier);
    }
    Ok((all, past))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn sign_in_listener_takes_the_browser_redirect() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let browser = std::thread::spawn(move || {
            let get = |path: &str| {
                let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
                write!(s, "GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").unwrap();
                let mut reply = String::new();
                let _ = s.read_to_string(&mut reply);
                reply
            };
            let favicon = get("/favicon.ico");
            let done = get("/?state=st8&code=4%2Fabc&scope=email");
            (favicon, done)
        });
        let current = std::sync::atomic::AtomicU64::new(1);
        let code = wait_for_code(listener, "st8", &current, 1);
        let (favicon, done) = browser.join().unwrap();
        assert_eq!(code, Ok("4/abc".to_string()));
        assert!(favicon.starts_with("HTTP/1.1 404"));
        assert!(done.starts_with("HTTP/1.1 200") && done.contains("Signed in"));
        // A newer sign-in makes a waiting one give up.
        let idle = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let newer = std::sync::atomic::AtomicU64::new(2);
        assert_eq!(wait_for_code(idle, "x", &newer, 1), Err("Sign-in was cancelled.".to_string()));
    }
}
