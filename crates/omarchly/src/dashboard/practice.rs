//! The Interview practice page: set up a mock interview, take it, and look
//! back at earlier ones. The engine runs the interview; this draws what it
//! sends (`PracticeView`) and never keeps its own copy of the state.

use super::*;
use crate::engine::{PracticeCmd, PracticeDoc, PracticeView};
use omarchly_core::practice::{self, Interview, Kind, Length, Saved, Setup, Step, Style, Turn, MAX_QUESTIONS};

const LENGTHS: [&str; 3] = ["Short", "Medium", "Long"];
const STYLES: [&str; 2] = ["Coach me after each answer", "Mock interview, feedback at the end"];

thread_local! {
    /// The answer being typed and the interview it's for, and a setup that
    /// wasn't started yet. Switching between detectable and undetectable
    /// rebuilds the dashboard, and this keeps both.
    static DRAFT: RefCell<(String, String)> = const { RefCell::new((String::new(), String::new())) };
    static SETUP: RefCell<Option<Saved>> = const { RefCell::new(None) };
}

pub(super) struct Page {
    stack: gtk::Stack,
    // setting up
    progress: gtk::Box,
    kinds: RefCell<Vec<gtk::ToggleButton>>,
    role: gtk::Entry,
    company: gtk::Entry,
    resume: gtk::TextView,
    job: gtk::TextView,
    style: gtk::DropDown,
    questions: gtk::SpinButton,
    length: gtk::DropDown,
    tone: gtk::DropDown,
    interviewer: gtk::TextView,
    past: gtk::Box,
    setup_error: gtk::Label,
    // the interview
    title: gtk::Label,
    meta: gtk::Label,
    finish: gtk::Button,
    copy: gtk::Button,
    turns: gtk::Box,
    working: gtk::Box,
    working_text: gtk::Label,
    partial: gtk::Label,
    error: gtk::Label,
    answer_box: gtk::Box,
    answer: gtk::TextView,
    submit: gtk::Button,
    mic: gtk::Button,
    hint: gtk::Button,
    skip: gtk::Button,
    next: gtk::Button,
    retry: gtk::Button,
    scroll: gtk::ScrolledWindow,
    // data
    view: RefCell<PracticeView>,
    saved: RefCell<Saved>,
    kind: Cell<Kind>,
    tones: RefCell<Vec<String>>,
    /// The setup form was filled in; later visits keep what's in it.
    filled: Cell<bool>,
}

impl Page {
    pub(super) fn new() -> Page {
        let entry = |ph: &str| gtk::Entry::builder().placeholder_text(ph).hexpand(true).build();
        Page {
            stack: gtk::Stack::builder().transition_type(gtk::StackTransitionType::Crossfade).transition_duration(120).build(),
            progress: gtk::Box::new(gtk::Orientation::Vertical, 6),
            kinds: RefCell::new(Vec::new()),
            role: entry("Such as Backend engineer"),
            company: entry("Optional"),
            resume: editor(110),
            job: editor(110),
            style: dd(&STYLES),
            questions: spin(1.0, MAX_QUESTIONS as f64),
            length: dd(&LENGTHS),
            tone: dd(&["Default"]),
            interviewer: editor(110),
            past: gtk::Box::new(gtk::Orientation::Vertical, 2),
            setup_error: wrapped("", &["error"]),
            title: wrapped("", &["page-title"]),
            meta: label("", &["muted"]),
            finish: gtk::Button::with_label("End and get the report"),
            copy: gtk::Button::with_label("Copy all"),
            turns: gtk::Box::new(gtk::Orientation::Vertical, 10),
            working: gtk::Box::new(gtk::Orientation::Vertical, 6),
            working_text: label("", &["muted"]),
            partial: wrapped("", &[]),
            error: wrapped("", &["error"]),
            answer_box: gtk::Box::new(gtk::Orientation::Vertical, 6),
            answer: editor(140),
            submit: gtk::Button::with_label("Submit answer"),
            mic: gtk::Button::with_label("\u{f130} Speak"),
            hint: gtk::Button::with_label("Show a suggested answer"),
            skip: gtk::Button::with_label("Skip"),
            next: gtk::Button::with_label("Next question"),
            retry: gtk::Button::with_label("Try again"),
            scroll: gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).hexpand(true).build(),
            view: RefCell::new(PracticeView::default()),
            saved: RefCell::new(Saved::default()),
            kind: Cell::new(Kind::default()),
            tones: RefCell::new(vec!["default".into()]),
            filled: Cell::new(false),
        }
    }
}

/// A text box that scrolls once it's a few lines long.
fn boxed_editor(tv: &gtk::TextView, max: i32) -> gtk::ScrolledWindow {
    gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).propagate_natural_height(true).max_content_height(max).child(tv).build()
}

fn score_label(score: f64) -> gtk::Label {
    let class = if score >= 4.0 {
        "ok"
    } else if score >= 3.0 {
        "warn"
    } else {
        "error"
    };
    label(&format!("{}/5", (score * 10.0).round() / 10.0), &["badge", class])
}

impl Dashboard {
    fn practice_send(&self, cmd: PracticeCmd) {
        self.send(EngineCmd::Practice(cmd));
    }

    pub(super) fn build_practice(self: &Rc<Self>) -> gtk::Widget {
        let p = &self.practice;
        p.stack.add_named(&self.build_practice_setup(), Some("setup"));
        p.stack.add_named(&self.build_practice_interview(), Some("interview"));
        p.stack.clone().upcast()
    }

    fn build_practice_setup(self: &Rc<Self>) -> gtk::Widget {
        let p = &self.practice;
        let (scroll, c) = page(
            "Interview practice",
            "Rehearse before the real thing. Omarchly plays the interviewer: it asks the questions, listens to your answers and tells you how to improve. It doesn't listen to calls or look at your screen here, and it can't run during a live session.",
        );
        c.append(&p.progress);

        c.append(&label("Interview", &["section-title"]));
        let grid = gtk::Grid::builder().row_spacing(8).column_spacing(8).column_homogeneous(true).build();
        let mut first: Option<gtk::ToggleButton> = None;
        for (i, kind) in Kind::ALL.into_iter().enumerate() {
            let text = gtk::Box::new(gtk::Orientation::Vertical, 2);
            text.set_margin_top(8);
            text.set_margin_bottom(8);
            text.append(&label(kind.label(), &["row-title"]));
            text.append(&wrapped(kind.about(), &["muted", "small"]));
            let b = gtk::ToggleButton::builder().child(&text).build();
            match &first {
                Some(f) => b.set_group(Some(f)),
                None => first = Some(b.clone()),
            }
            let d = self.clone();
            b.connect_toggled(move |b| {
                if b.is_active() && d.practice.kind.get() != kind {
                    d.practice_keep_interviewer();
                    d.practice.kind.set(kind);
                    let text = d.practice.saved.borrow().interviewer(kind);
                    d.practice.interviewer.buffer().set_text(&text);
                }
            });
            grid.attach(&b, (i % 2) as i32, (i / 2) as i32, 1, 1);
            p.kinds.borrow_mut().push(b);
        }
        c.append(&grid);

        c.append(&label("The job", &["section-title"]));
        let job = gtk::Grid::builder().row_spacing(6).column_spacing(10).build();
        job.attach(&label("Role", &[]), 0, 0, 1, 1);
        job.attach(&p.role, 1, 0, 1, 1);
        job.attach(&label("Company", &[]), 0, 1, 1, 1);
        job.attach(&p.company, 1, 1, 1, 1);
        c.append(&job);
        for (title, about, tv, doc) in [
            ("Job description", "Paste it, or load a file. Questions follow what it asks for.", &p.job, PracticeDoc::Job),
            ("Your résumé", "Paste it, or load a PDF, Word or text file. Questions and suggested answers use it, and nothing is made up beyond it.", &p.resume, PracticeDoc::Resume),
        ] {
            let head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            let t = label(title, &["section-title"]);
            t.set_hexpand(true);
            let load = gtk::Button::with_label("Load a file…");
            head.append(&t);
            head.append(&load);
            c.append(&head);
            c.append(&wrapped(about, &["muted", "small"]));
            c.append(&boxed_editor(tv, 200));
            let d = self.clone();
            load.connect_clicked(move |_| d.practice_pick(doc));
        }

        c.append(&label("How it runs", &["section-title"]));
        c.append(&setting_row("\u{f075}", "Style", "Coaching gives feedback and a suggested answer as you go. A mock interview saves both for the end, like the real thing.", &p.style));
        c.append(&setting_row("\u{f0cb}", "Questions", "Follow-ups count too.", &p.questions));
        c.append(&setting_row("\u{f035}", "Length", "Of suggested answers and feedback.", &p.length));
        c.append(&setting_row("\u{f075}", "Tone", "Of suggested answers and feedback. Add your own in Settings > Profile > Answer styles.", &p.tone));

        let own = gtk::Box::new(gtk::Orientation::Vertical, 6);
        own.set_margin_top(6);
        own.append(&wrapped("How the interviewer runs this kind of interview. Change it to match the company or what you want to work on; it's kept for next time.", &["muted", "small"]));
        own.append(&boxed_editor(&p.interviewer, 220));
        let reset = gtk::Button::with_label("Use the template's");
        reset.set_halign(gtk::Align::Start);
        own.append(&reset);
        c.append(&gtk::Expander::builder().label("Interviewer instructions").child(&own).build());
        let d = self.clone();
        reset.connect_clicked(move |_| d.practice.interviewer.buffer().set_text(d.practice.kind.get().interviewer()));

        c.append(&p.setup_error);
        let start = gtk::Button::with_label("Start practicing");
        start.add_css_class("primary");
        start.set_halign(gtk::Align::Start);
        c.append(&start);
        c.append(&wrapped("Your résumé, the job description and your answers go to the AI model you've chosen, like everything else you ask. Interviews are kept on this computer, unless Save sessions is off in Privacy & data.", &["muted", "small"]));
        let d = self.clone();
        start.connect_clicked(move |_| d.practice_start());

        c.append(&label("Earlier interviews", &["section-title"]));
        c.append(&p.past);
        scroll.upcast()
    }

    fn build_practice_interview(self: &Rc<Self>) -> gtk::Widget {
        let p = &self.practice;
        let content = gtk::Box::new(gtk::Orientation::Vertical, 10);
        content.add_css_class("page");
        let head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let back = gtk::Button::with_label("← Practice");
        back.set_valign(gtk::Align::Start);
        let titles = gtk::Box::new(gtk::Orientation::Vertical, 2);
        titles.set_hexpand(true);
        titles.append(&p.title);
        titles.append(&p.meta);
        for b in [&p.finish, &p.copy] {
            b.set_valign(gtk::Align::Start);
        }
        head.append(&back);
        head.append(&titles);
        head.append(&p.copy);
        head.append(&p.finish);
        content.append(&head);
        content.append(&p.turns);

        let status = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        p.working_text.set_hexpand(true);
        let stop = gtk::Button::with_label("Stop");
        status.append(&p.working_text);
        status.append(&stop);
        p.working.add_css_class("card");
        p.working.append(&status);
        p.working.append(&p.partial);
        content.append(&p.working);
        content.append(&p.error);
        p.retry.set_halign(gtk::Align::Start);
        content.append(&p.retry);

        p.answer_box.append(&label("Your answer", &["section-title"]));
        p.answer_box.append(&boxed_editor(&p.answer, 320));
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        p.submit.add_css_class("primary");
        p.submit.set_tooltip_text(Some("Ctrl+Enter"));
        p.mic.set_tooltip_text(Some("Answer out loud. Only your microphone is used; you can edit the text before you submit it."));
        row.append(&p.submit);
        row.append(&p.mic);
        row.append(&p.hint);
        row.append(&p.skip);
        p.answer_box.append(&row);
        content.append(&p.answer_box);
        p.next.add_css_class("primary");
        p.next.set_halign(gtk::Align::Start);
        content.append(&p.next);
        p.scroll.set_child(Some(&content));

        p.answer.buffer().set_text(&DRAFT.with(|t| t.borrow().1.clone()));
        p.answer.buffer().connect_changed(|b| {
            let text = b.text(&b.start_iter(), &b.end_iter(), false).to_string();
            DRAFT.with(|t| t.borrow_mut().1 = text);
        });
        // Out of sight, the microphone goes off.
        let d = self.clone();
        self.window.connect_unmap(move |_| d.practice_quiet());
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let d = self.clone();
        keys.connect_key_pressed(move |_, key, _, mods| {
            use gtk::gdk::{Key, ModifierType};
            if matches!(key, Key::Return | Key::KP_Enter) && mods.contains(ModifierType::CONTROL_MASK) {
                d.practice_submit();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        p.answer.add_controller(keys);

        let d = self.clone();
        back.connect_clicked(move |_| {
            d.practice_send(PracticeCmd::Close);
        });
        let d = self.clone();
        p.finish.connect_clicked(move |_| d.practice_send(PracticeCmd::Finish));
        let d = self.clone();
        p.copy.connect_clicked(move |b| {
            if let Some(i) = d.practice.view.borrow().interview.as_ref() {
                b.clipboard().set_text(&i.to_markdown());
            }
            d.toast("Interview copied.");
        });
        let d = self.clone();
        stop.connect_clicked(move |_| d.practice_send(PracticeCmd::Stop));
        let d = self.clone();
        p.retry.connect_clicked(move |_| d.practice_send(PracticeCmd::Retry));
        let d = self.clone();
        p.submit.connect_clicked(move |_| d.practice_submit());
        let d = self.clone();
        p.mic.connect_clicked(move |_| {
            let on = d.practice.view.borrow().recording;
            d.practice_send(PracticeCmd::Mic(!on));
        });
        let d = self.clone();
        p.hint.connect_clicked(move |_| {
            let open = d.practice.view.borrow().interview.as_ref().and_then(Interview::open_turn);
            if let Some(i) = open {
                d.practice_send(PracticeCmd::Suggest(i));
            }
        });
        let d = self.clone();
        p.skip.connect_clicked(move |_| {
            d.practice.answer.buffer().set_text("");
            d.practice_send(PracticeCmd::Skip);
        });
        let d = self.clone();
        p.next.connect_clicked(move |_| d.practice_send(PracticeCmd::Next));
        p.scroll.clone().upcast()
    }

    /// Fills the page when it's opened, and asks for the interview going on.
    pub(super) fn open_practice(self: &Rc<Self>) {
        let p = &self.practice;
        let again = p.filled.replace(true);
        let saved = if again { p.saved.borrow().clone() } else { SETUP.take().unwrap_or_else(paths::load_practice_setup) };
        let s = saved.setup.clone();
        let tone = if again { p.tones.borrow().get(p.tone.selected() as usize).cloned().unwrap_or_default() } else { s.tone.clone() };
        // Every time: your own answer styles may have changed.
        let styles = prompts::all_personalities(&paths::load_personalities());
        let labels: Vec<&str> = styles.iter().map(|t| t.label.as_str()).collect();
        p.tone.set_model(Some(&gtk::StringList::new(&labels)));
        p.tone.set_selected(styles.iter().position(|t| t.name == tone).unwrap_or(0) as u32);
        *p.tones.borrow_mut() = styles.iter().map(|t| t.name.clone()).collect();
        self.render_practice_past();
        self.practice_send(PracticeCmd::Show);
        if again {
            return;
        }
        p.role.set_text(&s.role);
        p.company.set_text(&s.company);
        p.resume.buffer().set_text(&s.resume);
        p.job.buffer().set_text(&s.job);
        p.style.set_selected((s.style == Style::Mock) as u32);
        p.questions.set_value(s.questions as f64);
        p.length.set_selected(Length::ALL.iter().position(|l| *l == s.length).unwrap_or(1) as u32);
        p.kind.set(s.kind);
        p.interviewer.buffer().set_text(&saved.interviewer(s.kind));
        *p.saved.borrow_mut() = saved;
        if let Some(b) = Kind::ALL.iter().position(|k| *k == s.kind).and_then(|i| p.kinds.borrow().get(i).cloned()) {
            b.set_active(true);
        }
    }

    /// Stops recording when the page can't be seen any more.
    pub(super) fn practice_quiet(&self) {
        if self.practice.view.borrow().recording {
            self.practice_send(PracticeCmd::Mic(false));
        }
    }

    /// Keeps an unfinished setup for the window that replaces this one.
    pub(super) fn stash_practice(&self) {
        if self.practice.filled.get() {
            self.practice_keep_interviewer();
            let mut saved = self.practice.saved.borrow().clone();
            saved.setup = self.practice_setup();
            SETUP.set(Some(saved));
        }
    }

    /// Saved interviews and the kept résumé were deleted.
    pub(super) fn forget_practice(self: &Rc<Self>) {
        SETUP.set(None);
        DRAFT.set(Default::default());
        self.practice.answer.buffer().set_text("");
        self.practice.filled.set(false);
        self.render_practice_past();
    }

    fn practice_keep_interviewer(&self) {
        let p = &self.practice;
        p.saved.borrow_mut().set_interviewer(p.kind.get(), &text_of(&p.interviewer));
    }

    fn practice_start(self: &Rc<Self>) {
        let p = &self.practice;
        self.practice_keep_interviewer();
        let setup = self.practice_setup();
        let mut saved = p.saved.borrow().clone();
        // Kept for next time; each template's own instructions are stored
        // on their own. With saving off, the résumé isn't written down.
        saved.setup = Setup { interviewer: String::new(), ..setup.clone() };
        if !self.state.borrow().config.privacy.save_sessions {
            saved.setup.resume.clear();
            saved.setup.job.clear();
        }
        if let Err(e) = paths::save_practice_setup(&saved) {
            self.toast(&format!("Couldn't save the setup: {e}"));
        }
        *p.saved.borrow_mut() = saved;
        p.answer.buffer().set_text("");
        self.practice_send(PracticeCmd::Start(Box::new(setup)));
    }

    /// The form as it is now.
    fn practice_setup(&self) -> Setup {
        let p = &self.practice;
        let kind = p.kind.get();
        Setup {
            kind,
            style: if p.style.selected() == 1 { Style::Mock } else { Style::Coach },
            role: p.role.text().trim().to_string(),
            company: p.company.text().trim().to_string(),
            resume: text_of(&p.resume).trim().to_string(),
            job: text_of(&p.job).trim().to_string(),
            questions: p.questions.value_as_int().max(1) as u32,
            length: Length::ALL.get(p.length.selected() as usize).copied().unwrap_or_default(),
            tone: p.tones.borrow().get(p.tone.selected() as usize).cloned().unwrap_or_else(|| "default".into()),
            interviewer: p.saved.borrow().interviewer(kind),
        }
    }

    fn practice_submit(self: &Rc<Self>) {
        let text = text_of(&self.practice.answer);
        if text.trim().is_empty() {
            self.toast("Write or say an answer first, or skip the question.");
            return;
        }
        let (recording, hearing) = {
            let v = self.practice.view.borrow();
            (v.recording, v.hearing)
        };
        if recording || hearing {
            self.toast(if recording { "Stop recording first." } else { "Just a moment: your last words are still being written down." });
            return;
        }
        let ready = {
            let v = self.practice.view.borrow();
            v.working.is_none() && v.interview.as_ref().is_some_and(|i| i.open_turn().is_some())
        };
        if ready {
            self.practice_send(PracticeCmd::Answer(text));
            self.practice.answer.buffer().set_text("");
        }
    }

    fn practice_pick(self: &Rc<Self>, doc: PracticeDoc) {
        let title = if doc == PracticeDoc::Resume { "Your résumé" } else { "The job description" };
        let dialog = gtk::FileDialog::builder().title(title).modal(true).build();
        let d = self.clone();
        dialog.open(Some(&self.window), None::<&gio::Cancellable>, move |res| {
            if let Some(path) = res.ok().and_then(|f| f.path()) {
                d.practice_send(PracticeCmd::Load(doc, path));
            }
        });
    }

    fn render_practice_past(self: &Rc<Self>) {
        let p = &self.practice;
        let all = paths::list_practice();
        clear(&p.progress);
        let progress = practice::progress(&all);
        if !progress.is_empty() {
            p.progress.append(&label("How you're doing", &["section-title"]));
        }
        for g in progress {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
            row.add_css_class("card");
            let text = gtk::Box::new(gtk::Orientation::Vertical, 2);
            text.set_hexpand(true);
            text.append(&label(g.kind.label(), &["row-title"]));
            let trend = match g.previous {
                Some(b) if g.latest > b + 0.05 => format!("up from {:.1}", b),
                Some(b) if g.latest < b - 0.05 => format!("down from {:.1}", b),
                Some(_) => "same as last time".into(),
                None => "first one".into(),
            };
            let count = if g.finished == 1 { "1 interview".to_string() } else { format!("{} interviews", g.finished) };
            text.append(&wrapped(&format!("{count}, {trend}. Work on: {}.", g.weakest.to_lowercase()), &["muted", "small"]));
            row.append(&text);
            let score = score_label(g.latest);
            score.set_valign(gtk::Align::Center);
            row.append(&score);
            p.progress.append(&row);
        }

        clear(&p.past);
        if all.is_empty() {
            p.past.append(&wrapped("None yet. They're saved here with your answers, the feedback and the report.", &["muted"]));
        }
        for i in all {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            let b = gtk::Button::new();
            b.add_css_class("session-row");
            b.set_hexpand(true);
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 10);
            let t = label(&i.title(), &["row-title"]);
            t.set_hexpand(true);
            t.set_ellipsize(gtk::pango::EllipsizeMode::End);
            line.append(&t);
            line.append(&label(&i.started, &["muted", "small"]));
            match i.report.as_ref().map(|r| r.overall()) {
                Some(Some(o)) => line.append(&score_label(o)),
                Some(None) => line.append(&label("Finished", &["badge"])),
                None => line.append(&label("Not finished", &["badge"])),
            }
            b.set_child(Some(&line));
            let (d, id) = (self.clone(), i.id.clone());
            b.connect_clicked(move |_| d.practice_send(PracticeCmd::Open(id.clone())));
            let del = gtk::Button::with_label("\u{f1f8}");
            del.set_tooltip_text(Some("Delete this interview"));
            del.add_css_class("danger");
            let (d, id) = (self.clone(), i.id.clone());
            del.connect_clicked(move |_| {
                let (d2, id) = (d.clone(), id.clone());
                d.confirm("Delete this interview?", "Your answers, the feedback and the report are deleted. This can't be undone.", "Delete", move || {
                    paths::delete_practice(&id);
                    d2.render_practice_past();
                });
            });
            row.append(&b);
            row.append(&del);
            p.past.append(&row);
        }
    }

    // ----- what the engine sends -----

    pub fn on_practice(self: &Rc<Self>, view: PracticeView) {
        let p = &self.practice;
        let before = p.view.replace(view);
        let v = p.view.borrow();
        // Nothing to answer, nothing to come: every question was skipped.
        let stuck = v.interview.as_ref().filter(|i| !i.finished() && v.working.is_none() && !v.can_retry && i.open_turn().is_none());
        let stuck = stuck.and_then(|i| i.next().err());
        let error = v.error.as_deref().or(stuck.map(|_| "Every question was skipped, so there's nothing to report on.")).unwrap_or("");
        for l in [&p.setup_error, &p.error] {
            l.set_text(error);
            l.set_visible(!error.is_empty());
        }
        let Some(i) = v.interview.as_ref() else {
            if p.stack.visible_child_name().as_deref() != Some("setup") {
                p.stack.set_visible_child_name("setup");
                self.render_practice_past();
            }
            return;
        };
        p.stack.set_visible_child_name("interview");
        // What was typed for another interview doesn't belong here.
        let other = DRAFT.with(|t| std::mem::replace(&mut t.borrow_mut().0, i.id.clone()) != i.id);
        if other {
            p.answer.buffer().set_text("");
        }
        p.title.set_text(&i.title());
        let mut meta = vec![i.started.clone(), if i.setup.style == Style::Coach { "Coaching".into() } else { "Mock interview".to_string() }];
        meta.push(match i.open_turn() {
            Some(n) => format!("Question {} of {}", n + 1, i.setup.questions),
            None if i.finished() => "Finished".into(),
            None => format!("{} of {} questions", i.turns.len(), i.setup.questions),
        });
        p.meta.set_text(&meta.join("  ·  "));
        let idle = v.working.is_none();
        p.finish.set_visible(!i.finished() && i.answered() > 0);
        p.finish.set_sensitive(idle);
        p.copy.set_visible(!i.turns.is_empty());

        // Only when the interview itself changed: a rebuild moves the scroll.
        if before.interview.as_ref() != Some(i) || before.working.is_none() != idle {
            clear(&p.turns);
            if let Some(r) = &i.report {
                p.turns.append(&self.practice_report(i, r));
            }
            for (n, t) in i.turns.iter().enumerate() {
                p.turns.append(&self.practice_turn(i, n, t, idle));
            }
        }

        p.working.set_visible(!idle);
        if let Some(step) = v.working {
            p.working_text.set_text(step.working());
        }
        p.partial.set_text("");
        p.partial.set_visible(false);
        p.retry.set_visible(v.can_retry);
        p.retry.set_label(if v.error.is_some() { "Try again" } else { "Continue" });

        let open = i.open_turn();
        p.answer_box.set_visible(open.is_some());
        p.submit.set_sensitive(idle && !v.recording && !v.hearing);
        p.skip.set_sensitive(idle);
        p.mic.set_sensitive(!v.hearing);
        p.hint.set_visible(i.can_suggest() && open.is_some_and(|n| i.turns[n].suggested.is_empty()));
        p.hint.set_sensitive(idle);
        p.mic.set_label(if v.recording {
            "\u{f04d} Stop recording"
        } else if v.hearing {
            "Writing it down…"
        } else {
            "\u{f130} Speak"
        });
        if v.recording {
            p.mic.add_css_class("danger");
        } else {
            p.mic.remove_css_class("danger");
        }
        let next = i.next();
        p.next.set_visible(idle && !v.can_retry && i.setup.style == Style::Coach && next.is_ok());
        p.next.set_label(if next == Ok(Step::Report) { "See your report" } else { "Next question" });

        // Bring what's new into view: the end while it runs, the report
        // (at the top) once it's there.
        let turns = |v: &PracticeView| v.interview.as_ref().map(|i| (i.id.clone(), i.turns.len(), i.finished()));
        if turns(&before) != turns(&v) || (before.working.is_none() && !idle) {
            let (adj, top) = (p.scroll.vadjustment(), i.finished() && idle);
            glib::timeout_add_local_once(std::time::Duration::from_millis(60), move || adj.set_value(if top { 0.0 } else { adj.upper() - adj.page_size() }));
        }
        if open.is_some() && idle && turns(&before) != turns(&v) {
            p.answer.grab_focus();
        }
    }

    fn practice_report(&self, i: &Interview, r: &practice::Report) -> gtk::Box {
        let card = gtk::Box::new(gtk::Orientation::Vertical, 8);
        card.add_css_class("card");
        let head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let t = label("Your report", &["section-title"]);
        t.set_hexpand(true);
        head.append(&t);
        if let Some(o) = r.overall() {
            head.append(&score_label(o));
        }
        card.append(&head);
        for (c, n) in &r.scores {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
            let name = label(c, &["small"]);
            name.set_width_chars(24);
            let bar = gtk::LevelBar::for_interval(0.0, 5.0);
            bar.set_value(*n as f64);
            bar.set_hexpand(true);
            bar.set_valign(gtk::Align::Center);
            row.append(&name);
            row.append(&bar);
            row.append(&label(&format!("{n}/5"), &["small"]));
            card.append(&row);
        }
        card.append(&markdown_box(&r.text));
        if (i.turns.len() as u32) < i.setup.questions {
            card.append(&label(&format!("Ended after {} of {} questions.", i.turns.len(), i.setup.questions), &["muted", "small"]));
        }
        card
    }

    fn practice_turn(self: &Rc<Self>, i: &Interview, n: usize, t: &Turn, idle: bool) -> gtk::Box {
        let card = gtk::Box::new(gtk::Orientation::Vertical, 6);
        card.add_css_class("card");
        let head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let which = label(&format!("Question {}{}", n + 1, if t.follow_up { ", a follow-up" } else { "" }), &["muted", "small"]);
        which.set_hexpand(true);
        head.append(&which);
        if let Some(s) = t.score {
            head.append(&score_label(s as f64));
        }
        card.append(&head);
        card.append(&markdown_box(&t.question));
        match &t.answer {
            Some(_) if t.skipped => card.append(&label("Skipped", &["muted"])),
            Some(a) => {
                let took = if t.seconds > 0 { format!("Your answer, {}", omarchly_core::transcript::format_clock(t.seconds * 1000)) } else { "Your answer".into() };
                card.append(&label(&took, &["row-title"]));
                card.append(&wrapped(a, &[]));
            }
            None => {}
        }
        if !t.feedback.is_empty() {
            card.append(&label("Feedback", &["row-title"]));
            card.append(&markdown_box(&t.feedback));
        }
        if !t.suggested.is_empty() {
            card.append(&label("Suggested answer", &["row-title"]));
            card.append(&markdown_box(&t.suggested));
        } else if t.answer.is_some() && i.can_suggest() {
            let b = gtk::Button::with_label("Show a suggested answer");
            b.set_halign(gtk::Align::Start);
            b.set_sensitive(idle);
            let d = self.clone();
            b.connect_clicked(move |_| d.practice_send(PracticeCmd::Suggest(n)));
            card.append(&b);
        }
        card
    }

    /// The feedback, answer or report as it's written.
    pub fn on_practice_text(&self, text: &str) {
        let p = &self.practice;
        if p.view.borrow().working.is_some() {
            p.partial.set_text(text);
            p.partial.set_visible(true);
        }
    }

    /// Something you said, added to the answer it was for.
    pub fn on_practice_heard(&self, turn: usize, text: &str) {
        let p = &self.practice;
        if p.view.borrow().interview.as_ref().and_then(Interview::open_turn) != Some(turn) {
            return;
        }
        let b = p.answer.buffer();
        let mut end = b.end_iter();
        let have = text_of(&p.answer);
        let gap = if have.is_empty() || have.ends_with(char::is_whitespace) { "" } else { " " };
        b.insert(&mut end, &format!("{gap}{text}"));
    }

    pub fn on_practice_doc(&self, doc: PracticeDoc, result: Result<String, String>) {
        let p = &self.practice;
        match result {
            Ok(text) => {
                let tv = if doc == PracticeDoc::Resume { &p.resume } else { &p.job };
                tv.buffer().set_text(&text);
                p.setup_error.set_visible(false);
            }
            Err(e) => {
                p.setup_error.set_text(&e);
                p.setup_error.set_visible(true);
                self.toast(&e);
            }
        }
    }
}
