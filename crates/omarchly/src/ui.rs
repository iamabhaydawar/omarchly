//! The GTK4 overlay: a slim bar, a live transcript strip, the streamed
//! answer and a question box (typed or dictated with Superwhisper). Settings,
//! saved sessions and modes live in the dashboard window.

use crate::dashboard::Dashboard;
use crate::drag::{screen_of, Movable};
use crate::engine::{AttachInfo, Detach, EngineCmd, ScreenUse, UiEvent};
use crate::palette::{CommandPalette, Focus, Item};
use crate::{drag, hyprland, layer_shell, paths, pictures};
use gtk::glib;
use gtk::prelude::*;
use omarchly_core::cli::{Command, Direction, Switch};
use omarchly_core::config::{Config, OverlayDuringCapture, ShareAction, SttProvider};
use omarchly_core::markdown::{self, Block};
use omarchly_core::models::Profile;
use omarchly_core::picture::Kind;
use omarchly_core::prompts::{Action, Mode};
use omarchly_core::theme;
use omarchly_core::transcript::{questions as questions_in, format_clock, Speaker, Utterance};
use omarchly_core::tray::TrayState;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime};

mod answers;
use answers::{Answers, Asked};

const TRANSCRIPT_LINES: usize = 3;

// Nerd Font glyphs (the Font Awesome range), which Omarchy's monospace
// fallback always carries.
const ICON_SETTINGS: &str = "\u{f013}";
const ICON_VISIBLE: &str = "\u{f06e}";
const ICON_HIDDEN: &str = "\u{f070}";
const ICON_MORE: &str = "\u{f141}";
const ICON_ATTACH: &str = "\u{f0c6}";
const ICON_SCREENSHOT: &str = "\u{f030}";
const ICON_MIC: &str = "\u{f130}";
const ICON_STOP: &str = "\u{f04d}";
const ICON_ASSIST: &str = "\u{f0d0}";
const ICON_SAY: &str = "\u{f075}";
const ICON_FOLLOWUPS: &str = "\u{f0e6}";
const ICON_RECAP: &str = "\u{f021}";
const ICON_QUESTIONS: &str = "\u{f059}";
const ICON_LIVE: &str = "\u{f0e7}";
const ICON_SEND: &str = "\u{f1d8}";
const ICON_SCREEN: &str = "\u{f108}";
const ICON_NOTES: &str = "\u{f15c}";
const ICON_NEW: &str = "\u{f067}";
const ASK_PLACEHOLDER: &str = "Ask about your screen or conversation, or Ctrl \u{21b5} for Assist";
const ICON_SHOW: &str = "\u{f078}";
const ICON_CLOSE: &str = "\u{f00d}";
const ICON_FILE: &str = "\u{f15b}";
const ICON_DATA: &str = "\u{f1c0}";
const ICON_PAUSE: &str = "\u{f04c}";
const ICON_RESUME: &str = "\u{f04b}";
const ICON_TRANSCRIPT: &str = "\u{f039}";
const ICON_PALETTE: &str = "\u{f002}";

/// What the transcript card shows: the last lines above the answer, or in
/// its place the whole transcript or only the questions asked.
#[derive(Clone, Copy, PartialEq)]
enum Lines {
    Last,
    All,
    Questions,
}

struct State {
    config: Config,
    modes: Vec<Mode>,
    mode: String,
    reasoning: bool,
    menu: Vec<Profile>,
    fast_ref: String,
    reasoning_ref: String,
    attachments: Vec<AttachInfo>,
    listening: bool,
    /// Capture is off but the session goes on.
    paused: bool,
    /// The clock carries on (a paused or resumed session) at the next start.
    keep_clock: bool,
    /// When "Are you still there?" ends the session.
    idle_deadline: Option<Instant>,
    /// The question being answered, to put back in the box if it fails.
    draft: Option<String>,
    answering: bool,
    answer_text: String,
    rendered: Vec<(Block, gtk::Widget)>,
    /// The whole transcript, in time order.
    lines: Vec<Utterance>,
    levels: (f32, f32),
    busy: Option<String>,
    session_start: Instant,
    providers: Vec<omarchly_core::models::ProviderInfo>,
    prev_focus: Option<String>,
    before_capture: Option<(bool, bool, bool, bool)>,
    theme_sig: Vec<(PathBuf, SystemTime)>,
    /// The overlay's top edge and height when last seen, to put the top
    /// back after a resize. Forgotten when the window is hidden.
    geometry: Option<(i32, i32)>,
    last_session: Option<PathBuf>,
}

pub struct Ui {
    app: gtk::Application,
    /// The overlay's window: a normal window, or a layer surface while
    /// undetectable or leaving the keyboard alone (see [`Ui::apply_privacy`]).
    window: RefCell<gtk::ApplicationWindow>,
    /// Whether it is a layer surface.
    layer: Cell<bool>,
    /// Whether it is undetectable; always a layer surface then.
    private: Cell<bool>,
    /// With "Avoid stealing focus": the overlay has the keyboard for now, and
    /// when a key was last pressed in it.
    holds_keys: Cell<bool>,
    keys_used: Cell<Instant>,
    pointer: gtk::EventControllerMotion,
    /// Where a layer-surface overlay was moved from top-centre.
    private_offset: Cell<(i32, i32)>,
    /// The monitor it was moved to, until it is hidden.
    private_screen: RefCell<Option<gtk::gdk::Monitor>>,
    cmd: async_channel::Sender<EngineCmd>,
    /// What the tray icon should say, or None for no icon.
    tray: tokio::sync::watch::Sender<Option<TrayState>>,
    _hold: gio::ApplicationHoldGuard,
    css: gtk::CssProvider,
    mark: gtk::DrawingArea,
    /// The mark's frame and fill colors, from the theme.
    mark_colors: Rc<Cell<(gtk::gdk::RGBA, gtk::gdk::RGBA)>>,
    /// Omarchy's shell tokens, for the dashboard's stylesheet.
    shell: RefCell<theme::Shell>,
    panel: gtk::Box,

    status: gtk::Label,
    /// The pill's session button: stop during a session, start otherwise.
    listen_btn: gtk::Button,
    /// The pill's Hide / Show button, and whether the panel is folded away
    /// with only the pill left.
    pill_hide_btn: gtk::Button,
    panel_hidden: Cell<bool>,
    detect_btn: gtk::Button,
    /// Finished meeting briefs, for a dashboard opened later.
    briefs: RefCell<std::collections::HashMap<String, String>>,
    /// The pill and panel: "undetectable" draws their lining.
    outer: gtk::Box,
    stealth_badge: gtk::Label,
    /// Whether the capture plugin is loaded (asked once, then on each toggle).
    capture_plugin: Cell<Option<bool>>,
    /// Smart: the reasoning model (on) or the fast one (off), as on Cluely.
    smart_btn: gtk::Button,
    /// Live answers on or off.
    live_btn: gtk::Button,
    /// The answer style (personality) menu, and the styles it lists.
    style_dd: gtk::DropDown,
    suppress_style: Cell<bool>,
    personalities: RefCell<Vec<omarchly_core::config::Personality>>,
    /// "⋯": shows the tools row (model, mode, files, screen, notes, settings).
    tools_btn: gtk::Button,
    tools_open: Cell<bool>,
    models: Rc<crate::model_picker::ModelPicker>,
    mode_dd: gtk::DropDown,
    chips: gtk::FlowBox,
    chips_rev: gtk::Revealer,
    notice: gtk::Label,
    notice_rev: gtk::Revealer,
    notice_gen: Rc<Cell<u64>>,
    /// An error that came while the overlay was hidden, for when it's shown.
    unseen_error: RefCell<Option<String>>,

    transcript_rev: gtk::Revealer,
    transcript_box: gtk::Box,
    transcript_scroll: gtk::ScrolledWindow,
    /// Title and Copy, above the whole transcript.
    transcript_head: gtk::Box,
    transcript_title: gtk::Label,
    transcript_btn: gtk::Button,
    /// Which lines show, and whether an answer was open when more than
    /// the last ones took over.
    showing: Cell<Lines>,
    answer_behind: Cell<bool>,
    pause_btn: gtk::Button,
    /// "Are you still there?"
    idle_rev: gtk::Revealer,
    idle_text: gtk::Label,
    palette: Rc<CommandPalette>,

    answer_rev: gtk::Revealer,
    answer_title: gtk::Label,
    answer_meta: gtk::Label,
    /// The newest answer. The ones before it are in `answers`.
    answer_body: gtk::Box,
    answers: Answers,
    /// "Viewed screen": the screenshot the answer looked at, small, and
    /// large under it once clicked. Kept in memory only.
    shot_btn: gtk::Button,
    shot_thumb: gtk::Picture,
    shot_rev: gtk::Revealer,
    shot_large: gtk::Picture,
    answer_scroll: gtk::ScrolledWindow,
    stop_btn: gtk::Button,
    render_pending: Cell<bool>,
    keep_top_pending: Cell<bool>,

    ask_rev: gtk::Revealer,
    ask_entry: gtk::Entry,
    ask_screen: gtk::ToggleButton,
    voice_btn: gtk::Button,
    voice_active: Cell<bool>,
    voice_waiting: Cell<u64>,
    voice_last_change: Cell<Instant>,

    models_row: gtk::Box,
    /// Hidden with "hide everything" off: only the bar shows.
    collapsed: Cell<bool>,
    /// The mouse goes through the overlay ([privacy] click_through).
    click_through: Cell<bool>,
    /// Whole-screen captures running now, and the one being waited on.
    screen_captures: Cell<u32>,
    capture_gen: Cell<u32>,
    /// What a whole-screen share changed, to put back when it ends.
    share_restore: RefCell<Option<ShareRestore>>,
    dashboard: RefCell<Option<Rc<Dashboard>>>,
    /// The last engine events the dashboard needs when it's first opened.
    credentials: RefCell<String>,
    meetings: RefCell<Option<UiEvent>>,

    suppress_mode: Cell<bool>,
    state: RefCell<State>,
}

fn label(text: &str, classes: &[&str]) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.set_xalign(0.0);
    for c in classes {
        l.add_css_class(c);
    }
    l
}

/// Wraps a label to whatever width the panel has. A tiny natural width keeps
/// long text from stretching the window (it is sized to its content).
fn wrap(l: &gtk::Label) {
    l.set_wrap(true);
    l.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    l.set_max_width_chars(1);
    l.set_hexpand(true);
}

fn button(text: &str, tooltip: &str) -> gtk::Button {
    let b = gtk::Button::with_label(text);
    b.set_tooltip_text(Some(tooltip));
    b.set_focus_on_click(false);
    b.set_valign(gtk::Align::Center);
    b
}

/// Omarchy's cards have no arrows. A DropDown builds its own popover, so
/// find it among the widget's children.
fn strip_popover_arrows(w: &gtk::Widget) {
    let mut child = w.first_child();
    while let Some(c) = child {
        if let Some(p) = c.downcast_ref::<gtk::Popover>() {
            p.set_has_arrow(false);
        }
        strip_popover_arrows(&c);
        child = c.next_sibling();
    }
}

/// Omarchly's mark, as in `packaging/omarchly.svg` without the tile: the
/// overlay's frame with its corner cut for a block cursor, and three bars
/// of voice inside. Drawn here so it takes the theme's colors.
pub(crate) fn draw_mark(cr: &gtk::cairo::Context, w: i32, h: i32, (frame, fill): (gtk::gdk::RGBA, gtk::gdk::RGBA)) {
    let size = w.min(h) as f64;
    let u = size / 72.0;
    cr.translate((w as f64 - size) / 2.0, (h as f64 - size) / 2.0);
    cr.scale(u, u);
    let set = |c: gtk::gdk::RGBA| cr.set_source_rgba(c.red() as f64, c.green() as f64, c.blue() as f64, c.alpha() as f64);
    set(frame);
    cr.move_to(0.0, 0.0);
    for (dx, dy) in [(72.0, 0.0), (0.0, 48.0), (-10.0, 0.0), (0.0, -38.0), (-52.0, 0.0), (0.0, 52.0), (38.0, 0.0), (0.0, 10.0), (-48.0, 0.0)] {
        cr.rel_line_to(dx, dy);
    }
    cr.close_path();
    let _ = cr.fill();
    set(fill);
    for (x, y, bw, bh) in [(54.0, 54.0, 18.0, 18.0), (18.0, 27.0, 8.0, 14.0), (30.0, 19.0, 8.0, 30.0), (42.0, 24.0, 8.0, 20.0)] {
        cr.rectangle(x, y, bw, bh);
    }
    let _ = cr.fill();
}

/// One transcript line; the whole transcript also shows when it was said.
fn line_widget(u: &Utterance, clock: bool) -> gtk::Label {
    let l = gtk::Label::new(None);
    l.set_xalign(0.0);
    wrap(&l);
    let at = if clock { format!("{}  ", format_clock(u.start_ms)) } else { String::new() };
    l.set_markup(&format!("{at}<b>{}</b>  {}", u.speaker.label(), markdown::escape(&u.text)));
    if u.speaker == Speaker::Them {
        l.add_css_class("them");
    }
    l
}

/// A question with its time; who asked is in the list's title.
fn question_widget(u: &Utterance) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let at = label(&format_clock(u.start_ms), &[]);
    at.set_valign(gtk::Align::Start);
    row.append(&at);
    let q = label(&u.text, &["them", "question"]);
    wrap(&q);
    row.append(&q);
    row
}

fn level_bar(rms: f32) -> char {
    const BARS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    let idx = ((rms.max(1.0).log10() - 1.8) / 0.3).clamp(0.0, 7.0) as usize;
    BARS[idx]
}

/// Rendered Markdown (headings, lists, code, tables) in a box.
pub fn markdown_box(text: &str) -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 6);
    for block in markdown::to_blocks(text) {
        b.append(&block_widget(&block));
    }
    b
}

pub fn open_path(path: &std::path::Path) {
    let _ = std::process::Command::new("xdg-open").arg(path).spawn().map(|mut c| {
        std::thread::spawn(move || {
            let _ = c.wait();
        })
    });
}

fn run_shell(cmd: &str) -> Result<(), String> {
    if cmd.trim().is_empty() {
        return Err("no voice command configured in [voice]".into());
    }
    let mut child = std::process::Command::new("sh").arg("-c").arg(cmd).spawn().map_err(|e| e.to_string())?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

type PaletteRun = Box<dyn Fn(&Rc<Ui>)>;

/// What a whole-screen share changed in undetectable mode.
struct ShareRestore {
    /// The overlay was open (not just its bar).
    overlay_open: bool,
    overlay_shown: bool,
    /// The dashboard's page, if it was open.
    dashboard: Option<String>,
}

/// Shortcuts the overlay takes before the widget with the keyboard.
#[derive(Debug, PartialEq)]
enum FirstKey {
    Move(i32, i32),
    Hide,
}

/// Ctrl alone: with Shift, the arrows select text or scroll the answer, and
/// backslash starts or stops the session.
fn first_key(key: gtk::gdk::Key, mods: gtk::gdk::ModifierType) -> Option<FirstKey> {
    use gtk::gdk::{Key, ModifierType};
    let held = mods & (ModifierType::CONTROL_MASK | ModifierType::SHIFT_MASK | ModifierType::ALT_MASK | ModifierType::SUPER_MASK);
    if held != ModifierType::CONTROL_MASK {
        return None;
    }
    Some(match key {
        Key::Up | Key::KP_Up => FirstKey::Move(0, -40),
        Key::Down | Key::KP_Down => FirstKey::Move(0, 40),
        Key::Left | Key::KP_Left => FirstKey::Move(-40, 0),
        Key::Right | Key::KP_Right => FirstKey::Move(40, 0),
        Key::backslash => FirstKey::Hide,
        _ => return None,
    })
}

/// How long an overlay that avoids stealing focus keeps the keyboard with no
/// key pressed and the mouse elsewhere.
const KEYS_IDLE: Duration = Duration::from_secs(8);

/// The overlay's window. With `layer`, a namespace and when to take the
/// keyboard, it is a layer surface over everything, placed on map by
/// `place_private`.
fn overlay_window(app: &gtk::Application, width: i32, layer: Option<(&str, layer_shell::Keyboard)>) -> gtk::ApplicationWindow {
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title(omarchly_core::WINDOW_TITLE)
        .decorated(false)
        .resizable(false)
        .default_width(width)
        .css_classes(["omarchly-window"])
        .build();
    if let Some((namespace, keyboard)) = layer {
        layer_shell::init(&window, namespace, layer_shell::Layer::Overlay, keyboard);
        layer_shell::set_anchor(&window, layer_shell::Edge::Top, true);
    }
    window
}

impl Ui {
    pub fn new(app: &gtk::Application, cmd: async_channel::Sender<EngineCmd>, tray: tokio::sync::watch::Sender<Option<TrayState>>) -> Rc<Ui> {
        let config = Config::default();
        let private = config.privacy.hide_from_screen_share && layer_shell::supported();
        let window = overlay_window(app, config.ui.width, private.then_some((layer_shell::PRIVATE_NAMESPACE, layer_shell::Keyboard::OnDemand)));

        // The pill above the panel, as on Cluely: the logo opens the
        // dashboard, Hide folds the panel away (the pill stays), and the
        // session button stops a session (or starts one).
        let outer = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let pill = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        pill.add_css_class("omarchly-pill");
        pill.set_halign(gtk::Align::Center);
        let mark_colors = Rc::new(Cell::new((gtk::gdk::RGBA::WHITE, gtk::gdk::RGBA::WHITE)));
        let mark = gtk::DrawingArea::new();
        mark.add_css_class("mark");
        let colors = mark_colors.clone();
        mark.set_draw_func(move |_, cr, w, h| draw_mark(cr, w, h, colors.get()));
        let logo_btn = gtk::Button::builder().child(&mark).tooltip_text("Open the dashboard (SUPER+ALT+D). Drag to move Omarchly.").focus_on_click(false).valign(gtk::Align::Center).build();
        logo_btn.add_css_class("logo");
        let pill_hide_btn = button(&format!("{ICON_CLOSE}  Hide"), "Fold the panel away; the bar stays (SUPER+ALT+\\ hides both)");
        let listen_btn = button(ICON_MIC, "Start a session: transcribe the mic and the call (SUPER+ALT+M)");
        listen_btn.add_css_class("session");
        listen_btn.update_property(&[gtk::accessible::Property::Label("Start session")]);
        // The session clock and levels, or what Omarchly is doing.
        let status = label("ready", &["status", "pill-status"]);
        status.set_ellipsize(gtk::pango::EllipsizeMode::End);
        status.set_max_width_chars(34);
        status.set_valign(gtk::Align::Center);
        let palette_btn = button(ICON_PALETTE, "Search for a command (Ctrl+K)");
        palette_btn.update_property(&[gtk::accessible::Property::Label("Command palette")]);
        let pause_btn = button(ICON_PAUSE, "");
        pause_btn.set_visible(false);
        let transcript_btn = button(ICON_TRANSCRIPT, "Show the whole transcript (Ctrl+T)");
        transcript_btn.update_property(&[gtk::accessible::Property::Label("Whole transcript")]);
        transcript_btn.set_visible(false);
        for b in [&palette_btn, &pause_btn, &transcript_btn] {
            b.add_css_class("pill-icon");
        }
        pill.append(&logo_btn);
        pill.append(&pill_hide_btn);
        pill.append(&palette_btn);
        pill.append(&listen_btn);
        pill.append(&pause_btn);
        pill.append(&transcript_btn);
        // "Undetectable", shown only in undetectable mode, as on Cluely.
        let stealth_badge = label(&format!("{ICON_HIDDEN}  Undetectable"), &["stealth-badge"]);
        stealth_badge.set_valign(gtk::Align::Center);
        stealth_badge.set_visible(false);
        pill.append(&stealth_badge);
        pill.append(&status);
        outer.append(&pill);

        let panel = gtk::Box::new(gtk::Orientation::Vertical, 0);
        panel.add_css_class("omarchly-panel");
        panel.set_size_request(config.ui.width, -1);
        outer.append(&panel);
        window.set_child(Some(&outer));

        // --- the command palette, closed until Ctrl+K ---
        let palette = CommandPalette::new();
        panel.append(&palette.rev);

        // --- "Are you still there?", before an idle session ends ---
        let idle_card = gtk::Box::new(gtk::Orientation::Vertical, 6);
        idle_card.add_css_class("idle");
        idle_card.append(&label("Are you still there?", &["idle-title"]));
        let idle_text = label("", &[]);
        wrap(&idle_text);
        idle_card.append(&idle_text);
        let idle_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let idle_keep = button("Keep going", "Keep this session running");
        idle_keep.add_css_class("active");
        let idle_end = button("End session", "End and save this session now");
        idle_row.append(&idle_keep);
        idle_row.append(&idle_end);
        idle_card.append(&idle_row);
        let idle_rev = gtk::Revealer::builder().transition_type(gtk::RevealerTransitionType::SlideDown).transition_duration(120).child(&idle_card).build();
        panel.append(&idle_rev);

        // --- quick actions, as on Cluely ---
        let bar = gtk::Box::new(gtk::Orientation::Horizontal, 2);
        bar.add_css_class("bar");
        bar.add_css_class("actions");
        let action_btn = |icon: &str, text: &str, tip: &str| {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            row.append(&label(icon, &["action-icon"]));
            row.append(&gtk::Label::new(Some(text)));
            let b = gtk::Button::builder().child(&row).tooltip_text(tip).focus_on_click(false).valign(gtk::Align::Center).build();
            b.add_css_class("action");
            b.update_property(&[gtk::accessible::Property::Label(text)]);
            b
        };
        let assist_btn = action_btn(ICON_ASSIST, "Assist", "Help now with the screen and the conversation (Ctrl+Enter, SUPER+ALT+A)");
        let say_btn = action_btn(ICON_SAY, "What should I say?", "A line to say next");
        let followups_btn = action_btn(ICON_FOLLOWUPS, "Follow-up questions", "Questions worth asking next");
        let recap_btn = action_btn(ICON_RECAP, "Recap", "Recap the conversation so far");
        for (i, b) in [&assist_btn, &say_btn, &followups_btn, &recap_btn].into_iter().enumerate() {
            if i > 0 {
                bar.append(&label("\u{b7}", &["action-sep"]));
            }
            bar.append(b);
        }
        // Apart from the others: it looks back instead of asking the AI.
        let questions_btn = action_btn(ICON_QUESTIONS, "Questions", "What the others have asked so far");
        questions_btn.set_margin_start(18);
        bar.append(&questions_btn);
        panel.append(&bar);

        // --- tools row, behind "⋯": the model, mode, files, screen, notes ---
        let models_row = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        models_row.add_css_class("models");
        // Our own picker: GTK's dropdown search only matched raw label text.
        let models = crate::model_picker::ModelPicker::new(22);
        models.set_tooltip("Model for Smart or regular answers. Click and type to search by name, provider, id or \u{201c}local\u{201d}. Add keys in Settings to see more providers.");
        models.button.set_focus_on_click(false);
        let mode_dd = gtk::DropDown::from_strings(&["Meeting"]);
        mode_dd.set_tooltip_text(Some("Mode: what Omarchly focuses on"));
        mode_dd.set_focus_on_click(false);
        mode_dd.set_valign(gtk::Align::Center);
        let attach_btn = button(ICON_ATTACH, "Attach files: CSV, Excel, PDF, Word, JSON, SQL, code (or drop them here)");
        attach_btn.add_css_class("icon");
        let screen_btn = button(ICON_SCREEN, "Explain or solve what's on screen. Right-click: pick a region (SUPER+ALT+R)");
        screen_btn.add_css_class("icon");
        let notes_btn = button(ICON_NOTES, "Meeting notes");
        notes_btn.add_css_class("icon");
        let clear_btn = button(ICON_NEW, "New session (Ctrl+R)");
        clear_btn.add_css_class("icon");
        let settings_btn = button(ICON_SETTINGS, "Settings");
        settings_btn.add_css_class("icon");
        models_row.append(&models.button);
        models_row.append(&mode_dd);
        for b in [&attach_btn, &screen_btn, &notes_btn, &clear_btn, &settings_btn] {
            models_row.append(b);
        }
        strip_popover_arrows(mode_dd.upcast_ref());
        models_row.set_visible(false);

        // --- attached files ---
        let chips = gtk::FlowBox::builder().selection_mode(gtk::SelectionMode::None).max_children_per_line(3).column_spacing(4).row_spacing(4).homogeneous(false).build();
        chips.add_css_class("chips");
        let chips_rev = gtk::Revealer::builder().transition_type(gtk::RevealerTransitionType::SlideDown).transition_duration(120).child(&chips).build();

        // --- notices ---
        let notice = label("", &["notice"]);
        wrap(&notice);
        let notice_rev = gtk::Revealer::builder().transition_type(gtk::RevealerTransitionType::SlideDown).transition_duration(120).child(&notice).build();
        panel.append(&notice_rev);

        // --- transcript strip ---
        let transcript_box = gtk::Box::new(gtk::Orientation::Vertical, 1);
        // The last lines, or (Ctrl+T) the whole transcript, scrolling.
        let transcript_card = gtk::Box::new(gtk::Orientation::Vertical, 6);
        transcript_card.add_css_class("transcript");
        let transcript_head = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        transcript_head.set_visible(false);
        let transcript_title = label("", &["answer-title"]);
        transcript_title.set_hexpand(true);
        let transcript_copy = button("Copy", "Copy these lines");
        let transcript_close = button("✕", "Back to the last lines (Ctrl+T)");
        transcript_close.add_css_class("icon");
        transcript_head.append(&transcript_title);
        transcript_head.append(&transcript_copy);
        transcript_head.append(&transcript_close);
        let transcript_scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .child(&transcript_box)
            .build();
        transcript_card.append(&transcript_head);
        transcript_card.append(&transcript_scroll);
        let transcript_rev = gtk::Revealer::builder().transition_type(gtk::RevealerTransitionType::SlideDown).transition_duration(120).child(&transcript_card).build();
        panel.append(&transcript_rev);

        // --- answer ---
        let answer_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
        answer_box.add_css_class("answer");
        let header = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        header.add_css_class("answer-header");
        let answer_title = label("", &["answer-title"]);
        let answer_meta = label("", &["answer-meta"]);
        answer_meta.set_hexpand(true);
        answer_meta.set_ellipsize(gtk::pango::EllipsizeMode::End);
        let stop_btn = button("Stop", "Stop this answer");
        stop_btn.set_visible(false);
        let copy_btn = button("Copy", "Copy the answer as Markdown");
        let close_btn = button("✕", "Close the answer");
        close_btn.add_css_class("icon");
        header.append(&answer_title);
        header.append(&answer_meta);
        header.append(&stop_btn);
        let answer_body = gtk::Box::new(gtk::Orientation::Vertical, 6);
        let answer_list = gtk::Box::new(gtk::Orientation::Vertical, 6);
        let answer_scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .max_content_height(config.ui.max_answer_height)
            .child(&answer_list)
            .build();
        let shot_thumb = gtk::Picture::new();
        let shot_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        shot_row.append(&shot_thumb);
        shot_row.append(&label("Viewed screen", &[]));
        let shot_btn = gtk::Button::builder().child(&shot_row).halign(gtk::Align::Start).visible(false).build();
        shot_btn.add_css_class("flat");
        shot_btn.set_tooltip_text(Some("The screenshot sent with this question. Click to see it larger."));
        let shot_large = gtk::Picture::new();
        shot_large.set_halign(gtk::Align::Start);
        shot_large.set_alternative_text(Some("The screenshot sent with this question"));
        let shot_rev = gtk::Revealer::builder().transition_type(gtk::RevealerTransitionType::SlideDown).transition_duration(120).child(&shot_large).build();
        let shot_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
        shot_box.add_css_class("shot");
        shot_box.append(&shot_btn);
        shot_box.append(&shot_rev);
        let answers = Answers::new(&answer_list, &answer_body, &copy_btn, &shot_box);
        header.append(answers.latest_button());
        header.append(&copy_btn);
        header.append(&close_btn);
        answer_box.append(&header);
        answer_box.append(&shot_box);
        answer_box.append(&answer_scroll);
        let answer_rev = gtk::Revealer::builder().transition_type(gtk::RevealerTransitionType::SlideDown).transition_duration(120).child(&answer_box).build();
        panel.append(&answer_rev);

        // --- the question box, as on Cluely: always there, with Smart, the
        // answer style and "⋯" under it ---
        let ask_card = gtk::Box::new(gtk::Orientation::Vertical, 6);
        ask_card.add_css_class("ask");
        let ask_entry = gtk::Entry::builder().placeholder_text(ASK_PLACEHOLDER).hexpand(true).build();
        ask_entry.add_css_class("ask-entry");
        ask_card.append(&ask_entry);
        let ask_bottom = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        let smart_btn = button("Smart", "");
        smart_btn.add_css_class("smart");
        let live_btn = button(&format!("{ICON_LIVE}  Live"), "");
        live_btn.add_css_class("smart");
        live_btn.update_property(&[gtk::accessible::Property::Label("Live answers")]);
        let style_dd = gtk::DropDown::from_strings(&["Default"]);
        style_dd.set_tooltip_text(Some("Answer style: how answers sound, in any mode (your own in Settings > Profile)"));
        style_dd.set_focus_on_click(false);
        style_dd.set_valign(gtk::Align::Center);
        style_dd.add_css_class("style");
        strip_popover_arrows(style_dd.upcast_ref());
        let tools_btn = button(ICON_MORE, "Model, mode, files, screen, notes, new session, settings");
        tools_btn.add_css_class("icon");
        let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        spacer.set_hexpand(true);
        let detect_btn = button(ICON_VISIBLE, "");
        detect_btn.add_css_class("icon");
        let ask_screen = gtk::ToggleButton::builder().label(ICON_SCREENSHOT).tooltip_text("Include a screenshot with your question").focus_on_click(false).build();
        ask_screen.add_css_class("icon");
        let voice_btn = button(ICON_MIC, "Dictate with Superwhisper (SUPER+ALT+V)");
        voice_btn.add_css_class("icon");
        let send_btn = button(ICON_SEND, "Send (Enter)");
        send_btn.add_css_class("send");
        send_btn.update_property(&[gtk::accessible::Property::Label("Send")]);
        for w in [smart_btn.upcast_ref::<gtk::Widget>(), live_btn.upcast_ref(), style_dd.upcast_ref(), tools_btn.upcast_ref(), spacer.upcast_ref(), detect_btn.upcast_ref(), ask_screen.upcast_ref(), voice_btn.upcast_ref(), send_btn.upcast_ref()] {
            ask_bottom.append(w);
        }
        ask_card.append(&ask_bottom);
        let ask_rev = gtk::Revealer::builder().transition_type(gtk::RevealerTransitionType::SlideDown).transition_duration(120).reveal_child(true).child(&ask_card).build();
        panel.append(&chips_rev);
        panel.append(&models_row);
        panel.append(&ask_rev);

        let css = gtk::CssProvider::new();
        if let Some(display) = gtk::gdk::Display::default() {
            gtk::style_context_add_provider_for_display(&display, &css, gtk::STYLE_PROVIDER_PRIORITY_USER);
        }

        let ui = Rc::new(Ui {
            app: app.clone(),
            _hold: app.hold(),
            window: RefCell::new(window),
            layer: Cell::new(private),
            private: Cell::new(private),
            holds_keys: Cell::new(false),
            keys_used: Cell::new(Instant::now()),
            pointer: gtk::EventControllerMotion::new(),
            private_offset: Cell::new((0, 0)),
            private_screen: RefCell::new(None),
            cmd,
            tray,
            css,
            mark,
            mark_colors,
            shell: RefCell::new(theme::Shell::default()),
            panel: panel.clone(),
            status,
            listen_btn,
            pill_hide_btn,
            panel_hidden: Cell::new(false),
            detect_btn,
            briefs: RefCell::new(Default::default()),
            outer: outer.clone(),
            stealth_badge,
            capture_plugin: Cell::new(None),
            smart_btn,
            live_btn,
            style_dd,
            suppress_style: Cell::new(false),
            personalities: RefCell::new(omarchly_core::prompts::builtin_personalities()),
            tools_btn,
            tools_open: Cell::new(false),
            models,
            mode_dd,
            chips,
            chips_rev,
            notice,
            notice_rev,
            notice_gen: Rc::new(Cell::new(0)),
            unseen_error: RefCell::new(None),
            transcript_rev,
            transcript_box,
            transcript_scroll,
            transcript_head,
            transcript_title,
            transcript_btn,
            showing: Cell::new(Lines::Last),
            answer_behind: Cell::new(false),
            pause_btn,
            idle_rev,
            idle_text,
            palette,
            answer_rev,
            answer_title,
            answer_meta,
            answer_body,
            answers,
            shot_btn,
            shot_thumb,
            shot_rev,
            shot_large,
            answer_scroll,
            stop_btn,
            render_pending: Cell::new(false),
            keep_top_pending: Cell::new(false),
            click_through: Cell::new(false),
            screen_captures: Cell::new(0),
            capture_gen: Cell::new(0),
            share_restore: RefCell::new(None),
            ask_rev,
            ask_entry,
            ask_screen,
            voice_btn,
            voice_active: Cell::new(false),
            voice_waiting: Cell::new(0),
            voice_last_change: Cell::new(Instant::now()),
            models_row: models_row.clone(),
            collapsed: Cell::new(false),
            dashboard: RefCell::new(None),
            credentials: RefCell::new(String::new()),
            meetings: RefCell::new(None),
            suppress_mode: Cell::new(false),
            state: RefCell::new(State {
                config,
                modes: Vec::new(),
                mode: "meeting".into(),
                reasoning: false,
                menu: Vec::new(),
                fast_ref: String::new(),
                reasoning_ref: String::new(),
                attachments: Vec::new(),
                listening: false,
                paused: false,
                keep_clock: false,
                idle_deadline: None,
                draft: None,
                answering: false,
                answer_text: String::new(),
                rendered: Vec::new(),
                lines: Vec::new(),
                levels: (0.0, 0.0),
                busy: None,
                session_start: Instant::now(),
                providers: Vec::new(),
                prev_focus: None,
                before_capture: None,
                theme_sig: Vec::new(),
                geometry: None,
                last_session: None,
            }),
        });

        // --- signals ---
        let u = ui.clone();
        ui.listen_btn.connect_clicked(move |_| u.send(EngineCmd::Listen(Switch::Toggle)));
        let u = ui.clone();
        ui.pause_btn.connect_clicked(move |_| u.send(EngineCmd::Pause(Switch::Toggle)));
        let u = ui.clone();
        ui.transcript_btn.connect_clicked(move |_| u.show_lines(u.other(Lines::All)));
        let u = ui.clone();
        questions_btn.connect_clicked(move |_| u.show_lines(u.other(Lines::Questions)));
        let u = ui.clone();
        transcript_close.connect_clicked(move |_| u.show_lines(Lines::Last));
        let u = ui.clone();
        transcript_copy.connect_clicked(move |b| {
            let questions = u.showing.get() == Lines::Questions;
            let lines = if questions { questions_in(&u.state.borrow().lines) } else { u.state.borrow().lines.clone() };
            let text = lines.iter().map(|l| format!("[{}] {}: {}", format_clock(l.start_ms), l.speaker.label(), l.text)).collect::<Vec<_>>().join("\n");
            b.clipboard().set_text(&text);
            u.notify(if questions { "Questions copied." } else { "Transcript copied." }, false);
        });
        let u = ui.clone();
        idle_keep.connect_clicked(move |_| u.send(EngineCmd::KeepAlive));
        let u = ui.clone();
        idle_end.connect_clicked(move |_| u.send(EngineCmd::Listen(Switch::Off)));
        let u = ui.clone();
        palette_btn.connect_clicked(move |_| u.toggle_palette());
        let u = ui.clone();
        ui.palette.connect_pick(Rc::new(move |item: Item| {
            u.close_palette(item.focus);
            (item.run)();
        }));
        let u = ui.clone();
        ui.palette.connect_ask(Rc::new(move |text: &str| u.palette_asks(text)));
        let u = ui.clone();
        assist_btn.connect_clicked(move |_| u.act(Action::Assist, ScreenUse::Auto));
        let u = ui.clone();
        say_btn.connect_clicked(move |_| u.act(Action::Say, ScreenUse::Auto));
        let u = ui.clone();
        screen_btn.connect_clicked(move |_| u.act(Action::Screen(None), ScreenUse::Monitor));
        let right = gtk::GestureClick::builder().button(3).build();
        let u = ui.clone();
        right.connect_pressed(move |_, _, _, _| u.act(Action::Screen(None), ScreenUse::Region));
        screen_btn.add_controller(right);
        for (b, action) in [(&followups_btn, Action::FollowUps), (&recap_btn, Action::Recap), (&notes_btn, Action::Notes)] {
            let u = ui.clone();
            b.connect_clicked(move |_| u.act(action.clone(), ScreenUse::No));
        }
        let u = ui.clone();
        clear_btn.connect_clicked(move |_| u.send(EngineCmd::Clear));
        let u = ui.clone();
        ui.smart_btn.connect_clicked(move |_| u.send(EngineCmd::SetReasoning(Switch::Toggle)));
        let u = ui.clone();
        ui.live_btn.connect_clicked(move |_| u.set_live(Switch::Toggle));
        let u = ui.clone();
        ui.tools_btn.connect_clicked(move |_| {
            u.tools_open.set(!u.tools_open.get());
            u.sync_tools();
        });
        let u = ui.clone();
        ui.style_dd.connect_selected_notify(move |dd| {
            if u.suppress_style.get() {
                return;
            }
            let picked = u.personalities.borrow().get(dd.selected() as usize).cloned();
            if let Some(p) = picked {
                u.set_personality(&p);
            }
        });
        // Clicking into the question box takes the keyboard, like the Ask key.
        let click = gtk::GestureClick::new();
        click.set_propagation_phase(gtk::PropagationPhase::Capture);
        let u = ui.clone();
        click.connect_pressed(move |_, _, _, _| {
            if !u.ask_entry.has_focus() || (u.leaves_keys() && !u.holds_keys.get()) {
                u.open_ask();
            }
        });
        ui.ask_entry.add_controller(click);
        // Ctrl+Enter in the question box is Assist, as the placeholder says
        // (the box would otherwise take it as Enter and send the text).
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let u = ui.clone();
        keys.connect_key_pressed(move |_, key, _, mods| {
            let enter = matches!(key, gtk::gdk::Key::Return | gtk::gdk::Key::KP_Enter);
            if enter && mods.contains(gtk::gdk::ModifierType::CONTROL_MASK) {
                u.act(Action::Assist, ScreenUse::Auto);
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        ui.ask_entry.add_controller(keys);
        let u = ui.clone();
        ui.models.connect_pick(move |p| u.send(EngineCmd::SetModel(p.reference.clone())));
        // Its search needs the keyboard, which a click doesn't bring then.
        let u = ui.clone();
        ui.models.connect_open(move |open| {
            if !u.leaves_keys() {
                return;
            }
            if open {
                u.take_focus();
            } else if !u.palette.is_open() {
                u.return_focus();
            }
        });
        let u = ui.clone();
        ui.models.connect_setup(move |_| u.open_dashboard(Some("models")));
        let u = ui.clone();
        attach_btn.connect_clicked(move |_| u.pick_files());

        let u = ui.clone();
        ui.detect_btn.connect_clicked(move |_| u.set_detectable(Switch::Toggle));
        let u = ui.clone();
        settings_btn.connect_clicked(move |_| u.open_dashboard(Some("settings")));
        let u = ui.clone();
        logo_btn.connect_clicked(move |_| u.open_dashboard(None));
        drag::wire(&ui, &pill, true);
        let u = ui.clone();
        ui.pill_hide_btn.connect_clicked(move |_| {
            let hide = !u.panel_hidden.get();
            if hide && u.voice_active.get() {
                u.voice(Switch::Off);
            }
            u.set_panel_hidden(hide);
        });
        let u = ui.clone();
        ui.mode_dd.connect_selected_notify(move |dd| {
            if u.suppress_mode.get() {
                return;
            }
            let name = u.state.borrow().modes.get(dd.selected() as usize).map(|m| m.name.clone());
            if let Some(name) = name {
                u.send(EngineCmd::SetMode(name));
            }
        });

        let u = ui.clone();
        ui.stop_btn.connect_clicked(move |_| u.send(EngineCmd::StopAnswer));
        let u = ui.clone();
        copy_btn.connect_clicked(move |b| {
            let text = u.state.borrow().answer_text.clone();
            b.clipboard().set_text(&text);
            u.notify("Answer copied.", false);
        });
        let u = ui.clone();
        close_btn.connect_clicked(move |_| {
            u.answer_rev.set_reveal_child(false);
            u.clear_shot();
            u.newest_only();
        });
        ui.wire_answers();
        let u = ui.clone();
        ui.shot_btn.connect_clicked(move |_| u.shot_rev.set_reveal_child(!u.shot_rev.reveals_child()));

        let u = ui.clone();
        ui.ask_entry.connect_activate(move |_| u.submit_ask());
        let u = ui.clone();
        send_btn.connect_clicked(move |_| u.submit_ask());
        let u = ui.clone();
        ui.ask_entry.connect_changed(move |_| u.voice_last_change.set(Instant::now()));
        let u = ui.clone();
        ui.voice_btn.connect_clicked(move |_| u.voice(Switch::Toggle));

        let w = ui.win();
        ui.wire_window(&w);

        // Status line and theme watcher.
        let u = ui.clone();
        glib::timeout_add_local(Duration::from_millis(500), move || {
            u.refresh_status();
            glib::ControlFlow::Continue
        });
        let u = ui.clone();
        glib::timeout_add_local(Duration::from_secs(2), move || {
            u.apply_theme(false);
            glib::ControlFlow::Continue
        });
        ui.apply_theme(true);

        // Captures starting and stopping, for undetectable mode.
        let (cast_tx, cast_rx) = async_channel::unbounded();
        hyprland::watch_screencasts(cast_tx);
        let weak = Rc::downgrade(&ui);
        glib::spawn_future_local(async move {
            while let Ok(event) = cast_rx.recv().await {
                let Some(u) = weak.upgrade() else { break };
                u.on_screencast(event);
            }
        });
        ui
    }

    fn win(&self) -> gtk::ApplicationWindow {
        self.window.borrow().clone()
    }

    /// What the overlay's window needs, whichever kind it is.
    fn wire_window(self: &Rc<Self>, w: &gtk::ApplicationWindow) {
        // Drop files anywhere on the overlay.
        let drop = gtk::DropTarget::new(gtk::gdk::FileList::static_type(), gtk::gdk::DragAction::COPY);
        let p = self.panel.clone();
        drop.connect_enter(move |_, _, _| {
            p.add_css_class("drop");
            gtk::gdk::DragAction::COPY
        });
        let p = self.panel.clone();
        drop.connect_leave(move |_| p.remove_css_class("drop"));
        let u = self.clone();
        drop.connect_drop(move |_, value, _, _| {
            u.panel.remove_css_class("drop");
            let Ok(list) = value.get::<gtk::gdk::FileList>() else { return false };
            let paths: Vec<PathBuf> = list.files().iter().filter_map(|f| f.path()).collect();
            if paths.is_empty() {
                u.notify("Only local files can be attached.", true);
                return false;
            }
            u.attach(paths, true);
            true
        });
        w.add_controller(drop);
        // Closing the window (SUPER+W) only hides it; `omarchly quit` quits.
        let u = self.clone();
        w.connect_close_request(move |_| {
            u.hide();
            glib::Propagation::Stop
        });
        let u = self.clone();
        w.connect_visible_notify(move |_| {
            // Later: whoever changed it may still hold the state.
            let u = u.clone();
            glib::idle_add_local_once(move || u.sync_tray());
        });
        // Panels open below the bar, so the bar stays put while the window
        // grows down: Hyprland would keep the centre and push it up.
        let u = self.clone();
        w.connect_realize(move |w| {
            if let Some(surface) = w.surface() {
                let (u, on_enter) = (u.clone(), u.clone());
                surface.connect_layout(move |_, _, _| {
                    u.schedule_keep_top();
                    u.apply_input_region();
                });
                // Which monitor it is on is only known a moment after it
                // appears, and that decides where on it the overlay goes.
                surface.connect_enter_monitor(move |_, _| {
                    if on_enter.layer.get() && on_enter.private_screen.borrow().is_none() {
                        on_enter.place_private();
                        on_enter.win().queue_draw();
                    }
                });
            }
            u.apply_input_region();
        });
        let u = self.clone();
        w.connect_map(move |_| {
            if u.layer.get() {
                u.place_private();
                return;
            }
            // The window rule places it afresh each time it is shown.
            u.state.borrow_mut().geometry = None;
            u.schedule_keep_top();
            u.hide_from_capture_soon();
        });

        let keys = gtk::EventControllerKey::new();
        let u = self.clone();
        keys.connect_key_pressed(move |_, key, _, mods| u.on_key(key, mods));
        w.add_controller(keys);
        // These come before the focused widget: the question box and the
        // answer's text would take Ctrl+Left/Right to jump between words
        // and Ctrl+\ to unselect.
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let u = self.clone();
        keys.connect_key_pressed(move |_, key, _, mods| {
            u.keys_used.set(Instant::now());
            match first_key(key, mods) {
                Some(FirstKey::Move(dx, dy)) => u.nudge(dx, dy),
                Some(FirstKey::Hide) => u.hide(),
                None => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
        w.add_controller(keys);
        if let Some(old) = self.pointer.widget() {
            old.remove_controller(&self.pointer);
        }
        w.add_controller(self.pointer.clone());
    }

    /// Click-through: an empty input region, so Hyprland sends the mouse to
    /// the window under the overlay (Wayland's documented way, like macOS's
    /// ignoresMouseEvents in GhostLayer). Keys still reach Omarchly.
    fn set_click_through(self: &Rc<Self>, sw: Switch, save: bool) {
        let on = match sw {
            Switch::On => true,
            Switch::Off => false,
            Switch::Toggle => !self.click_through.get(),
        };
        let changed = self.click_through.replace(on) != on;
        self.apply_input_region();
        if save {
            self.state.borrow_mut().config.privacy.click_through = on;
            self.send(EngineCmd::SaveConfig(vec![("privacy".into(), "click_through".into(), on.to_string())]));
        }
        if changed && save {
            self.notify(
                if on {
                    "Click-through on: the mouse goes to the window under Omarchly. Your Omarchly keys still work; omarchly clickthrough turns it off."
                } else {
                    "Click-through off: Omarchly takes clicks again."
                },
                false,
            );
        }
    }

    fn apply_input_region(&self) {
        let Some(surface) = self.win().surface() else { return };
        if self.click_through.get() {
            surface.set_input_region(Some(&gtk::cairo::Region::create()));
        } else {
            // None: the whole surface takes input again, as GTK left it.
            surface.set_input_region(None);
        }
    }

    /// Hides the overlay and the dashboard at once, whatever "hide
    /// everything" says. Privacy stays as it is (GhostLayer's panic hide
    /// turns its privacy off; hiding is the safer half of that). The show
    /// key brings the overlay back.
    fn panic(self: &Rc<Self>) {
        if self.voice_active.get() {
            self.voice(Switch::Off);
        }
        self.palette.close();
        self.collapsed.set(false);
        self.ask_rev.set_reveal_child(true);
        self.sync_tools();
        self.win().set_visible(false);
        if let Some(d) = self.dash() {
            d.window.set_visible(false);
        }
        self.return_focus();
    }

    /// A capture started or stopped. Only whole-screen copies matter, and
    /// only once they've lasted a moment: a screenshot is over before
    /// anything could change, and window or workspace shares leave
    /// Omarchly out anyway.
    fn on_screencast(self: &Rc<Self>, event: omarchly_core::hypr::Screencast) {
        if !event.copies_screen() {
            return;
        }
        if event.active {
            let n = self.screen_captures.get() + 1;
            self.screen_captures.set(n);
            if n == 1 {
                let gen = self.capture_gen.get().wrapping_add(1);
                self.capture_gen.set(gen);
                let u = self.clone();
                glib::timeout_add_local_once(Duration::from_millis(1500), move || {
                    if u.capture_gen.get() == gen && u.screen_captures.get() > 0 {
                        u.share_started();
                    }
                });
            }
        } else {
            let n = self.screen_captures.get().saturating_sub(1);
            self.screen_captures.set(n);
            if n == 0 {
                self.capture_gen.set(self.capture_gen.get().wrapping_add(1));
                self.share_ended();
            }
        }
    }

    fn share_started(self: &Rc<Self>) {
        if !self.private.get() {
            return;
        }
        let action = self.state.borrow().config.privacy.whole_screen_share;
        let dash = self.dash().filter(|d| d.window.is_visible());
        let overlay_open = self.win().is_visible() && !self.collapsed.get();
        let restore = ShareRestore { overlay_open, overlay_shown: self.win().is_visible(), dashboard: dash.as_ref().map(|d| d.page()) };
        match action {
            ShareAction::Keep => {
                // With the capture plugin the share already shows what's
                // behind Omarchly; without it, say why there's a box.
                let u = self.clone();
                glib::spawn_future_local(async move {
                    let loaded = gtk::gio::spawn_blocking(hyprland::capture_plugin_loaded).await.unwrap_or(false);
                    if !loaded && u.screen_captures.get() > 0 {
                        u.notify("A whole-screen share started: Hyprland shows Omarchly there as a black box. Share a window, a tab or a workspace instead, or run ./install.sh to add the capture plugin.", false);
                    }
                });
                return;
            }
            ShareAction::Bar => {
                if overlay_open {
                    self.collapse();
                }
            }
            ShareAction::Hide => self.win().set_visible(false),
        }
        if let Some(d) = dash {
            d.window.set_visible(false);
        }
        *self.share_restore.borrow_mut() = Some(restore);
    }

    fn share_ended(self: &Rc<Self>) {
        let Some(r) = self.share_restore.borrow_mut().take() else { return };
        let win = self.win();
        // Put back only what is still as the share left it.
        if (r.overlay_open && self.collapsed.get()) || (r.overlay_shown && !win.is_visible()) {
            if r.overlay_open {
                self.show();
            } else {
                win.present();
            }
        }
        if let Some(page) = r.dashboard {
            self.open_dashboard(Some(&page));
        }
    }

    /// Shrinks the overlay to its bar.
    fn collapse(&self) {
        self.collapsed.set(true);
        self.close_palette(Focus::Return);
        for r in [&self.idle_rev, &self.transcript_rev, &self.answer_rev, &self.chips_rev, &self.notice_rev, &self.ask_rev] {
            r.set_reveal_child(false);
        }
        self.models_row.set_visible(false);
    }

    /// Undetectable mode moves the overlay, and the dashboard if it's open,
    /// to private layer surfaces: out of the dock, the workspace indicators,
    /// the window switcher and screen-share pickers' window lists, and left
    /// out of window, tab and workspace shares. Detectable puts them back
    /// in normal windows, except that an overlay that leaves the keyboard
    /// alone has to stay a layer surface. The widgets move across, so nothing
    /// is lost: not the conversation, the answer, the model or a half-typed
    /// question.
    fn apply_privacy(self: &Rc<Self>, hidden: bool) {
        let supported = layer_shell::supported();
        let private = hidden && supported;
        let layer = private || (supported && self.state.borrow().config.ui.avoid_focus);
        if self.private.get() == private && self.layer.get() == layer {
            if layer && !self.holds_keys.get() {
                layer_shell::set_keyboard(&self.win(), self.resting());
            }
        } else {
            let old = self.win();
            let visible = old.is_visible();
            let child = old.child();
            old.set_child(None::<&gtk::Widget>);
            let width = self.state.borrow().config.ui.width;
            let namespace = if private { layer_shell::PRIVATE_NAMESPACE } else { layer_shell::NAMESPACE };
            let new = overlay_window(&self.app, width, layer.then(|| (namespace, self.resting())));
            new.set_child(child.as_ref());
            self.private.set(private);
            self.layer.set(layer);
            self.holds_keys.set(false);
            self.private_offset.set((0, 0));
            self.private_screen.take();
            *self.window.borrow_mut() = new.clone();
            self.wire_window(&new);
            old.destroy();
            if visible {
                new.present();
            }
        }
        let dash = self.dashboard.borrow().clone();
        if let Some(d) = dash {
            if d.private != private {
                let page = d.window.is_visible().then(|| d.page());
                d.destroy();
                *self.dashboard.borrow_mut() = None;
                if let Some(page) = page {
                    self.open_dashboard(Some(&page));
                }
            }
        }
    }

    /// Window rules start every window hidden from captures. Once Hyprland
    /// has a new one, this sets what is chosen by then.
    fn hide_from_capture_soon(self: &Rc<Self>) {
        let u = self.clone();
        glib::timeout_add_local_once(Duration::from_millis(250), move || {
            hyprland::set_hidden_from_capture(u.state.borrow().config.privacy.hide_from_screen_share);
        });
    }

    /// The monitor a private overlay is on.
    fn private_monitor(&self) -> Option<gtk::gdk::Monitor> {
        let moved_to = self.private_screen.borrow().clone().filter(|m| m.is_valid());
        let w = self.win();
        moved_to.or_else(|| w.surface().and_then(|s| WidgetExt::display(&w).monitor_at_surface(&s)))
    }

    /// Puts a private overlay where it belongs on its monitor.
    fn place_private(&self) {
        let w = self.win();
        let Some(mon) = self.private_monitor() else { return };
        let g = mon.geometry();
        let width = self.overlay_width();
        let (left, top) = layer_shell::overlay_margins(g.width(), g.height(), width, self.private_offset.get());
        self.private_offset.set(layer_shell::offset_of(g.width(), g.height(), width, (left, top)));
        layer_shell::place(&w, (left, top));
    }

    /// Moves the overlay by (dx, dy).
    fn nudge(&self, dx: i32, dy: i32) {
        if self.layer.get() {
            let (x, y) = self.private_offset.get();
            self.private_offset.set((x + dx, y + dy));
            self.place_private();
            if self.private_offset.get() == (x, y) {
                self.next_private_screen(dx, dy);
            }
        } else {
            hyprland::nudge(dx, dy);
        }
    }

    fn overlay_width(&self) -> i32 {
        self.win().width().max(self.state.borrow().config.ui.width)
    }

    /// Moves a private overlay that is at the edge of its monitor on to the
    /// next one, if there is one that way.
    fn next_private_screen(&self, dx: i32, dy: i32) {
        let w = self.win();
        let Some(from) = self.private_monitor() else { return };
        let all = drag::monitors(&w);
        let old = screen_of(&from);
        let Some(i) = layer_shell::next_screen(&all.iter().map(screen_of).collect::<Vec<_>>(), old, (dx, dy)) else { return };
        let new = screen_of(&all[i]);
        let width = self.overlay_width();
        let (left, top) = layer_shell::overlay_margins(old.2, old.3, width, self.private_offset.get());
        // In at the near edge, level with where it was.
        let margins = match (dx.signum(), dy.signum()) {
            (1, _) => (0, old.1 + top - new.1),
            (-1, _) => (new.2 - width, old.1 + top - new.1),
            (_, 1) => (old.0 + left - new.0, 0),
            _ => (old.0 + left - new.0, new.3 - w.height()),
        };
        self.put_on_screen(&all[i], margins);
    }

    /// Checks the window's position shortly after its size changes,
    /// a few times a frame at most while a panel slides open.
    fn schedule_keep_top(self: &Rc<Self>) {
        if self.layer.get() || !hyprland::running() || self.keep_top_pending.replace(true) {
            return;
        }
        let u = self.clone();
        glib::timeout_add_local_once(Duration::from_millis(30), move || {
            u.keep_top_pending.set(false);
            u.keep_top();
        });
    }

    fn keep_top(&self) {
        if !self.win().is_visible() {
            return;
        }
        let Some((c, span)) = hyprland::self_geometry() else { return };
        let (y, h) = (c.at.1, c.size.1);
        let known = self.state.borrow().geometry;
        let top = match known {
            Some((anchor, old_h)) if old_h != h => {
                let top = omarchly_core::hypr::top_after_resize(y, old_h, h, anchor, span);
                if top != y {
                    hyprland::move_now(&c.address, c.at.0, top);
                }
                top
            }
            // Same height: it was only moved, by a drag or a nudge.
            _ => y,
        };
        self.state.borrow_mut().geometry = Some((top, h));
    }

    fn send(&self, cmd: EngineCmd) {
        let _ = self.cmd.try_send(cmd);
    }

    /// The tools row shows when "⋯" opened it and the panel isn't collapsed.
    fn sync_tools(&self) {
        let open = self.tools_open.get();
        self.models_row.set_visible(open && !self.collapsed.get());
        if open {
            self.tools_btn.add_css_class("active");
        } else {
            self.tools_btn.remove_css_class("active");
        }
    }

    /// Fills the answer style menu: the built-in styles, then your own.
    fn render_styles(&self) {
        let list = omarchly_core::prompts::all_personalities(&paths::load_personalities());
        let labels: Vec<String> = list.iter().map(|p| p.label.clone()).collect();
        let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        let current = self.state.borrow().config.assistant.personality.clone();
        let at = list.iter().position(|p| p.name == current).unwrap_or(0);
        *self.personalities.borrow_mut() = list;
        self.suppress_style.set(true);
        self.style_dd.set_model(Some(&gtk::StringList::new(&refs)));
        self.style_dd.set_selected(at as u32);
        self.suppress_style.set(false);
    }

    fn set_personality(&self, p: &omarchly_core::config::Personality) {
        self.state.borrow_mut().config.assistant.personality = p.name.clone();
        self.send(EngineCmd::SaveConfig(vec![("assistant".into(), "personality".into(), paths::toml_string(&p.name))]));
        self.notify(&format!("Answer style: {}", p.label), false);
    }

    fn set_humanize(&self, sw: Switch) {
        let on = match sw {
            Switch::On => true,
            Switch::Off => false,
            Switch::Toggle => !self.state.borrow().config.assistant.humanize,
        };
        self.state.borrow_mut().config.assistant.humanize = on;
        self.send(EngineCmd::SaveConfig(vec![("assistant".into(), "humanize".into(), on.to_string())]));
        self.notify(if on { "Humanize on: answers sound like a person." } else { "Humanize off: answers come as the model writes them." }, false);
    }

    /// Live answers: a reply by itself when someone in the meeting asks.
    fn set_live(&self, sw: Switch) {
        let on = match sw {
            Switch::On => true,
            Switch::Off => false,
            Switch::Toggle => !self.state.borrow().config.assistant.auto_assist,
        };
        self.state.borrow_mut().config.assistant.auto_assist = on;
        self.render_live();
        self.send(EngineCmd::SaveConfig(vec![("assistant".into(), "auto_assist".into(), on.to_string())]));
        let listening = self.state.borrow().listening;
        self.notify(
            match (on, listening) {
                (true, true) => "Live answers on: when someone asks something, a reply appears here.",
                (true, false) => "Live answers on. Start a session, and when someone asks something, a reply appears here.",
                _ => "Live answers off.",
            },
            false,
        );
    }

    fn render_live(&self) {
        let on = self.state.borrow().config.assistant.auto_assist;
        self.live_btn.set_tooltip_text(Some(if on {
            "Live answers are on: when someone in the meeting asks something, a reply appears by itself. Click to turn them off."
        } else {
            "Live answers: suggest a reply by itself when someone in the meeting asks something (omarchly live)"
        }));
        if on {
            self.live_btn.add_css_class("active");
        } else {
            self.live_btn.remove_css_class("active");
        }
    }

    fn toggle_avoid_focus(self: &Rc<Self>) {
        let on = !self.state.borrow().config.ui.avoid_focus;
        // The saved settings come back and change the window.
        self.send(EngineCmd::SaveConfig(vec![("ui".into(), "avoid_focus".into(), on.to_string())]));
        if !on {
            self.notify("Clicking Omarchly takes the keyboard again, like any window.", false);
        } else if layer_shell::supported() {
            self.notify("Clicking Omarchly now leaves the keyboard with the window you're in. It takes it only while you type in it.", false);
        }
    }

    fn set_web_search(&self, sw: Switch) {
        let on = match sw {
            Switch::On => true,
            Switch::Off => false,
            Switch::Toggle => !self.state.borrow().config.assistant.web_search,
        };
        self.state.borrow_mut().config.assistant.web_search = on;
        self.send(EngineCmd::SaveConfig(vec![("assistant".into(), "web_search".into(), on.to_string())]));
        self.notify(if on { "Web search on: models look things up when they need to." } else { "Web search off: models answer from what they know." }, false);
    }

    /// Folds the panel away with only the pill left (Hide), or brings it
    /// back (Show).
    fn set_panel_hidden(&self, hidden: bool) {
        self.panel_hidden.set(hidden);
        self.panel.set_visible(!hidden);
        self.pill_hide_btn.set_label(&if hidden { format!("{ICON_SHOW}  Show") } else { format!("{ICON_CLOSE}  Hide") });
        self.pill_hide_btn.set_tooltip_text(Some(if hidden { "Show the panel again" } else { "Fold the panel away; the bar stays (SUPER+ALT+\\ hides both)" }));
    }

    pub fn show(&self) {
        if self.panel_hidden.get() {
            self.set_panel_hidden(false);
        }
        if self.collapsed.replace(false) {
            self.ask_rev.set_reveal_child(true);
            self.sync_tools();
            let st = self.state.borrow();
            self.chips_rev.set_reveal_child(!st.attachments.is_empty());
            self.transcript_rev.set_reveal_child(st.listening || !st.lines.is_empty());
            self.idle_rev.set_reveal_child(st.idle_deadline.is_some());
            // One may have come by itself in the meantime.
            if self.showing.get() == Lines::Last {
                self.answer_rev.set_reveal_child(st.answering || !st.answer_text.trim().is_empty());
            }
        }
        if !self.win().is_visible() {
            // It opens on the monitor in use, like a normal window.
            if self.private_screen.take().is_some() {
                layer_shell::set_monitor(&self.win(), None);
            }
            self.win().present();
        }
        let unseen = self.unseen_error.take();
        if let Some(e) = unseen {
            self.notify(&e, true);
        }
        self.sync_tray();
    }

    /// Hides the overlay, or with "hide everything" off, shrinks it to its bar.
    pub fn hide(self: &Rc<Self>) {
        if self.voice_active.get() {
            self.voice(Switch::Off);
        }
        self.close_palette(Focus::Return);
        let everything = self.state.borrow().config.ui.hide_everything;
        if everything || !self.win().is_visible() {
            self.collapsed.set(false);
            self.ask_rev.set_reveal_child(true);
            self.sync_tools();
            self.win().set_visible(false);
        } else {
            self.collapse();
        }
        if self.holds_keys.get() {
            self.let_go();
        }
        self.sync_tray();
    }

    /// Opens the dashboard window, creating it the first time.
    pub fn open_dashboard(self: &Rc<Self>, page: Option<&str>) {
        let existing = self.dashboard.borrow().clone();
        let d = match existing {
            Some(d) => d,
            None => {
                let d = Dashboard::new(&self.app, self.cmd.clone(), self.private.get());
                let weak = Rc::downgrade(self);
                d.set_action_handler(Rc::new(move |name: &str| {
                    let Some(u) = weak.upgrade() else { return };
                    match name {
                        "show-overlay" => u.show(),
                        "quit" => u.quit(),
                        "palette" => u.toggle_palette(),
                        _ => {}
                    }
                }));
                {
                    let st = self.state.borrow();
                    d.set_config(&st.config, &st.modes);
                    d.set_mode(&st.mode);
                    d.set_models(&st.menu, &st.fast_ref, &st.reasoning_ref, &st.providers);
                    d.set_reasoning(st.reasoning);
                    d.set_listening(st.listening || st.paused);
                }
                d.set_credentials(&self.credentials.borrow());
                for (id, text) in self.briefs.borrow().iter() {
                    d.set_brief(id, text, true, None);
                }
                if let Some(UiEvent::Meetings { linked, result, past }) = self.meetings.borrow().as_ref() {
                    d.set_meetings(*linked, result.clone(), past.clone());
                }
                d.apply_palette(&self.palette(), &self.shell.borrow());
                // Undetectable covers the dashboard too. Its window rule
                // starts it blacked out; this sets what the user chose.
                let u = self.clone();
                d.window.connect_map(move |_| {
                    u.hide_from_capture_soon();
                });
                *self.dashboard.borrow_mut() = Some(d.clone());
                d
            }
        };
        d.open(page);
    }

    /// Detectable: the overlay shows in screenshots, recordings and screen
    /// shares. Undetectable: Hyprland draws it as a black box there.
    fn set_detectable(self: &Rc<Self>, sw: Switch) {
        let hidden_now = self.state.borrow().config.privacy.hide_from_screen_share;
        let visible = match sw {
            Switch::On => true,
            Switch::Off => false,
            Switch::Toggle => hidden_now,
        };
        // Apply at once; the saved config follows. The windows made here
        // look at what was chosen, so that comes first.
        self.capture_plugin.set(None);
        self.state.borrow_mut().config.privacy.hide_from_screen_share = !visible;
        self.apply_privacy(!visible);
        hyprland::set_hidden_from_capture(!visible);
        self.render_detectable();
        self.send(EngineCmd::SaveConfig(vec![("privacy".into(), "hide_from_screen_share".into(), (!visible).to_string())]));
        if visible {
            self.notify("Detectable: Omarchly now shows in screenshots, recordings and screen shares.", false);
        } else {
            self.notify(&self.undetectable_text(), false);
        }
    }

    /// "Omarchly is undetectable for ...": what undetectable mode covers on
    /// this machine. Without the capture plugin a whole-screen share still
    /// shows a black box where the overlay is, so it says so.
    fn undetectable_text(&self) -> String {
        let plugin = match self.capture_plugin.get() {
            Some(p) => p,
            None => {
                let p = hyprland::capture_plugin_loaded();
                self.capture_plugin.set(Some(p));
                p
            }
        };
        if plugin {
            "Omarchly is undetectable for screen shares, recordings and screenshots: Google Meet, Zoom, Teams, Discord, OBS and the rest see what's behind it.".into()
        } else {
            "Omarchly is undetectable for window and tab shares. Whole-screen shares and screenshots show a black box where it is until the capture plugin is loaded (omarchly doctor).".into()
        }
    }

    fn render_detectable(&self) {
        let hidden = self.state.borrow().config.privacy.hide_from_screen_share;
        self.stealth_badge.set_visible(hidden);
        self.sync_tray();
        if hidden {
            let text = self.undetectable_text();
            self.outer.add_css_class("undetectable");
            self.stealth_badge.set_tooltip_text(Some(&text));
            self.detect_btn.set_label(ICON_HIDDEN);
            self.detect_btn.set_tooltip_text(Some(&format!("{text} Click to make it detectable.")));
            self.detect_btn.remove_css_class("active");
        } else {
            self.outer.remove_css_class("undetectable");
            self.detect_btn.set_label(ICON_VISIBLE);
            self.detect_btn.set_tooltip_text(Some("Detectable: shows in screenshots and screen shares. Click to hide it from them."));
            self.detect_btn.add_css_class("active");
        }
    }

    fn dash(&self) -> Option<Rc<Dashboard>> {
        self.dashboard.borrow().clone()
    }

    fn act(&self, action: Action, screen: ScreenUse) {
        self.show();
        self.send(EngineCmd::Act { action, screen });
    }

    /// "Avoid stealing focus" is on, and the overlay is the kind of window
    /// that can do it: clicks don't bring it the keyboard.
    fn leaves_keys(&self) -> bool {
        self.layer.get() && self.state.borrow().config.ui.avoid_focus
    }

    /// When a layer-surface overlay you aren't typing in takes the keyboard.
    fn resting(&self) -> layer_shell::Keyboard {
        if self.state.borrow().config.ui.avoid_focus {
            layer_shell::Keyboard::Never
        } else {
            layer_shell::Keyboard::OnDemand
        }
    }

    fn let_go(&self) {
        GtkWindowExt::set_focus(&self.win(), None::<&gtk::Widget>);
        self.return_focus();
    }

    /// Gives the keyboard back by itself when you've gone back to your call
    /// without sending: the mouse is off the overlay and no key was pressed
    /// for a while. What was typed stays in the box.
    fn watch_keys(self: &Rc<Self>) {
        let u = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_secs(1), move || {
            let Some(u) = u.upgrade().filter(|u| u.holds_keys.get()) else { return glib::ControlFlow::Break };
            let used = u.keys_used.get().max(u.voice_last_change.get());
            let busy = u.pointer.contains_pointer() || u.voice_active.get() || u.models.is_open();
            if busy || used.elapsed() < KEYS_IDLE {
                return glib::ControlFlow::Continue;
            }
            if u.palette.is_open() {
                u.close_palette(Focus::Return);
            } else {
                u.let_go();
            }
            glib::ControlFlow::Break
        });
    }

    /// Takes keyboard focus from whatever app has it, remembering it.
    fn take_focus(self: &Rc<Self>) {
        self.show();
        if self.leaves_keys() {
            self.keys_used.set(Instant::now());
            if !self.holds_keys.replace(true) {
                self.watch_keys();
            }
        } else if self.win().is_active() {
            return;
        }
        if self.layer.get() {
            // A layer surface takes the keyboard by asking for it.
            layer_shell::set_keyboard(&self.win(), layer_shell::Keyboard::Exclusive);
            self.win().present();
            return;
        }
        let prev = hyprland::active_window_address();
        self.state.borrow_mut().prev_focus = prev;
        hyprland::focus_self();
        self.win().present();
    }

    /// Gives focus back to the app that had it before.
    fn return_focus(&self) {
        self.holds_keys.set(false);
        if self.layer.get() {
            // Hyprland gives the keyboard back to the window that had it.
            layer_shell::set_keyboard(&self.win(), self.resting());
            return;
        }
        let prev = self.state.borrow_mut().prev_focus.take();
        if let Some(addr) = prev {
            hyprland::focus_address(&addr);
        }
    }

    fn open_ask(self: &Rc<Self>) {
        let include = self.state.borrow().config.assistant.include_screen;
        self.ask_screen.set_active(include);
        self.ask_rev.set_reveal_child(true);
        self.take_focus();
        self.ask_entry.grab_focus();
    }

    fn close_ask(self: &Rc<Self>) {
        if self.voice_active.get() {
            self.voice(Switch::Off);
        }
        self.voice_waiting.set(0);
        GtkWindowExt::set_focus(&self.win(), None::<&gtk::Widget>);
        self.return_focus();
    }

    fn submit_ask(&self) {
        let text = self.ask_entry.text().trim().to_string();
        if text.is_empty() {
            return;
        }
        self.ask_entry.set_text("");
        self.voice_waiting.set(0);
        let screen = if self.ask_screen.is_active() { ScreenUse::Monitor } else { ScreenUse::No };
        self.state.borrow_mut().draft = Some(text.clone());
        self.send(EngineCmd::Act { action: Action::Ask(text), screen });
        GtkWindowExt::set_focus(&self.win(), None::<&gtk::Widget>);
        self.return_focus();
    }

    /// A question that couldn't be answered goes back in the box, unless
    /// something else has been typed there since.
    fn restore_draft(&self) {
        let draft = self.state.borrow_mut().draft.take();
        if let Some(q) = draft {
            if self.ask_entry.text().is_empty() {
                self.ask_entry.set_text(&q);
                self.ask_entry.set_position(-1);
            }
        }
    }

    // ----- the command palette -----

    pub fn toggle_palette(self: &Rc<Self>) {
        if self.palette.is_open() {
            self.close_palette(Focus::Return);
            return;
        }
        if self.voice_active.get() {
            self.voice(Switch::Off);
        }
        self.take_focus();
        self.palette.open(self.palette_items());
        self.palette.entry.grab_focus();
        // Again once the window has the keyboard, if it was just shown.
        let entry = self.palette.entry.clone();
        glib::idle_add_local_once(move || {
            entry.grab_focus();
        });
    }

    fn close_palette(&self, focus: Focus) {
        if !self.palette.is_open() {
            return;
        }
        self.palette.close();
        GtkWindowExt::set_focus(&self.win(), None::<&gtk::Widget>);
        match focus {
            Focus::Return => self.return_focus(),
            Focus::Keep => {}
            // A layer surface holds the keyboard until it lets go.
            Focus::Elsewhere if self.layer.get() => self.return_focus(),
            Focus::Elsewhere => self.state.borrow_mut().prev_focus = None,
        }
    }

    /// Everything the palette can do right now, most used first.
    fn palette_items(self: &Rc<Self>) -> Vec<Item> {
        let mut items: Vec<Item> = Vec::new();
        let mut add = |label: String, hint: &str, keywords: &str, focus: Focus, run: PaletteRun| {
            let u = self.clone();
            items.push(Item { label, hint: hint.into(), keywords: keywords.into(), focus, run: Rc::new(move || run(&u)) });
        };
        let st = self.state.borrow();
        let active = st.listening || st.paused;
        add(
            if active { "End session" } else { "Start session" }.into(),
            "Session",
            "listen record transcribe stop start",
            Focus::Return,
            Box::new(move |u| u.send(EngineCmd::Listen(if active { Switch::Off } else { Switch::On }))),
        );
        if active {
            let label = if st.paused { "Resume listening" } else { "Pause session" };
            add(label.into(), "Ctrl+P", "pause resume unpause", Focus::Return, Box::new(|u| u.send(EngineCmd::Pause(Switch::Toggle))));
        }
        add("New session".into(), "Ctrl+R", "clear reset", Focus::Return, Box::new(|u| u.send(EngineCmd::Clear)));
        add("Resume the last session".into(), "Session", "continue previous", Focus::Return, Box::new(|u| u.send(EngineCmd::Resume(None))));
        if !st.lines.is_empty() {
            let full = self.showing.get() == Lines::All;
            let label = if full { "Show only the last lines" } else { "Show the whole transcript" };
            add(label.into(), "Ctrl+T", "transcript lines", Focus::Return, Box::new(|u| u.show_lines(u.other(Lines::All))));
            add("Questions asked so far".into(), "Session", "previous questions others asked", Focus::Return, Box::new(|u| u.show_lines(Lines::Questions)));
        }
        for (label, hint, words, action, screen) in [
            ("Assist", "Ctrl+Enter", "help now", Action::Assist, ScreenUse::Auto),
            ("What should I say?", "Answer", "say reply next", Action::Say, ScreenUse::Auto),
            ("Follow-up questions", "Answer", "ask next", Action::FollowUps, ScreenUse::No),
            ("Recap", "Answer", "summary catch up", Action::Recap, ScreenUse::No),
            ("Meeting notes", "Answer", "summary write", Action::Notes, ScreenUse::No),
            ("Explain the screen", "Screen", "screenshot solve", Action::Screen(None), ScreenUse::Monitor),
            ("Explain a region", "Screen", "screenshot select area", Action::Screen(None), ScreenUse::Region),
        ] {
            add(label.into(), hint, words, Focus::Return, Box::new(move |u| u.act(action.clone(), screen)));
        }
        add("Ask the last request again".into(), "Answer", "retry repeat", Focus::Return, Box::new(|u| u.send(EngineCmd::Retry)));
        add("Dictate a question".into(), "Voice", "superwhisper microphone speak", Focus::Keep, Box::new(|u| u.voice(Switch::On)));
        add("Attach files".into(), "Files", "document upload csv pdf", Focus::Keep, Box::new(|u| u.pick_files()));
        if let Some(UiEvent::Meetings { result: Ok(list), .. }) = self.meetings.borrow().as_ref() {
            let now = jiff::Timestamp::now();
            let next = omarchly_core::meetings::current_meeting(list, now).or_else(|| omarchly_core::meetings::next_meeting(list, now));
            if let Some((title, link)) = next.and_then(|m| m.link.clone().map(|l| (m.title.clone(), l))) {
                add(format!("Join: {title}"), "Calendar", "meeting video call", Focus::Elsewhere, Box::new(move |_| crate::dashboard::open_uri(&link)));
            }
        }
        add("View sessions".into(), "Dashboard", "home history past", Focus::Elsewhere, Box::new(|u| u.open_dashboard(Some("home"))));
        add("Manage modes".into(), "Dashboard", "templates prompts", Focus::Elsewhere, Box::new(|u| u.open_dashboard(Some("modes"))));
        if st.config.experimental.interview_practice {
            add("Interview practice".into(), "Dashboard", "mock job rehearse prepare", Focus::Elsewhere, Box::new(|u| u.open_dashboard(Some("practice"))));
        }
        for (id, name) in crate::dashboard::PAGES {
            add(format!("Settings: {name}"), "Settings", "preferences configure", Focus::Elsewhere, Box::new(move |u| u.open_dashboard(Some(id))));
        }
        let smart = if st.reasoning { "off" } else { "on" };
        add(format!("Turn Smart {smart}"), "Toggle", "reasoning think", Focus::Return, Box::new(|u| u.send(EngineCmd::SetReasoning(Switch::Toggle))));
        let human = if st.config.assistant.humanize { "off" } else { "on" };
        add(format!("Turn Humanize {human}"), "Toggle", "humanizer natural human tone ai wording", Focus::Return, Box::new(|u| u.set_humanize(Switch::Toggle)));
        let live = if st.config.assistant.auto_assist { "off" } else { "on" };
        add(format!("Turn live answers {live}"), "Toggle", "suggest reply meeting question automatic", Focus::Return, Box::new(|u| u.set_live(Switch::Toggle)));
        let avoid = if st.config.ui.avoid_focus { "off" } else { "on" };
        add(format!("Turn \u{201c}avoid stealing focus\u{201d} {avoid}"), "Toggle", "keyboard typing call window", Focus::Return, Box::new(|u| u.toggle_avoid_focus()));
        let web = if st.config.assistant.web_search { "off" } else { "on" };
        add(format!("Turn web search {web}"), "Toggle", "internet online browse google look up", Focus::Return, Box::new(|u| u.set_web_search(Switch::Toggle)));
        add(
            if st.config.privacy.hide_from_screen_share { "Make Omarchly detectable" } else { "Make Omarchly undetectable" }.into(),
            "Toggle",
            "privacy invisible visible screen share screenshot",
            Focus::Return,
            Box::new(|u| u.set_detectable(Switch::Toggle)),
        );
        let through = if self.click_through.get() { "off" } else { "on" };
        add(format!("Turn click-through {through}"), "Toggle", "mouse", Focus::Return, Box::new(|u| u.set_click_through(Switch::Toggle, true)));
        add("Hide Omarchly".into(), "Overlay", "close", Focus::Return, Box::new(|u| u.hide()));
        add("Quit Omarchly".into(), "Overlay", "exit", Focus::Return, Box::new(|u| u.quit()));
        for m in &st.modes {
            let name = m.name.clone();
            let hint = if m.name == st.mode { "Mode, active" } else { "Mode" };
            add(format!("Mode: {}", m.label), hint, "switch use", Focus::Return, Box::new(move |u| u.send(EngineCmd::SetMode(name.clone()))));
        }
        for p in self.personalities.borrow().iter().cloned() {
            add(
                format!("Answer style: {}", p.label),
                "Style",
                "personality tone",
                Focus::Return,
                Box::new(move |u| {
                    u.set_personality(&p);
                    u.render_styles();
                }),
            );
        }
        for m in &st.menu {
            let reference = m.reference.clone();
            add(format!("Model: {}", m.label), "Model", &m.reference, Focus::Return, Box::new(move |u| u.send(EngineCmd::SetModel(reference.clone()))));
        }
        for r in paths::list_sessions().into_iter().take(200) {
            let id = r.id.clone();
            add(
                format!("Session: {}", r.display_title()),
                &r.started,
                &format!("{} {}", r.overview, r.started),
                Focus::Elsewhere,
                Box::new(move |u| {
                    u.open_dashboard(None);
                    if let Some(d) = u.dash() {
                        d.open_session(&id);
                    }
                }),
            );
        }
        items
    }

    /// Whatever was typed in the palette, as a question.
    fn palette_asks(self: &Rc<Self>, text: &str) -> Vec<Item> {
        let (u, q) = (self.clone(), text.to_string());
        let ask: Rc<dyn Fn()> = Rc::new(move || {
            u.state.borrow_mut().draft = Some(q.clone());
            u.act(Action::Ask(q.clone()), ScreenUse::Auto);
        });
        let (u, q) = (self.clone(), text.to_string());
        let past: Rc<dyn Fn()> = Rc::new(move || {
            u.open_dashboard(None);
            if let Some(d) = u.dash() {
                d.ask_history(&q);
            }
        });
        vec![
            Item { label: format!("Ask: {text}"), hint: "Question".into(), keywords: String::new(), focus: Focus::Return, run: ask },
            Item { label: format!("Ask past sessions: {text}"), hint: "Dashboard".into(), keywords: String::new(), focus: Focus::Elsewhere, run: past },
        ]
    }

    // ----- the session's state on the overlay -----

    /// The session and pause buttons, after a start, stop, pause or resume.
    fn sync_session(&self) {
        let (listening, paused) = {
            let st = self.state.borrow();
            (st.listening, st.paused)
        };
        let active = listening || paused;
        self.listen_btn.set_label(if active { ICON_STOP } else { ICON_MIC });
        self.listen_btn.set_tooltip_text(Some(if active {
            "Stop the session (SUPER+ALT+M)"
        } else {
            "Start a session: transcribe the mic and the call (SUPER+ALT+M)"
        }));
        self.listen_btn.update_property(&[gtk::accessible::Property::Label(if active { "Stop session" } else { "Start session" })]);
        if listening {
            self.listen_btn.add_css_class("live");
        } else {
            self.listen_btn.remove_css_class("live");
        }
        self.pause_btn.set_visible(active);
        self.pause_btn.set_label(if paused { ICON_RESUME } else { ICON_PAUSE });
        self.pause_btn.set_tooltip_text(Some(if paused { "Resume listening in this session (Ctrl+P)" } else { "Pause: stop recording, keep the session (Ctrl+P)" }));
        self.pause_btn.update_property(&[gtk::accessible::Property::Label(if paused { "Resume listening" } else { "Pause session" })]);
        self.refresh_status();
        if let Some(d) = self.dash() {
            d.set_listening(active);
        }
        self.sync_tray();
    }

    fn switched(&self, lines: Lines, sw: Switch) -> Lines {
        match sw {
            Switch::On => lines,
            Switch::Off => Lines::Last,
            Switch::Toggle => self.other(lines),
        }
    }

    /// `lines`, or the last lines if those are showing already.
    fn other(&self, lines: Lines) -> Lines {
        if self.showing.get() == lines {
            Lines::Last
        } else {
            lines
        }
    }

    /// The whole transcript or the questions in place of the answer, or just
    /// the last lines above it.
    fn show_lines(&self, lines: Lines) {
        let nothing = match lines {
            Lines::Last => None,
            Lines::Questions if questions_in(&self.state.borrow().lines).is_empty() => Some("No questions heard yet. They're listed here as the others ask them."),
            Lines::All if self.state.borrow().lines.is_empty() => Some("Nothing has been transcribed yet."),
            _ => None,
        };
        if lines != Lines::Last {
            self.show();
        }
        if let Some(why) = nothing {
            return self.notify(why, false);
        }
        let before = self.showing.replace(lines);
        if before == lines {
            return;
        }
        let more = lines != Lines::Last;
        self.transcript_head.set_visible(more);
        let height = self.state.borrow().config.ui.max_answer_height.max(120);
        self.transcript_scroll.set_policy(gtk::PolicyType::Never, if more { gtk::PolicyType::Automatic } else { gtk::PolicyType::Never });
        self.transcript_scroll.set_max_content_height(if more { height } else { -1 });
        self.transcript_btn.set_tooltip_text(Some(if lines == Lines::All { "Back to the last lines (Ctrl+T)" } else { "Show the whole transcript (Ctrl+T)" }));
        self.render_lines();
        // At once: one list sliding out as another slides in can leave bits
        // of text behind.
        for r in [&self.answer_rev, &self.transcript_rev] {
            r.set_transition_duration(0);
        }
        if more {
            if before == Lines::Last {
                self.answer_behind.set(self.answer_rev.reveals_child());
            }
            self.answer_rev.set_reveal_child(false);
            self.transcript_rev.set_reveal_child(true);
            self.scroll_transcript_down();
        } else if !self.collapsed.get() {
            self.answer_rev.set_reveal_child(self.answer_behind.get());
        }
        for r in [&self.answer_rev, &self.transcript_rev] {
            r.set_transition_duration(120);
        }
    }

    /// After GTK has laid out the new lines.
    fn scroll_transcript_down(&self) {
        let adj = self.transcript_scroll.vadjustment();
        glib::timeout_add_local_once(Duration::from_millis(50), move || adj.set_value(adj.upper() - adj.page_size()));
    }

    /// Dictation through Omarchy's dictation backend (Superwhisper): the
    /// question box takes focus, the backend types into it, and the
    /// question is sent once the text stops changing.
    pub fn voice(self: &Rc<Self>, sw: Switch) {
        let on = match sw {
            Switch::On => true,
            Switch::Off => false,
            Switch::Toggle => !self.voice_active.get(),
        };
        let voice_cfg = self.state.borrow().config.voice.clone();
        if on {
            if self.voice_active.get() {
                return;
            }
            self.open_ask();
            self.ask_entry.set_text("");
            match run_shell(&voice_cfg.start_command) {
                Ok(()) => {
                    self.voice_active.set(true);
                    self.voice_btn.add_css_class("active");
                    self.ask_entry.set_placeholder_text(Some("Listening… speak, then press the voice key again"));
                }
                Err(e) => self.notify(&format!("Couldn't start dictation: {e}"), true),
            }
            return;
        }
        if !self.voice_active.get() {
            return;
        }
        self.voice_active.set(false);
        // The dictated text lands a moment from now.
        self.keys_used.set(Instant::now());
        self.voice_btn.remove_css_class("active");
        self.ask_entry.set_placeholder_text(Some(ASK_PLACEHOLDER));
        if let Err(e) = run_shell(&voice_cfg.stop_command) {
            self.notify(&format!("Couldn't stop dictation: {e}"), true);
        }
        if !voice_cfg.auto_submit {
            return;
        }
        // Wait for the transcription to be typed, then send it.
        let ticket = self.voice_waiting.get().wrapping_add(1);
        self.voice_waiting.set(ticket);
        self.voice_last_change.set(Instant::now());
        let settle = Duration::from_millis(voice_cfg.auto_submit_delay_ms.clamp(300, 10_000) as u64);
        let started = Instant::now();
        let u = self.clone();
        glib::timeout_add_local(Duration::from_millis(150), move || {
            if u.voice_waiting.get() != ticket {
                return glib::ControlFlow::Break;
            }
            let has_text = !u.ask_entry.text().trim().is_empty();
            if has_text && u.voice_last_change.get().elapsed() >= settle {
                u.submit_ask();
                return glib::ControlFlow::Break;
            }
            if started.elapsed() > Duration::from_secs(20) {
                u.voice_waiting.set(0);
                return glib::ControlFlow::Break;
            }
            glib::ControlFlow::Continue
        });
    }

    /// Attaches files; `ask` opens the question box so you can ask about them.
    fn attach(self: &Rc<Self>, paths: Vec<PathBuf>, ask: bool) {
        self.show();
        self.send(EngineCmd::Attach(paths));
        if ask && !self.ask_entry.has_focus() && !self.leaves_keys() {
            self.open_ask();
        }
    }

    fn pick_files(self: &Rc<Self>) {
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("Documents, data and code"));
        for p in [
            "*.csv", "*.tsv", "*.xlsx", "*.xlsm", "*.xls", "*.ods", "*.pdf", "*.docx", "*.json", "*.jsonl", "*.sql", "*.py", "*.txt", "*.md",
            "*.js", "*.ts", "*.rs", "*.go", "*.java", "*.c", "*.cpp", "*.h", "*.html", "*.xml", "*.yaml", "*.yml", "*.toml", "*.log",
            "*.png", "*.jpg", "*.jpeg", "*.webp",
        ] {
            filter.add_pattern(p);
        }
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        let dialog = gtk::FileDialog::builder().title("Attach files").modal(true).filters(&filters).build();
        // The dialog is a window of its own, and gets the keyboard itself.
        if !self.leaves_keys() {
            self.take_focus();
        }
        let u = self.clone();
        dialog.open_multiple(Some(&self.win()), None::<&gio::Cancellable>, move |res| {
            let Ok(list) = res else { return };
            let paths: Vec<PathBuf> = (0..list.n_items()).filter_map(|i| list.item(i).and_downcast::<gio::File>()).filter_map(|f| f.path()).collect();
            if !paths.is_empty() {
                u.attach(paths, true);
            }
        });
    }

    fn render_chips(self: &Rc<Self>) {
        while let Some(child) = self.chips.first_child() {
            self.chips.remove(&child);
        }
        let atts = self.state.borrow().attachments.clone();
        for a in &atts {
            let chip = gtk::Box::new(gtk::Orientation::Horizontal, 4);
            chip.add_css_class("chip");
            let icon = if a.uploaded { ICON_DATA } else { ICON_FILE };
            let l = gtk::Label::new(Some(&format!("{icon} {}", a.name)));
            l.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
            l.set_max_width_chars(24);
            let tip = if a.uploaded {
                format!("{}\nUploaded for Claude's code execution: answers can use every row.", a.summary)
            } else {
                a.summary.clone()
            };
            l.set_tooltip_text(Some(&tip));
            if a.uploaded {
                l.add_css_class("uploaded");
            }
            let x = button("✕", "Remove this file");
            x.add_css_class("icon");
            let (u, id) = (self.clone(), a.id);
            x.connect_clicked(move |_| u.send(EngineCmd::Detach(Detach::Id(id))));
            chip.append(&l);
            chip.append(&x);
            self.chips.insert(&chip, -1);
        }
        self.chips_rev.set_reveal_child(!atts.is_empty());
    }

    /// Shows the slot's model in the menu.
    fn render_models(&self) {
        let st = self.state.borrow();
        let current = if st.reasoning { &st.reasoning_ref } else { &st.fast_ref };
        self.models.set(&st.menu, current);
        let name = |r: &str| st.menu.iter().find(|p| p.reference == r).map(|p| p.label.clone()).unwrap_or_else(|| r.to_string());
        let tip = format!(
            "Smart {}: answers with {}. Click to switch to {} (omarchly reasoning). Pick each model in \u{22ef}.",
            if st.reasoning { "on" } else { "off" },
            name(current),
            if st.reasoning { format!("your regular model, {}", name(&st.fast_ref)) } else { format!("your smart model, {}", name(&st.reasoning_ref)) },
        );
        self.smart_btn.set_tooltip_text(Some(&tip));
        if st.reasoning {
            self.smart_btn.add_css_class("active");
        } else {
            self.smart_btn.remove_css_class("active");
        }
    }

    fn scroll(self: &Rc<Self>, dir: Direction) {
        let full = self.showing.get() != Lines::Last;
        if !full && dir == Direction::Up && self.scroll_back((self.answer_scroll.vadjustment().page_size() * 0.8).max(200.0)) {
            return;
        }
        let adj = if full { self.transcript_scroll.vadjustment() } else { self.answer_scroll.vadjustment() };
        let step = adj.page_size() * 0.8;
        let v = match dir {
            Direction::Up => adj.value() - step,
            _ => adj.value() + step,
        };
        adj.set_value(v.clamp(adj.lower(), (adj.upper() - adj.page_size()).max(adj.lower())));
    }

    fn on_key(self: &Rc<Self>, key: gtk::gdk::Key, mods: gtk::gdk::ModifierType) -> glib::Propagation {
        use gtk::gdk::{Key, ModifierType};
        let ctrl = mods.contains(ModifierType::CONTROL_MASK);
        let shift = mods.contains(ModifierType::SHIFT_MASK);
        match key {
            Key::Escape => {
                if self.palette.is_open() {
                    self.close_palette(Focus::Return);
                } else if self.ask_entry.has_focus() {
                    self.close_ask();
                } else {
                    self.hide();
                }
            }
            Key::Return | Key::KP_Enter if ctrl => self.act(Action::Assist, ScreenUse::Auto),
            Key::r | Key::R if ctrl => self.send(EngineCmd::Clear),
            Key::k | Key::K if ctrl => self.toggle_palette(),
            Key::p | Key::P if ctrl => self.send(EngineCmd::Pause(Switch::Toggle)),
            Key::t | Key::T if ctrl => self.show_lines(self.other(Lines::All)),
            Key::backslash | Key::bar if ctrl && shift => self.send(EngineCmd::Listen(Switch::Toggle)),
            Key::Up | Key::Down if ctrl && shift => self.scroll(if key == Key::Up { Direction::Up } else { Direction::Down }),
            _ => return glib::Propagation::Proceed,
        }
        glib::Propagation::Stop
    }

    fn notify(&self, text: &str, error: bool) {
        if error && !self.win().is_visible() {
            self.unseen_error.replace(Some(text.to_string()));
        }
        self.notice.set_text(text);
        if error {
            self.notice.add_css_class("error");
        } else {
            self.notice.remove_css_class("error");
        }
        self.notice_rev.set_reveal_child(true);
        let gen = self.notice_gen.get().wrapping_add(1);
        self.notice_gen.set(gen);
        let rev = self.notice_rev.clone();
        let secs = if error { 9 } else { 4 };
        let notice_gen = self.notice_gen.clone();
        glib::timeout_add_local_once(Duration::from_secs(secs), move || {
            if notice_gen.get() == gen {
                rev.set_reveal_child(false);
            }
        });
    }

    fn refresh_status(&self) {
        let st = self.state.borrow();
        let text = if let Some(b) = &st.busy {
            b.clone()
        } else if self.voice_active.get() {
            format!("{ICON_MIC} dictating")
        } else if st.listening {
            let elapsed = format_clock(st.session_start.elapsed().as_millis() as u64);
            let (you, them) = st.levels;
            format!("● {elapsed}  mic {}  call {}", level_bar(you), level_bar(them))
        } else if st.answering {
            "thinking…".to_string()
        } else if st.paused {
            format!("{ICON_PAUSE} paused")
        } else if !st.lines.is_empty() {
            format!("{} lines", st.lines.len())
        } else {
            "ready".to_string()
        };
        self.status.set_text(&text);
        if let Some(deadline) = st.idle_deadline {
            let left = deadline.saturating_duration_since(Instant::now()).as_secs();
            self.idle_text.set_text(&format!(
                "No speech or questions for {} minutes. The session ends, saved, in {}.",
                st.config.assistant.end_after_idle_mins,
                format_clock(left * 1000)
            ));
        }
        if st.listening {
            self.status.add_css_class("live");
        } else {
            self.status.remove_css_class("live");
        }
        if st.answering || st.busy.is_some() {
            self.status.add_css_class("busy");
        } else {
            self.status.remove_css_class("busy");
        }
    }

    /// Re-reads Omarchy's theme (colors, `shell.toml`, Hyprland's rounding)
    /// when any of its files change. A theme switch rewrites them all, so
    /// asking Hyprland for the rounding then, rather than on every tick,
    /// keeps the overlay from polling it.
    fn apply_theme(&self, force: bool) {
        let follow = {
            let st = self.state.borrow();
            st.config.ui.follow_omarchy_theme && st.config.ui.theme.trim() != "dark" && st.config.ui.theme.trim() != "light"
        };
        let colors = if follow { paths::theme_colors_file() } else { None };
        let shells = if follow { paths::shell_files() } else { Vec::new() };
        let modified = |p: &PathBuf| std::fs::metadata(p).and_then(|m| m.modified()).ok();
        let sig: Vec<(PathBuf, SystemTime)> = colors.iter().chain(&shells).filter_map(|p| modified(p).map(|t| (p.clone(), t))).collect();
        if !force && sig == self.state.borrow().theme_sig {
            return;
        }
        let palette = self.palette();
        let ui_cfg = self.state.borrow().config.ui.clone();
        let mut shell = theme::Shell::default();
        for text in shells.iter().filter_map(|p| std::fs::read_to_string(p).ok()) {
            shell.apply_shell_toml(&text);
        }
        if follow {
            if let Some(json) = hyprland::hyprctl_output(&["-j", "getoption", "decoration:rounding"]) {
                shell.apply_rounding_json(&json);
            }
        }
        self.css.load_from_string(&theme::css(&palette, &ui_cfg, &shell));
        crate::pictures::set_look(&palette, theme::text_px(&ui_cfg, &shell), ui_cfg.width);
        let color = |hex: &str| gtk::gdk::RGBA::parse(hex).unwrap_or(gtk::gdk::RGBA::WHITE);
        self.mark_colors.set((color(&palette.accent), color(&palette.bright_foreground)));
        self.mark.queue_draw();
        if let Some(d) = self.dash() {
            d.apply_palette(&palette, &shell);
        }
        *self.shell.borrow_mut() = shell;
        self.state.borrow_mut().theme_sig = sig;
    }

    /// The colors for the chosen theme: Omarchy's current theme, dark or light.
    fn palette(&self) -> theme::Palette {
        let ui_cfg = self.state.borrow().config.ui.clone();
        let omarchy = if ui_cfg.follow_omarchy_theme {
            paths::theme_colors_file().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| theme::parse_colors_toml(&t))
        } else {
            None
        };
        theme::pick(&ui_cfg.theme, omarchy)
    }

    /// Notes what happened in the application log, when it's on: which
    /// events, never what they carry. Error texts are redacted.
    fn log_event(&self, ev: &UiEvent) {
        use omarchly_core::applog::Level;
        let (level, text) = match ev {
            UiEvent::Error(e)
            | UiEvent::AnswerError(e)
            | UiEvent::SessionReply { error: Some(e), .. }
            | UiEvent::HistoryReply { error: Some(e), .. }
            | UiEvent::MeetingBrief { error: Some(e), .. }
            | UiEvent::LookingUp { error: Some(e), .. }
            | UiEvent::GoogleAccount { error: Some(e), .. }
            | UiEvent::Meetings { result: Err(e), .. } => (Level::Error, e.clone()),
            UiEvent::Practice(v) if v.error.is_some() => (Level::Error, v.error.clone().unwrap_or_default()),
            UiEvent::Listening(true) => (Level::Info, "listening started".into()),
            UiEvent::Listening(false) => (Level::Info, "listening stopped".into()),
            UiEvent::Paused(true) => (Level::Info, "session paused".into()),
            UiEvent::SessionSaved(_) => (Level::Info, "session saved".into()),
            UiEvent::AnswerDone { stop } => (Level::Info, format!("answer finished ({stop})")),
            UiEvent::Config { config, warning, .. } => {
                let detectable = if config.privacy.hide_from_screen_share { "undetectable" } else { "detectable" };
                match warning {
                    Some(w) => (Level::Error, w.clone()),
                    None => (Level::Info, format!("Omarchly {}: settings loaded, {detectable}", env!("CARGO_PKG_VERSION"))),
                }
            }
            _ => return,
        };
        // The new settings decide about their own line.
        let on = match ev {
            UiEvent::Config { config, .. } => config.app_log(),
            _ => self.state.borrow().config.app_log(),
        };
        if on {
            let _ = omarchly_core::applog::append(&paths::logs_dir(), omarchly_core::applog::now(), level, &text);
        }
    }

    // ----- engine events -----

    pub fn on_event(self: &Rc<Self>, ev: UiEvent) {
        self.log_event(&ev);
        match ev {
            UiEvent::Config { config, modes, warning } => {
                let labels: Vec<String> = modes.iter().map(|m| m.label.clone()).collect();
                let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
                let hidden = config.privacy.hide_from_screen_share;
                let cant_avoid = config.ui.avoid_focus && !self.state.borrow().config.ui.avoid_focus && !layer_shell::supported();
                self.panel.set_size_request(config.ui.width.max(360), -1);
                self.answer_scroll.set_max_content_height(config.ui.max_answer_height.max(120));
                {
                    let mut st = self.state.borrow_mut();
                    st.config = *config;
                    st.modes = modes;
                }
                self.suppress_mode.set(true);
                self.mode_dd.set_model(Some(&gtk::StringList::new(&refs)));
                let current = self.state.borrow().mode.clone();
                if let Some(i) = self.state.borrow().modes.iter().position(|m| m.name == current) {
                    self.mode_dd.set_selected(i as u32);
                }
                self.suppress_mode.set(false);
                self.render_styles();
                if let Some(d) = self.dash() {
                    let st = self.state.borrow();
                    d.set_config(&st.config, &st.modes);
                }
                self.apply_theme(true);
                // Every window, the dashboard included, whether or not the
                // overlay is showing.
                self.apply_privacy(hidden);
                hyprland::set_hidden_from_capture(hidden);
                let click = self.state.borrow().config.privacy.click_through;
                self.set_click_through(if click { Switch::On } else { Switch::Off }, false);
                self.render_detectable();
                self.render_live();
                if cant_avoid {
                    self.notify("Avoid stealing focus needs a desktop with layer surfaces, such as Hyprland. Here, clicking Omarchly still takes the keyboard.", true);
                }
                if let Some(w) = warning {
                    self.notify(&w, true);
                }
            }
            UiEvent::Mode(name) => {
                let idx = {
                    let mut st = self.state.borrow_mut();
                    st.mode = name.clone();
                    st.modes.iter().position(|m| m.name == name)
                };
                if let Some(i) = idx {
                    self.suppress_mode.set(true);
                    self.mode_dd.set_selected(i as u32);
                    self.suppress_mode.set(false);
                }
                if let Some(d) = self.dash() {
                    d.set_mode(&name);
                }
            }
            UiEvent::Reasoning(on) => {
                self.state.borrow_mut().reasoning = on;
                self.render_models();
                if let Some(d) = self.dash() {
                    d.set_reasoning(on);
                }
            }
            UiEvent::Models { menu, fast, reasoning, providers } => {
                {
                    let mut st = self.state.borrow_mut();
                    st.menu = menu;
                    st.fast_ref = fast;
                    st.reasoning_ref = reasoning;
                    st.providers = providers;
                }
                self.models.set_providers(&self.state.borrow().providers);
                self.render_models();
                if let Some(d) = self.dash() {
                    let st = self.state.borrow();
                    d.set_models(&st.menu, &st.fast_ref, &st.reasoning_ref, &st.providers);
                }
            }
            UiEvent::Attachments(list) => {
                self.state.borrow_mut().attachments = list;
                self.render_chips();
            }
            UiEvent::Notice(t) => self.notify(&t, false),
            UiEvent::Error(t) => self.notify(&t, true),
            UiEvent::Credentials(t) => {
                if let Some(d) = self.dash() {
                    d.set_credentials(&t);
                }
                *self.credentials.borrow_mut() = t;
            }
            UiEvent::SessionsChanged => {
                if let Some(d) = self.dash() {
                    d.refresh_sessions();
                }
            }
            UiEvent::SessionReply { id, kind, text, done, error } => {
                if let Some(d) = self.dash() {
                    d.on_reply(&id, &kind, &text, done, error.as_deref());
                }
            }
            UiEvent::MicLevel(level) => {
                if let Some(d) = self.dash() {
                    d.mic_level(level);
                }
            }
            UiEvent::Meetings { linked, result, past } => {
                if let Some(d) = self.dash() {
                    d.set_meetings(linked, result.clone(), past.clone());
                }
                *self.meetings.borrow_mut() = Some(UiEvent::Meetings { linked, result, past });
            }
            UiEvent::LookingUp { id, done, error } => {
                if let Some(d) = self.dash() {
                    d.set_looking_up(&id, done, error.as_deref());
                }
            }
            UiEvent::MeetingBrief { id, text, done, error } => {
                if done {
                    self.briefs.borrow_mut().insert(id.clone(), text.clone());
                }
                if let Some(d) = self.dash() {
                    d.set_brief(&id, &text, done, error.as_deref());
                }
            }
            UiEvent::GoogleAccount { account, error } => match self.dash() {
                Some(d) => d.set_google(&account, error.as_deref()),
                None => {
                    if let Some(e) = error {
                        self.notify(&e, true);
                    }
                }
            },
            UiEvent::Show => self.show(),
            UiEvent::Listening(on) => {
                {
                    let mut st = self.state.borrow_mut();
                    st.listening = on;
                    if on && !std::mem::take(&mut st.keep_clock) && st.lines.is_empty() {
                        st.session_start = Instant::now();
                    }
                }
                if on {
                    self.show();
                }
                self.transcript_rev.set_reveal_child(on || !self.state.borrow().lines.is_empty());
                self.sync_session();
                if let Some(d) = self.dash().filter(|_| !on) {
                    d.refresh_sessions();
                }
            }
            UiEvent::Paused(on) => {
                {
                    let mut st = self.state.borrow_mut();
                    st.paused = on;
                    st.keep_clock = true;
                }
                self.sync_session();
            }
            UiEvent::IdleWarning(left) => {
                self.state.borrow_mut().idle_deadline = left.map(|s| Instant::now() + Duration::from_secs(s));
                self.refresh_status();
                // Not while a screen share keeps the overlay out of sight.
                if left.is_some() && self.share_restore.borrow().is_none() {
                    self.show();
                }
                self.idle_rev.set_reveal_child(left.is_some() && !self.collapsed.get());
            }
            UiEvent::SessionLoaded { lines, exchanges, elapsed_ms, title } => {
                self.reset_session(lines);
                self.load_answers(exchanges);
                {
                    let mut st = self.state.borrow_mut();
                    st.session_start = Instant::now().checked_sub(Duration::from_millis(elapsed_ms)).unwrap_or_else(Instant::now);
                    st.keep_clock = true;
                }
                self.show();
                self.notify(&format!("Picked up \u{201c}{title}\u{201d}. New lines are added to it."), false);
            }
            UiEvent::HistoryReply { text, done, error, sources } => {
                if let Some(d) = self.dash() {
                    d.on_history(&text, done, error.as_deref(), &sources);
                }
            }
            UiEvent::Practice(view) => {
                if let Some(d) = self.dash() {
                    d.on_practice(*view);
                }
            }
            UiEvent::PracticeText(text) => {
                if let Some(d) = self.dash() {
                    d.on_practice_text(&text);
                }
            }
            UiEvent::PracticeHeard { turn, text } => {
                if let Some(d) = self.dash() {
                    d.on_practice_heard(turn, &text);
                }
            }
            UiEvent::PracticeDoc { doc, result } => {
                if let Some(d) = self.dash() {
                    d.on_practice_doc(doc, result);
                }
            }
            UiEvent::Unsent => self.restore_draft(),
            UiEvent::Levels { you, them } => self.state.borrow_mut().levels = (you, them),
            UiEvent::Line(u) => {
                // Transcriptions finish out of order; keep them by time.
                let (at, last) = {
                    let mut st = self.state.borrow_mut();
                    let at = st.lines.partition_point(|l| l.start_ms <= u.start_ms);
                    st.lines.insert(at, u.clone());
                    (at, st.lines.len() - 1)
                };
                let showing = self.showing.get();
                if showing != Lines::Last {
                    let adj = self.transcript_scroll.vadjustment();
                    // Follow the conversation unless you've scrolled up.
                    let following = adj.value() + adj.page_size() >= adj.upper() - 40.0;
                    if showing == Lines::All && at == last {
                        self.transcript_box.append(&line_widget(&u, true));
                        self.transcript_title.set_text(&format!("Transcript · {} lines", last + 1));
                    } else {
                        self.render_lines();
                    }
                    if following {
                        self.scroll_transcript_down();
                    }
                } else {
                    self.render_lines();
                }
                self.transcript_btn.set_visible(true);
                self.transcript_rev.set_reveal_child(true);
            }
            UiEvent::Busy(b) => {
                self.state.borrow_mut().busy = b;
                self.refresh_status();
            }
            UiEvent::AnswerStart { title, request } => {
                // One you didn't ask for doesn't bring back a hidden overlay.
                let by_itself = title == "Live answer";
                self.show_lines(Lines::Last);
                // Asking again (Try again): the question leaves the box again.
                let again = self.state.borrow().draft.clone().filter(|d| *d == request);
                if self.ask_entry.text().trim() == request {
                    self.ask_entry.set_text("");
                }
                {
                    let mut st = self.state.borrow_mut();
                    st.draft = again;
                    st.answering = true;
                    st.rendered.clear();
                }
                self.next_answer(Asked { title, question: request, model: String::new() });
                while let Some(child) = self.answer_body.first_child() {
                    self.answer_body.remove(&child);
                }
                self.clear_shot();
                self.stop_btn.set_visible(true);
                let placeholder = label("…", &["answer-meta"]);
                self.answer_body.append(&placeholder);
                self.answer_rev.set_reveal_child(!(by_itself && self.collapsed.get()));
                if !by_itself {
                    self.show();
                }
            }
            UiEvent::AnswerScreen(jpeg) => self.set_shot(jpeg),
            UiEvent::AnswerModel(m) => self.answered_by(m),
            UiEvent::AnswerFallback { from, to } => {
                self.notify(&format!("Switched from {from} to {to} for this answer."), false);
            }
            UiEvent::AnswerText(t) => {
                self.state.borrow_mut().answer_text.push_str(&t);
                self.schedule_render();
            }
            UiEvent::AnswerDone { stop } => {
                {
                    let mut st = self.state.borrow_mut();
                    st.answering = false;
                    st.draft = None;
                }
                self.stop_btn.set_visible(false);
                self.render_answer();
                let note = match stop.as_str() {
                    "refusal" => Some("Claude declined this request. Try rephrasing it."),
                    "max_tokens" => Some("The answer hit max_tokens and was cut off."),
                    "plan_limit" => Some("Cut off: this model allows only short answers on your plan. Pick another model for longer ones."),
                    "stopped" => Some("Stopped."),
                    "cancelled" => Some("Cancelled."),
                    _ => None,
                };
                if let Some(n) = note {
                    let l = label(n, &["notice"]);
                    wrap(&l);
                    self.answer_body.append(&l);
                }
                self.refresh_status();
            }
            UiEvent::AnswerError(e) => {
                self.state.borrow_mut().answering = false;
                self.stop_btn.set_visible(false);
                self.render_answer();
                let l = label(&e, &["error"]);
                wrap(&l);
                l.set_selectable(true);
                self.answer_body.append(&l);
                let retry = button("Try again", "Ask the same thing again (omarchly retry)");
                retry.set_halign(gtk::Align::Start);
                let u = self.clone();
                retry.connect_clicked(move |_| u.send(EngineCmd::Retry));
                self.answer_body.append(&retry);
                self.restore_draft();
                self.answer_rev.set_reveal_child(true);
                self.refresh_status();
            }
            UiEvent::BeginCapture { mode, ack } => {
                self.close_palette(Focus::Return);
                let snapshot = (
                    self.win().is_visible(),
                    self.transcript_rev.reveals_child(),
                    self.answer_rev.reveals_child(),
                    self.ask_rev.reveals_child(),
                );
                self.state.borrow_mut().before_capture = Some(snapshot);
                match mode {
                    OverlayDuringCapture::Hide => self.win().set_visible(false),
                    _ => {
                        for r in [&self.idle_rev, &self.transcript_rev, &self.answer_rev, &self.ask_rev, &self.notice_rev] {
                            r.set_transition_duration(0);
                            r.set_reveal_child(false);
                            r.set_transition_duration(120);
                        }
                    }
                }
                glib::timeout_add_local_once(Duration::from_millis(220), move || {
                    let _ = ack.try_send(());
                });
            }
            UiEvent::EndCapture => {
                let snap = self.state.borrow_mut().before_capture.take();
                if let Some((visible, transcript, answer, ask)) = snap {
                    if visible {
                        self.show();
                    }
                    self.transcript_rev.set_reveal_child(transcript);
                    self.answer_rev.set_reveal_child(answer || self.state.borrow().answering);
                    self.ask_rev.set_reveal_child(ask);
                    self.idle_rev.set_reveal_child(self.state.borrow().idle_deadline.is_some());
                }
            }
            UiEvent::SessionSaved(p) => {
                self.state.borrow_mut().last_session = Some(p);
                if let Some(d) = self.dash() {
                    d.refresh_sessions();
                }
            }
            UiEvent::Cleared { deleted } => {
                self.reset_session(Vec::new());
                self.state.borrow_mut().keep_clock = false;
                self.notify(if deleted { "Session deleted. A new one has started." } else { "New session started. The last one was saved." }, false);
            }
        }
    }

    /// Shows the screenshot an answer looks at.
    fn set_shot(&self, jpeg: Vec<u8>) {
        let Ok(texture) = gtk::gdk::Texture::from_bytes(&glib::Bytes::from_owned(jpeg)) else { return };
        let width = self.state.borrow().config.ui.width.max(360) as f32 - 48.0;
        self.shot_thumb.set_paintable(shrink(&texture, 96.0, 40.0).as_ref());
        self.shot_large.set_paintable(shrink(&texture, width, 340.0).as_ref());
        self.shot_btn.set_visible(true);
    }

    fn clear_shot(&self) {
        self.shot_btn.set_visible(false);
        self.shot_rev.set_reveal_child(false);
        self.shot_thumb.set_paintable(gtk::gdk::Paintable::NONE);
        self.shot_large.set_paintable(gtk::gdk::Paintable::NONE);
    }

    /// Tells the tray icon what its menu should offer.
    fn sync_tray(&self) {
        let want = {
            let st = self.state.borrow();
            st.config.ui.tray.then(|| TrayState {
                visible: self.win().is_visible() && !self.collapsed.get(),
                undetectable: st.config.privacy.hide_from_screen_share,
                session: st.listening || st.paused,
                paused: st.paused,
            })
        };
        self.tray.send_if_modified(|now| std::mem::replace(now, want) != want);
    }

    /// Empties the overlay for another session, with its lines if it has any.
    fn reset_session(self: &Rc<Self>, lines: Vec<Utterance>) {
        self.show_lines(Lines::Last);
        let show = !lines.is_empty();
        let listening = {
            let mut st = self.state.borrow_mut();
            st.lines = lines;
            st.answer_text.clear();
            st.rendered.clear();
            st.answering = false;
            st.draft = None;
            st.session_start = Instant::now();
            st.listening
        };
        self.render_lines();
        while let Some(child) = self.answer_body.first_child() {
            self.answer_body.remove(&child);
        }
        self.clear_shot();
        self.forget_answers();
        self.answer_rev.set_reveal_child(false);
        self.transcript_btn.set_visible(show);
        self.transcript_rev.set_reveal_child(show || listening);
        self.refresh_status();
    }

    fn render_lines(&self) {
        while let Some(child) = self.transcript_box.first_child() {
            self.transcript_box.remove(&child);
        }
        let st = self.state.borrow();
        let showing = self.showing.get();
        self.transcript_box.set_spacing(if showing == Lines::Questions { 8 } else { 1 });
        if showing == Lines::Questions {
            let asked = questions_in(&st.lines);
            for q in &asked {
                self.transcript_box.append(&question_widget(q));
            }
            self.transcript_title.set_text(&format!("Questions asked · {}", asked.len()));
            return;
        }
        let full = showing == Lines::All;
        let from = if full { 0 } else { st.lines.len().saturating_sub(TRANSCRIPT_LINES) };
        for u in &st.lines[from..] {
            self.transcript_box.append(&line_widget(u, full));
        }
        self.transcript_title.set_text(&format!("Transcript · {} lines", st.lines.len()));
    }

    /// Coalesces streamed deltas into one re-render per ~60 ms.
    fn schedule_render(self: &Rc<Self>) {
        if self.render_pending.replace(true) {
            return;
        }
        let u = self.clone();
        glib::timeout_add_local_once(Duration::from_millis(60), move || {
            u.render_pending.set(false);
            u.render_answer();
        });
    }

    /// Re-renders the answer, keeping widgets for blocks that haven't changed.
    fn render_answer(&self) {
        let text = self.state.borrow().answer_text.clone();
        if text.is_empty() {
            // Nothing streamed (an error or a cancel): drop the "…" placeholder.
            if self.state.borrow().rendered.is_empty() {
                while let Some(child) = self.answer_body.first_child() {
                    self.answer_body.remove(&child);
                }
            }
            return;
        }
        let blocks = markdown::to_blocks(&text);
        let mut st = self.state.borrow_mut();
        if st.rendered.is_empty() {
            while let Some(child) = self.answer_body.first_child() {
                self.answer_body.remove(&child);
            }
        }
        let keep = st.rendered.iter().zip(&blocks).take_while(|((old, _), new)| old == *new).count();
        for (_, w) in st.rendered.drain(keep..) {
            self.answer_body.remove(&w);
        }
        // Remove trailing notices added after a previous render.
        let mut extra = self.answer_body.last_child();
        let kept: Vec<gtk::Widget> = st.rendered.iter().map(|(_, w)| w.clone()).collect();
        while let Some(w) = extra {
            if kept.contains(&w) {
                break;
            }
            extra = w.prev_sibling();
            self.answer_body.remove(&w);
        }
        for b in blocks.into_iter().skip(keep) {
            let w = block_widget(&b);
            self.answer_body.append(&w);
            st.rendered.push((b, w));
        }
    }

    /// Handles a command from the command line. Returns text to print for
    /// `status`.
    pub fn dispatch(self: &Rc<Self>, command: Command, background: bool) -> Option<String> {
        match command {
            Command::Toggle => {
                if background {
                    return None;
                }
                if self.win().is_visible() && !self.collapsed.get() {
                    self.hide();
                } else {
                    self.show();
                }
            }
            Command::Show => self.show(),
            Command::Hide => self.hide(),
            Command::Assist => self.act(Action::Assist, ScreenUse::Auto),
            Command::Ask(Some(q)) => self.act(Action::Ask(q), ScreenUse::Auto),
            Command::Ask(None) => self.open_ask(),
            Command::Screen { region, question } => {
                self.act(Action::Screen(question), if region { ScreenUse::Region } else { ScreenUse::Monitor })
            }
            Command::Listen(sw) => self.send(EngineCmd::Listen(sw)),
            Command::Voice(sw) => self.voice(sw),
            Command::Pause(sw) => self.send(EngineCmd::Pause(sw)),
            Command::Resume(id) => self.send(EngineCmd::Resume(id)),
            Command::Transcript(sw) => self.show_lines(self.switched(Lines::All, sw)),
            Command::Live(sw) => self.set_live(sw),
            Command::Questions(sw) => self.show_lines(self.switched(Lines::Questions, sw)),
            Command::Palette => self.toggle_palette(),
            Command::Retry => {
                self.show();
                self.send(EngineCmd::Retry);
            }
            Command::Notes => self.act(Action::Notes, ScreenUse::No),
            Command::Say => self.act(Action::Say, ScreenUse::Auto),
            Command::FollowUps => self.act(Action::FollowUps, ScreenUse::No),
            Command::Recap => self.act(Action::Recap, ScreenUse::No),
            Command::Move(d) => {
                let (dx, dy) = match d {
                    Direction::Up => (0, -40),
                    Direction::Down => (0, 40),
                    Direction::Left => (-40, 0),
                    Direction::Right => (40, 0),
                };
                self.nudge(dx, dy);
            }
            Command::Scroll(d) => self.scroll(d),
            Command::Reasoning(sw) => self.send(EngineCmd::SetReasoning(sw)),
            Command::Model(r) => self.send(EngineCmd::SetModel(r)),
            Command::Models => {
                let st = self.state.borrow();
                let mut out = String::new();
                for p in &st.menu {
                    let mut marks = Vec::new();
                    if p.reference == st.fast_ref {
                        marks.push("fast");
                    }
                    if p.reference == st.reasoning_ref {
                        marks.push("reasoning");
                    }
                    if !p.vision {
                        marks.push("text only");
                    }
                    let marks = if marks.is_empty() { String::new() } else { format!("  [{}]", marks.join(", ")) };
                    out.push_str(&format!("{}\t{}{}\n", p.reference, p.label, marks));
                }
                return Some(out);
            }
            Command::Attach(files) => self.attach(files.into_iter().map(PathBuf::from).collect(), false),
            Command::Detach(name) => self.send(EngineCmd::Detach(match name {
                Some(n) => Detach::Name(n),
                None => Detach::All,
            })),
            Command::Clear => self.send(EngineCmd::Clear),
            Command::Stop => self.send(EngineCmd::StopAnswer),
            Command::Mode(m) => self.send(EngineCmd::SetMode(m)),
            Command::Settings => self.open_dashboard(Some("settings")),
            Command::Detectable(sw) => self.set_detectable(sw),
            Command::ClickThrough(sw) => self.set_click_through(sw, true),
            Command::Panic => self.panic(),
            Command::Personality(name) => {
                let list = omarchly_core::prompts::all_personalities(&paths::load_personalities());
                match list.iter().find(|p| p.name == name || p.label.eq_ignore_ascii_case(&name)) {
                    Some(p) => {
                        self.set_personality(p);
                        self.render_styles();
                    }
                    None => {
                        let names: Vec<&str> = list.iter().map(|p| p.name.as_str()).collect();
                        self.notify(&format!("No answer style '{name}'. Styles: {}", names.join(", ")), true);
                    }
                }
            }
            Command::Humanize(sw) => self.set_humanize(sw),
            Command::WebSearch(sw) => self.set_web_search(sw),
            Command::Dashboard(page) => self.open_dashboard(page.as_deref()),
            Command::Reload => {
                self.send(EngineCmd::Reload);
                self.apply_theme(true);
            }
            Command::Status => {
                let st = self.state.borrow();
                let (answers, answers_showing) = self.answer_count(!st.answer_text.trim().is_empty());
                let status = serde_json::json!({
                    "running": true,
                    "visible": self.win().is_visible(),
                    "private": self.private.get(),
                    "avoid_focus": self.leaves_keys(),
                    "has_keyboard": self.win().is_active(),
                    "live_answers": st.config.assistant.auto_assist,
                    "click_through": self.click_through.get(),
                    "screen_captures": self.screen_captures.get(),
                    "capture_plugin": hyprland::capture_plugin_loaded(),
                    "listening": st.listening,
                    "paused": st.paused,
                    "answering": st.answering,
                    "answers": answers,
                    "answers_showing": answers_showing,
                    "dictating": self.voice_active.get(),
                    "mode": st.mode,
                    "reasoning": st.reasoning,
                    "humanize": st.config.assistant.humanize,
                    "web_search": st.config.assistant.web_search,
                    "model": if st.reasoning { &st.reasoning_ref } else { &st.fast_ref },
                    "attachments": st.attachments.iter().map(|a| a.name.clone()).collect::<Vec<_>>(),
                    "transcript_lines": st.lines.len(),
                    "session_seconds": st.session_start.elapsed().as_secs(),
                    "last_session_file": st.last_session,
                    "transcription": st.config.transcription.provider != SttProvider::Off,
                });
                return Some(format!("{status}\n"));
            }
            Command::Quit => self.quit(),
        }
        None
    }

    pub fn quit(self: &Rc<Self>) {
        if self.voice_active.get() {
            self.voice(Switch::Off);
        }
        if let Some(d) = self.dash() {
            d.save_notes_now();
        }
        let (ack_tx, ack_rx) = async_channel::bounded(1);
        self.send(EngineCmd::Quit(ack_tx));
        let app = self.app.clone();
        glib::spawn_future_local(async move {
            let wait = async {
                let _ = ack_rx.recv().await;
            };
            let timeout = glib::timeout_future(Duration::from_secs(3));
            futures_util::future::select(Box::pin(wait), Box::pin(timeout)).await;
            app.quit();
        });
    }
}

/// The picture, no larger than this and never blown up.
fn shrink(texture: &gtk::gdk::Texture, max_w: f32, max_h: f32) -> Option<gtk::gdk::Paintable> {
    let (w, h) = (texture.width() as f32, texture.height() as f32);
    let scale = (max_w / w).min(max_h / h).min(1.0);
    let (w, h) = ((w * scale).max(1.0), (h * scale).max(1.0));
    let snapshot = gtk::Snapshot::new();
    snapshot.append_scaled_texture(texture, gtk::gsk::ScalingFilter::Trilinear, &gtk::graphene::Rect::new(0.0, 0.0, w, h));
    snapshot.to_paintable(Some(&gtk::graphene::Size::new(w, h)))
}

impl Movable for Ui {
    fn window(&self) -> gtk::ApplicationWindow {
        self.win()
    }

    fn is_layer(&self) -> bool {
        self.layer.get()
    }

    fn monitor(&self) -> Option<gtk::gdk::Monitor> {
        self.private_monitor()
    }

    fn stay_on(&self, monitor: &gtk::gdk::Monitor) {
        self.private_screen.replace(Some(monitor.clone()));
    }

    fn margins(&self) -> Option<(i32, i32)> {
        let (_, _, w, h) = screen_of(&self.private_monitor()?);
        Some(layer_shell::overlay_margins(w, h, self.overlay_width(), self.private_offset.get()))
    }

    fn set_margins(&self, margins: (i32, i32)) {
        let Some(mon) = self.private_monitor() else { return };
        let (_, _, w, h) = screen_of(&mon);
        self.private_offset.set(layer_shell::offset_of(w, h, self.overlay_width(), margins));
        self.place_private();
        self.win().queue_draw();
    }

    fn origin(&self, monitor: &gtk::gdk::Monitor) -> (i32, i32) {
        let (x, y, ..) = screen_of(monitor);
        let (left, top) = monitor.connector().map(|name| hyprland::bars(&name)).unwrap_or_default();
        (x + left, y + top)
    }

    fn put_on_screen(&self, monitor: &gtk::gdk::Monitor, margins: (i32, i32)) {
        let w = self.win();
        let new = screen_of(monitor);
        let width = self.overlay_width();
        self.private_offset.set(layer_shell::offset_of(new.2, new.3, width, margins));
        self.private_screen.replace(Some(monitor.clone()));
        self.place_private();
        // Hyprland gives the keyboard to a layer surface that appears. Keep
        // it if the overlay had it (the key may be held down), and leave it
        // with the app that has it otherwise.
        let typing = w.is_active();
        if !typing {
            layer_shell::set_keyboard(&w, layer_shell::Keyboard::Never);
        }
        layer_shell::set_monitor(&w, Some(monitor));
        let resting = self.resting();
        glib::timeout_add_local_once(Duration::from_millis(300), move || {
            if !typing {
                layer_shell::set_keyboard(&w, resting);
            } else if w.is_visible() && !w.is_active() {
                layer_shell::set_keyboard(&w, layer_shell::Keyboard::Exclusive);
            }
        });
    }
}

fn markup_label(markup: &str, classes: &[&str]) -> gtk::Label {
    let l = gtk::Label::new(None);
    l.set_markup(markup);
    l.set_xalign(0.0);
    wrap(&l);
    l.set_selectable(true);
    l.set_focus_on_click(false);
    for c in classes {
        l.add_css_class(c);
    }
    l
}

/// Code in a box with its language and a Copy button.
fn code_box(lang: &str, code: &str) -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 2);
    b.add_css_class("md-code");
    let head = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    let lang_l = label(if lang.is_empty() { "code" } else { lang }, &["md-code-lang"]);
    lang_l.set_hexpand(true);
    let copy = gtk::Button::with_label("Copy");
    copy.set_focus_on_click(false);
    let text = code.to_string();
    copy.connect_clicked(move |btn| btn.clipboard().set_text(&text));
    head.append(&lang_l);
    head.append(&copy);
    let code_l = pictures::code_label(lang, code);
    code_l.set_xalign(0.0);
    code_l.set_selectable(true);
    code_l.set_focus_on_click(false);
    code_l.add_css_class("code");
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Automatic)
        .vscrollbar_policy(gtk::PolicyType::Never)
        .child(&code_l)
        .build();
    b.append(&head);
    b.append(&scroll);
    b
}

fn block_widget(block: &Block) -> gtk::Widget {
    match block {
        Block::Heading { level, markup } => markup_label(markup, &[&format!("md-h{}", level.min(&4))]).upcast(),
        Block::Paragraph { markup } => markup_label(markup, &[]).upcast(),
        Block::Quote { markup } => markup_label(markup, &["md-quote"]).upcast(),
        Block::ListItem { depth, marker, markup } => {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            row.set_margin_start(14 * (*depth as i32));
            let m = label(marker, &[]);
            m.set_valign(gtk::Align::Start);
            row.append(&m);
            let body = markup_label(markup, &[]);
            body.set_hexpand(true);
            row.append(&body);
            row.upcast()
        }
        Block::Code { lang, code } => code_box(lang, code).upcast(),
        Block::Diagram { source } => pictures::picture(Kind::Diagram, source, code_box("mermaid", source)),
        Block::Formula { tex } => {
            let plain = label(tex, &["code"]);
            wrap(&plain);
            pictures::picture(Kind::Formula, tex, plain)
        }
        Block::Table { rows } => {
            let grid = gtk::Grid::builder().column_spacing(2).row_spacing(2).build();
            grid.add_css_class("md-table");
            for (r, cells) in rows.iter().enumerate() {
                for (c, cell) in cells.iter().enumerate() {
                    let l = markup_label(cell, if r == 0 { &["head"] } else { &[] });
                    grid.attach(&l, c as i32, r as i32, 1, 1);
                }
            }
            let scroll = gtk::ScrolledWindow::builder()
                .hscrollbar_policy(gtk::PolicyType::Automatic)
                .vscrollbar_policy(gtk::PolicyType::Never)
                .propagate_natural_height(true)
                .child(&grid)
                .build();
            scroll.upcast()
        }
        Block::Rule => gtk::Separator::new(gtk::Orientation::Horizontal).upcast(),
        Block::Links { label: what, links } => {
            let row = gtk::FlowBox::builder().selection_mode(gtk::SelectionMode::None).column_spacing(2).max_children_per_line(4).halign(gtk::Align::Start).build();
            row.add_css_class("md-links");
            if !what.is_empty() {
                row.append(&label(what, &["muted"]));
            }
            for (text, url) in links {
                // The text is markup already.
                let l = gtk::Label::new(None);
                l.set_markup(text);
                l.set_ellipsize(gtk::pango::EllipsizeMode::End);
                l.set_max_width_chars(32);
                let b = gtk::LinkButton::builder().uri(url).child(&l).tooltip_text(url).build();
                b.set_focus_on_click(false);
                row.append(&b);
            }
            // The buttons take the keyboard focus, not the boxes around them.
            let mut child = row.first_child();
            while let Some(c) = child {
                c.set_focusable(false);
                child = c.next_sibling();
            }
            row.upcast()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gtk::gdk::{Key, ModifierType};

    #[test]
    fn ctrl_arrows_move_the_overlay_before_the_text_gets_them() {
        let ctrl = ModifierType::CONTROL_MASK;
        assert_eq!(first_key(Key::Left, ctrl), Some(FirstKey::Move(-40, 0)));
        assert_eq!(first_key(Key::Right, ctrl), Some(FirstKey::Move(40, 0)));
        assert_eq!(first_key(Key::Up, ctrl), Some(FirstKey::Move(0, -40)));
        assert_eq!(first_key(Key::Down, ctrl), Some(FirstKey::Move(0, 40)));
        assert_eq!(first_key(Key::backslash, ctrl), Some(FirstKey::Hide));
        // Caps Lock doesn't matter.
        assert_eq!(first_key(Key::Left, ctrl | ModifierType::LOCK_MASK), Some(FirstKey::Move(-40, 0)));
    }

    #[test]
    fn other_keys_still_reach_the_text() {
        let (ctrl, shift) = (ModifierType::CONTROL_MASK, ModifierType::SHIFT_MASK);
        for (key, mods) in [
            (Key::Left, ModifierType::empty()),
            (Key::Right, shift),
            (Key::Left, ctrl | shift),
            (Key::Up, ctrl | shift),
            (Key::bar, ctrl | shift),
            (Key::Left, ctrl | ModifierType::ALT_MASK),
            (Key::a, ctrl),
            (Key::Escape, ModifierType::empty()),
        ] {
            assert_eq!(first_key(key, mods), None, "{key:?} {mods:?}");
        }
    }
}
