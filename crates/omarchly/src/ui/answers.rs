//! Earlier answers, as on Cluely: scrolling up past the top of the newest
//! answer brings in the ones before it, a few at a time. Until then only the
//! newest is there, so the overlay stays as small as that answer.

use super::{button, label, markdown_box, wrap, Lines, Ui};
use gtk::glib;
use gtk::prelude::*;
use omarchly_core::session::Exchange;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// How many earlier answers are drawn at a time.
const BATCH: usize = 10;

/// What an answer was asked, and who answered.
#[derive(Clone, Default)]
pub struct Asked {
    pub title: String,
    pub question: String,
    pub model: String,
}

impl Asked {
    fn meta(&self) -> String {
        [self.question.replace('\n', " "), self.model.clone()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("  ·  ")
    }
}

struct Turn {
    asked: Asked,
    text: String,
}

/// Where the view was before answers were added above it.
#[derive(Clone, Copy)]
struct Anchor {
    height: f64,
    from_end: f64,
    /// How far up to go from there.
    by: f64,
    since: Instant,
}

pub struct Answers {
    /// "↑ 3 earlier answers", above the oldest one showing.
    more: gtk::Button,
    /// The earlier answers showing, oldest first.
    list: gtk::Box,
    /// The newest answer's question, once earlier ones are above it.
    head: gtk::Box,
    /// Back to the newest answer alone.
    latest: gtk::Button,
    /// Those of the newest answer, hidden while earlier ones show.
    copy: gtk::Button,
    shot: gtk::Box,
    turns: RefCell<Vec<Turn>>,
    now: RefCell<Asked>,
    shown: Cell<usize>,
    anchor: Cell<Option<Anchor>>,
}

impl Answers {
    /// Puts the parts around the newest answer's `body`, into `content`.
    pub fn new(content: &gtk::Box, body: &gtk::Box, copy: &gtk::Button, shot: &gtk::Box) -> Answers {
        let more = button("", "Earlier questions and answers in this session (scroll up)");
        more.set_halign(gtk::Align::Center);
        more.add_css_class("flat");
        more.add_css_class("more");
        more.set_visible(false);
        let list = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let head = gtk::Box::new(gtk::Orientation::Vertical, 0);
        content.append(&more);
        content.append(&list);
        content.append(&head);
        content.append(body);
        let latest = button("↓ Latest", "Back to the newest answer");
        latest.set_visible(false);
        Answers {
            more,
            list,
            head,
            latest,
            copy: copy.clone(),
            shot: shot.clone(),
            turns: RefCell::default(),
            now: RefCell::default(),
            shown: Cell::new(0),
            anchor: Cell::new(None),
        }
    }

    pub fn latest_button(&self) -> &gtk::Button {
        &self.latest
    }
}

fn clear(b: &gtk::Box) {
    while let Some(child) = b.first_child() {
        b.remove(&child);
    }
}

impl Ui {
    pub(super) fn wire_answers(self: &Rc<Self>) {
        let u = self.clone();
        self.answers.more.connect_clicked(move |_| {
            u.earlier(200.0);
        });
        let u = self.clone();
        self.answers.latest.connect_clicked(move |_| u.newest_only());

        // Over the answer; or anywhere on the panel once it's closed.
        for (over, open) in [(self.answer_scroll.upcast_ref::<gtk::Widget>(), true), (self.panel.upcast_ref(), false)] {
            let wheel = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
            wheel.set_propagation_phase(gtk::PropagationPhase::Capture);
            let u = self.clone();
            wheel.connect_scroll(move |c, _, dy| {
                // Menus open over the panel pass their scrolling on to it.
                let ours = c.current_event().and_then(|e| e.surface()) == u.win().surface();
                if dy >= 0.0 || !ours || u.showing.get() != Lines::Last || u.answer_rev.reveals_child() != open {
                    return glib::Propagation::Proceed;
                }
                let by = if c.unit() == gtk::gdk::ScrollUnit::Wheel { -dy * 90.0 } else { -dy };
                if u.scroll_back(by) {
                    glib::Propagation::Stop
                } else {
                    glib::Propagation::Proceed
                }
            });
            over.add_controller(wheel);
        }
    }

    /// Scrolling up where the answer can't scroll further: opens the answer
    /// again if it was closed, or brings in earlier ones. False if there is
    /// nothing to bring in, or the answer itself still scrolls.
    pub(super) fn scroll_back(self: &Rc<Self>, by: f64) -> bool {
        if !self.answer_rev.reveals_child() {
            let any = self.answer_body.first_child().is_some();
            if any {
                self.answer_rev.set_reveal_child(true);
            }
            return any;
        }
        let adj = self.answer_scroll.vadjustment();
        adj.value() <= adj.lower() + 1.0 && self.earlier(by)
    }

    /// Draws the next few earlier answers above the ones showing and goes up
    /// by `by` pixels. False if there are no more.
    fn earlier(self: &Rc<Self>, by: f64) -> bool {
        let a = &self.answers;
        if a.anchor.get().is_some_and(|a| a.since.elapsed() < Duration::from_millis(300)) {
            return true; // the last ones aren't laid out yet
        }
        let from = a.shown.get();
        {
            let turns = a.turns.borrow();
            if from >= turns.len() {
                return false;
            }
            self.stop_gliding();
            let adj = self.answer_scroll.vadjustment();
            a.anchor.set(Some(Anchor { height: adj.upper(), from_end: adj.upper() - adj.value(), by, since: Instant::now() }));
            for turn in turns.iter().rev().skip(from).take(BATCH) {
                let card = gtk::Box::new(gtk::Orientation::Vertical, 6);
                card.add_css_class("turn");
                let text = turn.text.clone();
                card.append(&self.turn_head(&turn.asked, move |_| text.clone()));
                card.append(&markdown_box(&turn.text));
                a.list.prepend(&card);
            }
            a.shown.set((from + BATCH).min(turns.len()));
        }
        self.answer_head();
        self.stay_in_place();
        true
    }

    /// Ends the scrolling GTK carries on after the wheel or touchpad stops,
    /// which would pull the view back to where it was heading.
    fn stop_gliding(&self) {
        self.answer_scroll.set_kinetic_scrolling(false);
        self.answer_scroll.set_kinetic_scrolling(true);
    }

    /// Answers added above push the rest down: stay where the reader was.
    /// Right after they're laid out and before they're drawn, so nothing
    /// jumps. (GTK ignores a scroll made while it lays out.)
    fn stay_in_place(self: &Rc<Self>) {
        let Some(clock) = self.answer_scroll.frame_clock() else { return };
        let handler: Rc<Cell<Option<glib::SignalHandlerId>>> = Rc::default();
        let (u, mine) = (self.clone(), handler.clone());
        handler.set(Some(clock.connect_layout(move |clock| {
            let adj = u.answer_scroll.vadjustment();
            if let Some(a) = u.answers.anchor.get() {
                if adj.upper() <= a.height + 1.0 {
                    return; // not laid out yet
                }
                u.answers.anchor.set(None);
                adj.set_value((adj.upper() - a.from_end - a.by).max(adj.lower()));
            }
            if let Some(id) = mine.take() {
                clock.disconnect(id);
            }
        })));
    }

    /// Only the newest answer again, from its top.
    pub(super) fn newest_only(self: &Rc<Self>) {
        self.answers.anchor.set(None);
        self.answers.shown.set(0);
        clear(&self.answers.list);
        self.stop_gliding();
        self.answer_scroll.vadjustment().set_value(0.0);
        self.answer_head();
    }

    /// The question above an answer in the list, with its own Copy.
    fn turn_head(self: &Rc<Self>, asked: &Asked, text: impl Fn(&Ui) -> String + 'static) -> gtk::Box {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let words = gtk::Box::new(gtk::Orientation::Vertical, 2);
        words.set_hexpand(true);
        let question = if asked.question.is_empty() { &asked.title } else { &asked.question };
        let q = label(question, &["turn-question"]);
        wrap(&q);
        q.set_lines(3);
        q.set_ellipsize(gtk::pango::EllipsizeMode::End);
        q.set_tooltip_text(Some(question));
        words.append(&q);
        if !asked.model.is_empty() {
            let m = label(&asked.model, &["answer-meta"]);
            m.set_ellipsize(gtk::pango::EllipsizeMode::End);
            words.append(&m);
        }
        row.append(&words);
        let copy = button("Copy", "Copy this answer as Markdown");
        copy.set_valign(gtk::Align::Start);
        let u = self.clone();
        copy.connect_clicked(move |b| {
            b.clipboard().set_text(&text(&u));
            u.notify("Answer copied.", false);
        });
        row.append(&copy);
        row
    }

    /// The fixed header: the newest answer's question, or how many answers
    /// there are once earlier ones show (each has its own question then).
    fn answer_head(self: &Rc<Self>) {
        let a = &self.answers;
        let (shown, earlier) = (a.shown.get(), a.turns.borrow().len());
        let back = shown > 0;
        let now = a.now.borrow();
        if back {
            self.answer_title.set_text("Answers");
            self.answer_meta.set_text(&format!("{} in this session", earlier + 1));
        } else {
            self.answer_title.set_text(&now.title);
            self.answer_meta.set_text(&now.meta());
        }
        clear(&a.head);
        if back {
            a.head.append(&self.turn_head(&now, |u| u.state.borrow().answer_text.clone()));
        }
        a.copy.set_visible(!back);
        a.shot.set_visible(!back);
        a.latest.set_visible(back);
        let more = earlier - shown;
        a.more.set_label(&format!("↑ {more} earlier answer{}", if more == 1 { "" } else { "s" }));
        a.more.set_visible(more > 0);
    }

    /// A new question: the answer so far joins the earlier ones.
    pub(super) fn next_answer(self: &Rc<Self>, asked: Asked) {
        let text = std::mem::take(&mut self.state.borrow_mut().answer_text);
        let before = self.answers.now.replace(asked);
        if !text.trim().is_empty() {
            self.answers.turns.borrow_mut().push(Turn { asked: before, text });
        }
        self.newest_only();
    }

    pub(super) fn answered_by(self: &Rc<Self>, model: String) {
        self.answers.now.borrow_mut().model = model;
        self.answer_head();
    }

    pub(super) fn forget_answers(self: &Rc<Self>) {
        self.answers.turns.borrow_mut().clear();
        self.answers.now.take();
        self.newest_only();
    }

    /// A saved session's answers: the last one showing, the rest above it.
    pub(super) fn load_answers(self: &Rc<Self>, mut exchanges: Vec<Exchange>) {
        let asked = |e: &Exchange| Asked { title: e.title.clone(), question: e.question().to_string(), model: String::new() };
        let Some(last) = exchanges.pop() else { return };
        self.answers.turns.replace(exchanges.into_iter().map(|e| Turn { asked: asked(&e), text: e.answer }).collect());
        self.answers.now.replace(asked(&last));
        self.state.borrow_mut().answer_text = last.answer;
        self.render_answer();
        self.newest_only();
        self.answer_rev.set_reveal_child(true);
    }

    /// How many answers there are, and how many are drawn.
    pub(super) fn answer_count(&self, newest: bool) -> (usize, usize) {
        let n = usize::from(newest);
        (self.answers.turns.borrow().len() + n, self.answers.shown.get() + n)
    }
}
