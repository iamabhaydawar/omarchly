//! Running mock interviews (`omarchly_core::practice`): the model requests,
//! answers by voice, and saving.
//!
//! Practice and a live session never run together. Starting a session puts
//! the practice away, and practice can't start during one. Answers by voice
//! use the microphone only; call audio is never captured here.

use super::*;
use omarchly_core::practice::{Interview, Setup, Step};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PracticeDoc {
    Resume,
    Job,
}

#[derive(Debug)]
pub enum PracticeCmd {
    Start(Box<Setup>),
    /// Open a saved interview, finished or not.
    Open(String),
    Answer(String),
    Skip,
    /// The next question, or the report after the last one.
    Next,
    /// End here and write the report.
    Finish,
    /// Write a suggested answer to this question.
    Suggest(usize),
    /// Run the step that failed or was stopped.
    Retry,
    /// Stop what's being written.
    Stop,
    /// Answer by voice, or stop.
    Mic(bool),
    /// Read a résumé or job description from a file.
    Load(PracticeDoc, PathBuf),
    /// Put the interview away (it's saved).
    Close,
    /// Send the current state (the page was just opened).
    Show,
}

/// Everything the practice page shows.
#[derive(Debug, Clone, Default)]
pub struct PracticeView {
    pub interview: Option<Interview>,
    /// What's being written now.
    pub working: Option<Step>,
    /// There's a step to run again, or to pick up.
    pub can_retry: bool,
    pub error: Option<String>,
    pub recording: bool,
    /// Recording stopped, but the last words are still being written down.
    pub hearing: bool,
}

pub(super) struct PracticeDone {
    gen: u64,
    step: Step,
    result: Result<String, String>,
}

#[derive(Default)]
pub(super) struct PracticeState {
    interview: Option<Interview>,
    working: Option<Step>,
    failed: Option<Step>,
    error: Option<String>,
    task: Option<JoinHandle<()>>,
    mic: Option<capture::Source>,
    hearing: bool,
    mic_gen: u64,
    asked_at: Option<Instant>,
    /// Bumped by each request, so a stopped one's reply is ignored.
    gen: u64,
}

impl Engine {
    pub(super) fn practice(&mut self, cmd: PracticeCmd) {
        if !self.cfg.experimental.interview_practice {
            self.send(UiEvent::Error("Interview practice is off (Settings > Experimental).".into()));
            return;
        }
        let blocked = self.in_session() && matches!(cmd, PracticeCmd::Start(_) | PracticeCmd::Open(_) | PracticeCmd::Mic(true));
        if blocked {
            self.practice.error = Some("End the live session first. Practice is for rehearsing, so the two don't run together.".into());
            return self.send_practice();
        }
        match cmd {
            PracticeCmd::Start(setup) => {
                self.practice_put_away();
                let (started, id) = now_strings();
                self.practice.interview = Some(Interview::new(id, started, now_unix(), *setup));
                self.practice_run(Step::Question);
            }
            PracticeCmd::Open(id) => {
                self.practice_put_away();
                match paths::load_practice(&id) {
                    Some(i) => {
                        if i.open_turn().is_some() {
                            self.practice.asked_at = Some(Instant::now());
                        }
                        self.practice.interview = Some(i);
                    }
                    None => self.practice.error = Some("That interview isn't saved any more.".into()),
                }
                self.send_practice();
            }
            PracticeCmd::Answer(text) => {
                self.practice_mic_off();
                let seconds = self.practice.asked_at.map(|t| t.elapsed().as_secs()).unwrap_or(0);
                self.practice_move(|i| i.answer(&text, seconds).map(Some));
            }
            PracticeCmd::Skip => {
                self.practice_mic_off();
                self.practice_move(|i| i.skip());
            }
            PracticeCmd::Next => self.practice_move(|i| i.next().map(Some)),
            PracticeCmd::Finish => {
                self.practice_mic_off();
                self.practice_move(|i| i.finish().map(Some));
            }
            PracticeCmd::Suggest(n) => self.practice_move(|i| i.suggest(n).map(Some)),
            PracticeCmd::Retry => {
                let failed = self.practice.failed;
                self.practice_move(|i| Ok(failed.or_else(|| i.pending())));
            }
            PracticeCmd::Stop => {
                if let Some(step) = self.practice.working.take() {
                    self.practice_abort();
                    self.practice.failed = Some(step);
                }
                self.send_practice();
            }
            PracticeCmd::Mic(on) => {
                if on {
                    self.practice_mic_on();
                } else {
                    self.practice_mic_off();
                }
                self.send_practice();
            }
            PracticeCmd::Load(doc, path) => {
                let ui = self.ui.clone();
                tokio::spawn(async move {
                    let result = files::load(0, &path).await.and_then(|a| {
                        let text = a.text.trim().to_string();
                        if text.is_empty() {
                            Err(format!("There's no readable text in {}. For a PDF, install poppler (pdftotext); a scan has no text to read.", a.name))
                        } else {
                            Ok(text)
                        }
                    });
                    let _ = ui.try_send(UiEvent::PracticeDoc { doc, result });
                });
            }
            PracticeCmd::Close => {
                self.practice_put_away();
                self.send_practice();
            }
            PracticeCmd::Show => self.send_practice(),
        }
    }

    pub(super) fn send_practice(&self) {
        let p = &self.practice;
        let pending = p.failed.is_some() || p.interview.as_ref().and_then(Interview::pending).is_some();
        self.send(UiEvent::Practice(Box::new(PracticeView {
            interview: p.interview.clone(),
            working: p.working,
            can_retry: p.working.is_none() && pending,
            error: p.error.clone(),
            recording: p.mic.is_some(),
            hearing: p.mic.is_none() && p.hearing,
        })));
    }

    /// Changes the interview, saves it and runs the step that follows.
    fn practice_move(&mut self, f: impl FnOnce(&mut Interview) -> Result<Option<Step>, &'static str>) {
        if self.practice.working.is_some() {
            return; // One thing at a time; the page shows what's running.
        }
        let Some(i) = self.practice.interview.as_mut() else { return self.send_practice() };
        match f(i) {
            Ok(step) => {
                self.practice.error = None;
                self.practice.failed = None;
                self.practice_save();
                match step {
                    Some(step) => self.practice_run(step),
                    None => self.send_practice(),
                }
            }
            Err(e) => {
                self.practice.error = Some(e.into());
                self.send_practice();
            }
        }
    }

    fn practice_run(&mut self, step: Step) {
        let Some(interview) = self.practice.interview.as_ref() else { return };
        self.practice.error = None;
        self.practice.failed = None;
        let profile = match self.active_profile() {
            Ok(p) => p,
            Err(e) => {
                self.practice.failed = Some(step);
                self.practice.error = Some(e);
                return self.send_practice();
            }
        };
        let mut notes = paths::load_context_docs();
        let mut asking = interview.clone();
        if profile.provider.is_local() {
            // Local models have a small memory; keep room for the answers.
            notes.clear();
            for (text, max) in [(&mut asking.setup.resume, 8_000), (&mut asking.setup.job, 5_000)] {
                *text = text.chars().take(max).collect();
            }
        }
        let tone = prompts::find_personality(&asking.setup.tone, &paths::load_personalities());
        let about = prompts::about_user(&self.cfg.profile.name, &self.cfg.profile.about);
        let what_for = if self.reasoning {
            Use::Reasoning
        } else if step == Step::Question {
            Use::Quick
        } else {
            Use::Notes
        };
        let req = AiRequest {
            system: asking.system_prompt(&tone, &about, &notes, &self.cfg.assistant.answer_language),
            history: Vec::new(),
            user_text: asking.request(step),
            image: None,
            effort: self.cfg.effort(profile.provider, what_for),
            think: self.reasoning,
            files: Vec::new(),
            files_intro: String::new(),
            code_execution: false,
            // Replies have a set format (scores, sections) that is read back.
            humanize: false,
            web: false,
        };
        self.practice_abort();
        self.practice.working = Some(step);
        let gen = self.practice.gen;
        self.send_practice();
        let (client, cfg, secrets, creds) = (self.client.clone(), self.cfg.clone(), self.secrets.clone(), self.creds.clone());
        let (ui, side) = (self.ui.clone(), self.side_tx.clone());
        self.practice.task = Some(tokio::spawn(async move {
            let mut text = String::new();
            let mut last_sent = Instant::now();
            let mut on_event = |ev: AiEvent| {
                if let AiEvent::Text(t) = ev {
                    text.push_str(&t);
                    // A question appears whole, without its label.
                    if step != Step::Question && last_sent.elapsed() > Duration::from_millis(120) {
                        last_sent = Instant::now();
                        let _ = ui.try_send(UiEvent::PracticeText(text.clone()));
                    }
                }
            };
            let result = ai::stream(&client, &cfg, &profile, &secrets, &creds, &req, &mut on_event).await;
            let result = result.and_then(|r| match r.stop.as_str() {
                "refusal" => Err("The model declined this request. Try again, or change the role or the instructions.".into()),
                _ if r.text.trim().is_empty() => Ok(text),
                _ => Ok(r.text),
            });
            let _ = side.send(SideMsg::Practice(PracticeDone { gen, step, result }));
        }));
    }

    pub(super) fn on_practice_done(&mut self, done: PracticeDone) {
        if done.gen != self.practice.gen {
            return;
        }
        self.practice.working = None;
        self.practice.task = None;
        let Some(i) = self.practice.interview.as_mut() else { return };
        match done.result.and_then(|text| i.apply(done.step, &text)) {
            Ok(()) => {
                if done.step == Step::Question {
                    self.practice.asked_at = Some(Instant::now());
                }
                self.practice_save();
            }
            Err(e) => {
                self.practice.failed = Some(done.step);
                self.practice.error = Some(e);
            }
        }
        self.send_practice();
    }

    fn practice_abort(&mut self) {
        self.practice.gen += 1;
        if let Some(h) = self.practice.task.take() {
            h.abort();
        }
    }

    fn practice_save(&mut self) {
        if !self.cfg.privacy.save_sessions {
            return;
        }
        if let Some(i) = self.practice.interview.as_ref().filter(|i| !i.turns.is_empty()) {
            if let Err(e) = paths::write_practice(i) {
                self.send(UiEvent::Error(format!("Couldn't save the interview: {e}")));
            }
        }
    }

    /// Stops everything and closes the interview. It was saved after each
    /// change, and saving again could bring back one just deleted.
    pub(super) fn practice_put_away(&mut self) {
        self.practice_mic_off();
        self.practice_abort();
        self.practice = PracticeState { gen: self.practice.gen, mic_gen: self.practice.mic_gen, ..Default::default() };
    }

    /// A live session is starting, or the feature was turned off.
    pub(super) fn practice_make_way(&mut self) {
        if self.practice.interview.is_some() {
            self.practice_put_away();
            self.send(UiEvent::Notice("Interview practice was closed.".into()));
            self.send_practice();
        }
    }

    fn practice_mic_on(&mut self) {
        let turn = self.practice.interview.as_ref().and_then(Interview::open_turn);
        let (Some(turn), None) = (turn, &self.practice.mic) else { return };
        if let Err(e) = self.transcription_ready() {
            self.practice.error = Some(e);
            return;
        }
        let (tx, mut rx) = mpsc::unbounded_channel();
        match capture::start(&self.cfg.audio, Speaker::You, 0, 0, tx) {
            Ok(source) => {
                self.practice.error = None;
                self.practice.mic = Some(source);
                self.practice.hearing = true;
                self.practice.mic_gen += 1;
            }
            Err(e) => {
                self.practice.error = Some(e);
                return;
            }
        }
        let (client, cfg, secrets, offline, ui, side) =
            (self.client.clone(), self.cfg.transcription.clone(), self.secrets.clone(), self.offline.clone(), self.ui.clone(), self.side_tx.clone());
        let gen = self.practice.mic_gen;
        // One phrase after another, so the answer keeps its order. Ends when
        // the recorder does.
        tokio::spawn(async move {
            while let Some(msg) = rx.recv().await {
                match msg {
                    CaptureMsg::Segment { segment, .. } if duration_ms(segment.samples.len(), SAMPLE_RATE) >= 300 => {
                        let wav = wav_encode(&segment.samples, SAMPLE_RATE);
                        let heard = stt::transcribe(&client, &cfg, &secrets, &offline, wav, tokio::sync::watch::channel(false).1).await.map(|h| {
                            if let Some(n) = h.notice {
                                let _ = ui.try_send(UiEvent::Notice(n));
                            }
                            h.text
                        });
                        let ev = match heard {
                            Ok(text) if omarchly_core::transcript::is_phantom(text.trim()) => continue,
                            Ok(text) => UiEvent::PracticeHeard { turn, text: text.trim().to_string() },
                            Err(e) => UiEvent::Error(e),
                        };
                        let _ = ui.try_send(ev);
                    }
                    CaptureMsg::Segment { .. } => {}
                    CaptureMsg::Failed { error, .. } => {
                        let _ = side.send(SideMsg::PracticeMicFailed(error));
                    }
                }
            }
            let _ = side.send(SideMsg::PracticeHeardAll(gen));
        });
    }

    pub(super) fn on_practice_heard_all(&mut self, gen: u64) {
        if gen == self.practice.mic_gen && self.practice.hearing {
            self.practice.hearing = false;
            self.send_practice();
        }
    }

    fn practice_mic_off(&mut self) {
        if let Some(s) = self.practice.mic.take() {
            s.stop();
        }
    }

    pub(super) fn on_practice_mic_failed(&mut self, error: String) {
        // Not from a recorder that was already replaced or stopped.
        if self.practice.mic.take().is_some() {
            self.practice.error = Some(error);
            self.send_practice();
        }
    }
}
