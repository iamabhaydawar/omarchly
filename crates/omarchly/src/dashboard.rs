//! The dashboard: a normal window next to the overlay, with upcoming
//! meetings, saved sessions, the modes manager and every setting.

mod practice;

use crate::engine::{EngineCmd, SessionAsk};
use crate::drag::{screen_of, Movable};
use crate::layer_shell::Edge;
use crate::ui::{markdown_box, open_path};
use crate::updates::{self, Found};
use crate::{hyprland, layer_shell, paths};
use gtk::glib;
use gtk::prelude::*;
use omarchly_core::calendar::{self, Meeting};
use omarchly_core::cli::Switch;
use omarchly_core::config::{Config, CustomMode, NotificationPrivacy, NoteSection, Secrets, ShareAction};
use omarchly_core::effort::{self, Use};
use omarchly_core::keybinds::{self, Mods};
use omarchly_core::mail;
use omarchly_core::models::{self, Profile, Provider, ProviderInfo, ALL_PROVIDERS};
use omarchly_core::prompts::{self, Mode};
use omarchly_core::session::{duration_badge, SessionRecord};
use omarchly_core::people::Lookup;
use omarchly_core::theme::{self, Palette};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;

const THEMES: [(&str, &str); 3] = [("omarchy", "Omarchy theme"), ("dark", "Dark"), ("light", "Light")];
const KEEP: [(u32, &str); 6] = [(0, "Forever"), (7, "7 days"), (14, "14 days"), (30, "30 days"), (90, "90 days"), (365, "1 year")];
const STT: [(&str, &str); 6] = [
    ("groq", "Groq (fast, free tier)"),
    ("openai", "OpenAI"),
    ("openai-compatible", "OpenAI-style server"),
    ("whisper-cpp", "whisper.cpp (local, offline)"),
    ("tinyasr", "tinyasr (this computer, offline)"),
    ("off", "Off"),
];
/// The providers Settings has a key field for: every one that takes a key,
/// so a provider added to the registry gets its field on its own.
fn key_providers() -> Vec<Provider> {
    let mut probe = Secrets::default();
    ALL_PROVIDERS.into_iter().filter(|p| p.key_slot(&mut probe).is_some()).collect()
}

fn key_label(p: Provider) -> String {
    match p {
        Provider::Anthropic => "Anthropic (Claude)".into(),
        Provider::Xai => "xAI (Grok)".into(),
        Provider::Gemini => "Google (Gemini)".into(),
        Provider::Groq => "Groq (chat, transcription)".into(),
        Provider::Custom => "Custom server".into(),
        p => p.label().into(),
    }
}
const LANGS: [(&str, &str); 36] = [
    ("", "Detect automatically"),
    ("en", "English"),
    ("hi", "Hindi"),
    ("es", "Spanish"),
    ("fr", "French"),
    ("de", "German"),
    ("it", "Italian"),
    ("pt", "Portuguese"),
    ("nl", "Dutch"),
    ("pl", "Polish"),
    ("da", "Danish"),
    ("fi", "Finnish"),
    ("no", "Norwegian"),
    ("sv", "Swedish"),
    ("ru", "Russian"),
    ("uk", "Ukrainian"),
    ("tr", "Turkish"),
    ("ar", "Arabic"),
    ("ur", "Urdu"),
    ("bn", "Bengali"),
    ("ta", "Tamil"),
    ("te", "Telugu"),
    ("mr", "Marathi"),
    ("gu", "Gujarati"),
    ("pa", "Punjabi"),
    ("zh", "Chinese"),
    ("ja", "Japanese"),
    ("ko", "Korean"),
    ("id", "Indonesian"),
    ("vi", "Vietnamese"),
    ("th", "Thai"),
    ("he", "Hebrew"),
    ("el", "Greek"),
    ("cs", "Czech"),
    ("ro", "Romanian"),
    ("hu", "Hungarian"),
];
/// Settings pages: (id, sidebar label).
pub const PAGES: [(&str, &str); 8] = [
    ("general", "General"),
    ("calendar", "Calendar"),
    ("keybinds", "Keybinds"),
    ("profile", "Profile"),
    ("privacy", "Privacy & data"),
    ("language", "Language"),
    ("models", "Models & keys"),
    ("experimental", "Experimental"),
];
/// Labels for `NotificationPrivacy::ALL`.
const NOTIFY: [&str; 4] = ["Automatic", "Show the meeting", "Hide the meeting", "No reminders"];

/// A notes-template row: (row, title, instructions).
/// A notes-template card: the card, its title, its instructions.
type SectionRow = (gtk::Box, gtk::Entry, gtk::TextView);
/// An audio device: (PipeWire name, description).
type Device = (String, String);
type ActionFn = Rc<dyn Fn(&str)>;

struct DashState {
    config: Config,
    modes: Vec<Mode>,
    mode: String,
    listening: bool,
    menu: Vec<Profile>,
    providers: Vec<ProviderInfo>,
    fast_ref: String,
    reasoning_ref: String,
    meetings: Vec<Meeting>,
    /// The last 90 days' meetings, for "previous meetings" with someone.
    past: Vec<Meeting>,
    /// Briefs by meeting id (as they're written), and which are being written.
    briefs: std::collections::HashMap<String, String>,
    briefs_writing: std::collections::HashSet<String>,
    /// Meetings whose people are being looked up.
    looking_up: std::collections::HashSet<String>,
    brief_errors: std::collections::HashMap<String, String>,
    /// The meeting page's meeting.
    open_meeting: Option<String>,
    linked: bool,
    meetings_error: Option<String>,
    sessions: Vec<SessionRecord>,
    current: Option<SessionRecord>,
    /// The mode being edited (its name), None for a new one.
    editing: Option<String>,
    mic_devices: Vec<(String, String)>,
    sys_devices: Vec<(String, String)>,
    reply_text: String,
    /// The question across sessions showing on the home page.
    history_q: Option<String>,
    /// Only sessions with this person: (email, name).
    person: Option<(String, String)>,
}

type Dragged = ((i32, i32), Option<gtk::gdk::Monitor>);

/// The effort and fast mode controls showing, and what they were made for.
#[derive(Default)]
struct Tuned {
    sign: String,
    efforts: Vec<(gtk::DropDown, Provider, Use, Vec<String>)>,
    fast: Vec<(gtk::Switch, Provider)>,
}

/// Notes open for editing, and the save that's coming up.
struct NotesEdit {
    id: String,
    timer: Option<glib::SourceId>,
}

pub struct Dashboard {
    pub window: gtk::ApplicationWindow,
    /// A private layer surface (undetectable mode) rather than a window.
    pub private: bool,
    /// Where a private one was dragged to, until it is hidden: its margins,
    /// and its monitor if that changed.
    dragged: RefCell<Option<Dragged>>,
    cmd: async_channel::Sender<EngineCmd>,
    css: gtk::CssProvider,
    mark: gtk::DrawingArea,
    mark_colors: Rc<Cell<(gtk::gdk::RGBA, gtk::gdk::RGBA)>>,
    nav: RefCell<Vec<(String, gtk::Button)>>,
    stack: gtk::Stack,
    settings_stack: gtk::Stack,
    toast: gtk::Label,
    toast_rev: gtk::Revealer,
    toast_gen: Rc<Cell<u64>>,

    // home
    start_btn: gtk::Button,
    home_visible: gtk::Switch,
    home_web: gtk::Switch,
    meetings_box: gtk::Box,
    /// The meeting page, rebuilt for each meeting.
    mv_box: gtk::Box,
    /// Profile > Connected accounts.
    p_accounts: gtk::Box,
    search: gtk::SearchEntry,
    sessions_box: gtk::Box,
    /// The answer to a question across sessions.
    history_box: gtk::Box,

    // session view
    sv_title: gtk::Label,
    sv_title_entry: gtk::Entry,
    sv_meta: gtk::Label,
    sv_overview: gtk::Label,
    sv_tabs: gtk::Stack,
    sv_notes: gtk::Box,
    /// The notes being edited, in `notes_edit`.
    sv_notes_text: gtk::TextView,
    sv_notes_state: gtk::Label,
    notes_edit: RefCell<Option<NotesEdit>>,
    sv_transcript: gtk::Label,
    sv_assistant: gtk::Box,
    sv_my_notes: gtk::TextView,
    sv_ask: gtk::Entry,
    sv_reply: gtk::Box,

    // modes
    modes_list: gtk::Box,
    me_name: gtk::Entry,
    me_active: gtk::Button,
    me_prompt: gtk::TextView,
    me_sections: gtk::Box,
    me_section_rows: RefCell<Vec<SectionRow>>,
    /// Shown instead of the cards when the template was removed.
    me_sections_empty: gtk::Box,
    me_remove_template: gtk::Button,
    me_files: gtk::Box,
    me_delete: gtk::Button,

    // general
    g_update: gtk::Label,
    g_update_btn: gtk::Button,
    g_visible: gtk::Switch,
    g_chat: gtk::Switch,
    g_theme: gtk::DropDown,
    g_mic: gtk::DropDown,
    g_system: gtk::DropDown,
    g_level: gtk::LevelBar,
    g_test: gtk::Button,
    g_screen: gtk::Switch,
    g_hide_all: gtk::Switch,
    g_tray: gtk::Switch,
    g_ai_speech: gtk::Switch,
    g_login: gtk::Switch,
    g_auto: gtk::Switch,
    g_humanize: gtk::Switch,
    g_notes: gtk::Switch,
    g_focus: gtk::Switch,
    g_web: gtk::Switch,
    g_idle: gtk::SpinButton,

    // calendar
    c_url: gtk::PasswordEntry,
    /// Google sign-in: who's signed in, the buttons, and the one-time setup.
    c_g_status: gtk::Label,
    c_g_signin: gtk::Button,
    c_g_signout: gtk::Button,
    c_g_setup: gtk::Expander,
    c_g_id: gtk::Entry,
    c_g_secret: gtk::PasswordEntry,
    c_status: gtk::Label,
    c_remind: gtk::SpinButton,
    c_people: gtk::Switch,
    c_days: gtk::SpinButton,
    c_list: gtk::Box,

    // keybinds
    k_rows: RefCell<Vec<(String, gtk::Entry, gtk::Button)>>,
    k_status: gtk::Label,
    capturing: RefCell<Option<String>>,

    // profile
    p_name: gtk::Entry,
    p_about: gtk::TextView,
    p_files: gtk::Box,
    /// Your own answer styles, as cards like the notes template's.
    p_styles: gtk::Box,
    p_style_rows: RefCell<Vec<SectionRow>>,

    // privacy
    x_visible: gtk::Switch,
    x_save: gtk::Switch,
    x_keep: gtk::DropDown,
    x_click: gtk::Switch,
    x_share: gtk::DropDown,
    /// The experimental privacy controls.
    x_extra: gtk::Box,
    x_notify: gtk::DropDown,
    x_log: gtk::Switch,
    x_log_keep: gtk::DropDown,

    // experimental
    e_privacy: gtk::Switch,
    e_practice: gtk::Switch,
    practice: practice::Page,

    // language
    l_stt: gtk::DropDown,
    l_out: gtk::DropDown,

    // models
    m_fast: Rc<crate::model_picker::ModelPicker>,
    m_reason: Rc<crate::model_picker::ModelPicker>,
    /// Effort and fast mode, for the models chosen above them.
    m_tuning: gtk::Box,
    m_tuned: RefCell<Tuned>,
    m_creds: gtk::Label,
    /// One key field and status line per provider that takes a key.
    m_keys: Vec<(Provider, gtk::PasswordEntry, gtk::Label)>,
    /// Status lines for Ollama and LM Studio, which take no key.
    m_local_status: Vec<(Provider, gtk::Label)>,
    m_custom_url: gtk::Entry,
    m_stt: gtk::DropDown,
    m_offline: gtk::Switch,

    suppress: Cell<bool>,
    /// "show-overlay" and "quit", handled by the overlay.
    action: RefCell<Option<ActionFn>>,
    state: RefCell<DashState>,
}

// ----- small widget helpers -----

fn label(text: &str, classes: &[&str]) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.set_xalign(0.0);
    for c in classes {
        l.add_css_class(c);
    }
    l
}

/// A Nerd Font icon in a fixed-width cell, then the text, so a column of
/// them lines up however wide each glyph is.
fn icon_text(icon: &str, text: &str) -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    let i = gtk::Label::new(Some(icon));
    i.add_css_class("icon");
    i.set_xalign(0.0);
    b.append(&i);
    b.append(&label(text, &[]));
    b
}

fn wrapped(text: &str, classes: &[&str]) -> gtk::Label {
    let l = label(text, classes);
    l.set_wrap(true);
    l.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    l
}

/// `KEEP`'s labels, plus one for a number of days set in config.toml that
/// isn't in the list.
fn keep_labels(days: u32) -> Vec<&'static str> {
    let mut v: Vec<&str> = KEEP.iter().map(|k| k.1).collect();
    if !KEEP.iter().any(|k| k.0 == days) {
        v.push("Set in config.toml");
    }
    v
}

fn dd(items: &[&str]) -> gtk::DropDown {
    let d = gtk::DropDown::from_strings(items);
    d.set_valign(gtk::Align::Center);
    d
}

fn switch() -> gtk::Switch {
    let s = gtk::Switch::new();
    s.set_valign(gtk::Align::Center);
    s
}

fn spin(min: f64, max: f64) -> gtk::SpinButton {
    let s = gtk::SpinButton::with_range(min, max, 1.0);
    s.set_valign(gtk::Align::Center);
    s
}

fn text_of(tv: &gtk::TextView) -> String {
    let b = tv.buffer();
    b.text(&b.start_iter(), &b.end_iter(), false).to_string()
}

fn editor(min_height: i32) -> gtk::TextView {
    let tv = gtk::TextView::builder().wrap_mode(gtk::WrapMode::WordChar).top_margin(6).bottom_margin(6).left_margin(6).right_margin(6).build();
    tv.set_size_request(-1, min_height);
    tv.add_css_class("editor");
    tv
}

fn clear(b: &gtk::Box) {
    while let Some(c) = b.first_child() {
        b.remove(&c);
    }
}

fn setting_row(icon: &str, title: &str, subtitle: &str, control: &impl IsA<gtk::Widget>) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    row.add_css_class("setting");
    let i = gtk::Label::new(Some(icon));
    i.add_css_class("setting-icon");
    i.set_valign(gtk::Align::Center);
    let text = gtk::Box::new(gtk::Orientation::Vertical, 2);
    text.set_hexpand(true);
    text.set_valign(gtk::Align::Center);
    text.append(&label(title, &["setting-title"]));
    if !subtitle.is_empty() {
        text.append(&wrapped(subtitle, &["muted", "small"]));
    }
    row.append(&i);
    row.append(&text);
    control.as_ref().set_valign(gtk::Align::Center);
    row.append(control.as_ref());
    row
}

fn page(title: &str, subtitle: &str) -> (gtk::ScrolledWindow, gtk::Box) {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 10);
    content.add_css_class("page");
    content.append(&label(title, &["page-title"]));
    if !subtitle.is_empty() {
        content.append(&wrapped(subtitle, &["muted"]));
    }
    let scroll = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).hexpand(true).child(&content).build();
    (scroll, content)
}

/// A pill that opens a meeting link.
fn join_button(link: &str, text: &str) -> gtk::Button {
    let join = gtk::Button::with_label(text);
    join.add_css_class("pill");
    join.add_css_class("join");
    join.set_valign(gtk::Align::Center);
    join.set_tooltip_text(Some(link));
    let link = link.to_string();
    join.connect_clicked(move |_| open_uri(&link));
    join
}

pub fn open_uri(uri: &str) {
    let _ = std::process::Command::new("xdg-open").arg(uri).spawn().map(|mut c| {
        std::thread::spawn(move || {
            let _ = c.wait();
        })
    });
}

/// Input and monitor devices from `pactl -f json list sources`:
/// (name, description).
fn audio_devices() -> (Vec<Device>, Vec<Device>) {
    let mut mics = vec![("@DEFAULT_SOURCE@".to_string(), "Default microphone".to_string())];
    let mut monitors = vec![("@DEFAULT_MONITOR@".to_string(), "Default output (everything you hear)".to_string())];
    let out = std::process::Command::new("pactl").args(["-f", "json", "list", "sources"]).output();
    if let Ok(o) = out {
        if let Ok(serde_json::Value::Array(list)) = serde_json::from_slice::<serde_json::Value>(&o.stdout) {
            for s in list {
                let name = s["name"].as_str().unwrap_or("").to_string();
                if name.is_empty() {
                    continue;
                }
                let desc = s["description"].as_str().unwrap_or(&name).to_string();
                if name.ends_with(".monitor") {
                    monitors.push((name, desc));
                } else {
                    mics.push((name, desc));
                }
            }
        }
    }
    (mics, monitors)
}

fn day_label(unix: i64) -> String {
    let Ok(dt) = glib::DateTime::from_unix_local(unix) else { return "Earlier".into() };
    let Ok(now) = glib::DateTime::now_local() else { return String::new() };
    let days_ago = {
        let a = (now.year(), now.day_of_year());
        let b = (dt.year(), dt.day_of_year());
        if a.0 == b.0 {
            a.1 - b.1
        } else {
            99
        }
    };
    match days_ago {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        _ => dt.format("%a, %b %-d").map(|s| s.to_string()).unwrap_or_default(),
    }
}

/// "Thu 10 Dec, 10:00", for earlier meetings.
fn day_clock(unix: i64) -> String {
    glib::DateTime::from_unix_local(unix).ok().and_then(|d| d.format("%a %d %b, %H:%M").ok()).map(|s| s.to_string()).unwrap_or_default()
}

fn clock(unix: i64) -> String {
    glib::DateTime::from_unix_local(unix).ok().and_then(|d| d.format("%H:%M").ok()).map(|s| s.to_string()).unwrap_or_default()
}

impl Dashboard {
    /// `private`: open as a layer surface in the middle of the screen, out
    /// of the dock and window lists (see `layer_shell`). Escape closes it.
    pub fn new(app: &gtk::Application, cmd: async_channel::Sender<EngineCmd>, private: bool) -> Rc<Dashboard> {
        // No taller than fits on the smallest screen, with its bar.
        let screens = gtk::gdk::Display::default().map(|d| d.monitors().iter::<gtk::gdk::Monitor>().flatten().map(|m| m.geometry().height()).min());
        let height = screens.flatten().map_or(740, |h| (h - 60).clamp(400, 740));
        let window = gtk::ApplicationWindow::builder()
            .application(app)
            .title(omarchly_core::DASHBOARD_TITLE)
            .default_width(1060)
            .default_height(height)
            .css_classes(["omarchly-dashboard"])
            .build();
        window.set_hide_on_close(true);
        if private {
            crate::layer_shell::init(&window, crate::layer_shell::PRIVATE_NAMESPACE, crate::layer_shell::Layer::Top, crate::layer_shell::Keyboard::OnDemand);
            crate::layer_shell::ignore_bars(&window);
            // A layer surface has no title bar to close it from.
            let keys = gtk::EventControllerKey::new();
            let w = window.clone();
            keys.connect_key_pressed(move |_, key, _, _| {
                if key == gtk::gdk::Key::Escape {
                    w.set_visible(false);
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
            window.add_controller(keys);
        }
        let css = gtk::CssProvider::new();
        if let Some(display) = gtk::gdk::Display::default() {
            gtk::style_context_add_provider_for_display(&display, &css, gtk::STYLE_PROVIDER_PRIORITY_USER + 1);
        }
        let entry = |ph: &str| gtk::Entry::builder().placeholder_text(ph).hexpand(true).build();
        let key = || gtk::PasswordEntry::builder().show_peek_icon(true).hexpand(true).build();
        let lang_names: Vec<&str> = LANGS.iter().map(|(_, n)| *n).collect();
        let mut out_names = vec!["Match the conversation"];
        out_names.extend(LANGS.iter().skip(1).map(|(_, n)| *n));

        let d = Rc::new(Dashboard {
            window,
            private,
            dragged: RefCell::new(None),
            cmd,
            css,
            nav: RefCell::new(Vec::new()),
            stack: gtk::Stack::builder().transition_type(gtk::StackTransitionType::Crossfade).transition_duration(120).hexpand(true).build(),
            settings_stack: gtk::Stack::builder().hexpand(true).vexpand(true).build(),
            toast: label("", &["toast"]),
            mark: gtk::DrawingArea::new(),
            mark_colors: Rc::new(Cell::new((gtk::gdk::RGBA::WHITE, gtk::gdk::RGBA::WHITE))),
            toast_rev: gtk::Revealer::builder().transition_type(gtk::RevealerTransitionType::SlideUp).halign(gtk::Align::Center).valign(gtk::Align::End).margin_bottom(16).build(),
            toast_gen: Rc::new(Cell::new(0)),
            start_btn: gtk::Button::with_label("Start session"),
            home_visible: switch(),
            home_web: switch(),
            meetings_box: gtk::Box::new(gtk::Orientation::Vertical, 6),
            mv_box: gtk::Box::new(gtk::Orientation::Vertical, 12),
            p_accounts: gtk::Box::new(gtk::Orientation::Vertical, 6),
            search: gtk::SearchEntry::builder().placeholder_text("Search sessions and people, or ask about all of them").hexpand(true).build(),
            sessions_box: gtk::Box::new(gtk::Orientation::Vertical, 2),
            history_box: gtk::Box::new(gtk::Orientation::Vertical, 6),
            sv_title: label("", &["page-title"]),
            sv_title_entry: entry("Session title"),
            sv_meta: label("", &["muted"]),
            sv_overview: wrapped("", &[]),
            sv_tabs: gtk::Stack::builder().vexpand(true).build(),
            sv_notes: gtk::Box::new(gtk::Orientation::Vertical, 6),
            sv_notes_text: editor(320),
            sv_notes_state: label("", &["muted", "small"]),
            notes_edit: RefCell::new(None),
            sv_transcript: wrapped("", &[]),
            sv_assistant: gtk::Box::new(gtk::Orientation::Vertical, 10),
            sv_my_notes: editor(220),
            sv_ask: entry("Ask about this meeting…"),
            sv_reply: gtk::Box::new(gtk::Orientation::Vertical, 6),
            modes_list: gtk::Box::new(gtk::Orientation::Vertical, 2),
            me_name: entry("Mode name"),
            me_active: gtk::Button::with_label("Set active"),
            me_prompt: editor(150),
            me_sections: gtk::Box::new(gtk::Orientation::Vertical, 6),
            me_section_rows: RefCell::new(Vec::new()),
            me_sections_empty: gtk::Box::new(gtk::Orientation::Vertical, 6),
            me_remove_template: gtk::Button::with_label("Remove template"),
            me_files: gtk::Box::new(gtk::Orientation::Vertical, 4),
            me_delete: gtk::Button::with_label("Delete mode"),
            g_update: wrapped("", &["muted", "small"]),
            g_update_btn: gtk::Button::with_label("Check for updates"),
            g_visible: switch(),
            g_chat: switch(),
            g_theme: dd(&THEMES.map(|t| t.1)),
            g_mic: dd(&["Default microphone"]),
            g_system: dd(&["Default output"]),
            g_level: gtk::LevelBar::for_interval(0.0, 1.0),
            g_test: gtk::Button::with_label("Test microphone"),
            g_screen: switch(),
            g_hide_all: switch(),
            g_tray: switch(),
            g_ai_speech: switch(),
            g_login: switch(),
            g_auto: switch(),
            g_humanize: switch(),
            g_notes: switch(),
            g_focus: switch(),
            g_web: switch(),
            g_idle: spin(0.0, 240.0),
            c_url: key(),
            c_g_status: wrapped("", &["muted"]),
            c_g_signin: gtk::Button::with_label("\u{f1a0}  Sign in with Google"),
            c_g_signout: gtk::Button::with_label("Sign out"),
            c_g_setup: gtk::Expander::new(Some("One-time setup (about 5 minutes)")),
            c_g_id: gtk::Entry::builder().placeholder_text("Client ID (…apps.googleusercontent.com)").hexpand(true).build(),
            c_g_secret: key(),
            c_status: wrapped("", &["muted"]),
            c_remind: spin(0.0, 60.0),
            c_people: switch(),
            c_days: spin(1.0, 60.0),
            c_list: gtk::Box::new(gtk::Orientation::Vertical, 6),
            k_rows: RefCell::new(Vec::new()),
            k_status: wrapped("", &["muted", "small"]),
            capturing: RefCell::new(None),
            p_name: entry("Your name"),
            p_about: editor(140),
            p_files: gtk::Box::new(gtk::Orientation::Vertical, 4),
            p_styles: gtk::Box::new(gtk::Orientation::Vertical, 6),
            p_style_rows: RefCell::new(Vec::new()),
            x_visible: switch(),
            x_save: switch(),
            x_keep: dd(&KEEP.map(|k| k.1)),
            x_click: switch(),
            x_share: dd(&["Keep as it is", "Shrink to the bar", "Hide until it ends"]),
            x_extra: gtk::Box::new(gtk::Orientation::Vertical, 10),
            x_notify: dd(&NOTIFY),
            x_log: switch(),
            x_log_keep: dd(&KEEP.map(|k| k.1)),
            e_privacy: switch(),
            e_practice: switch(),
            practice: practice::Page::new(),
            l_stt: dd(&lang_names),
            l_out: dd(&out_names),
            m_fast: crate::model_picker::ModelPicker::new(36),
            m_reason: crate::model_picker::ModelPicker::new(36),
            m_tuning: gtk::Box::new(gtk::Orientation::Vertical, 10),
            m_tuned: RefCell::default(),
            m_creds: wrapped("", &["muted", "small", "mono"]),
            m_keys: key_providers().into_iter().map(|p| (p, key(), label("", &["muted", "small"]))).collect(),
            m_local_status: ALL_PROVIDERS.into_iter().filter(|p| p.is_local()).map(|p| (p, label("", &["muted", "small"]))).collect(),
            m_custom_url: entry("http://host:8000/v1 (vLLM, llama.cpp, a company proxy)"),
            m_stt: dd(&STT.map(|s| s.1)),
            m_offline: switch(),
            suppress: Cell::new(false),
            action: RefCell::new(None),
            state: RefCell::new(DashState {
                config: Config::default(),
                modes: Vec::new(),
                mode: String::new(),
                listening: false,
                menu: Vec::new(),
                providers: Vec::new(),
                fast_ref: String::new(),
                reasoning_ref: String::new(),
                meetings: Vec::new(),
                past: Vec::new(),
                briefs: Default::default(),
                briefs_writing: Default::default(),
                looking_up: Default::default(),
                brief_errors: Default::default(),
                open_meeting: None,
                linked: false,
                meetings_error: None,
                sessions: Vec::new(),
                current: None,
                editing: None,
                mic_devices: Vec::new(),
                sys_devices: Vec::new(),
                reply_text: String::new(),
                history_q: None,
                person: None,
            }),
        });
        d.build();
        d
    }

    pub fn set_action_handler(&self, f: ActionFn) {
        *self.action.borrow_mut() = Some(f);
    }

    fn act(&self, name: &str) {
        let f = self.action.borrow().clone();
        if let Some(f) = f {
            f(name);
        }
    }

    fn send(&self, cmd: EngineCmd) {
        let _ = self.cmd.try_send(cmd);
    }

    /// Saves config keys unless the widgets are being filled in.
    fn save(&self, edits: Vec<(&str, &str, String)>) {
        if self.suppress.get() {
            return;
        }
        self.send(EngineCmd::SaveConfig(edits.into_iter().map(|(s, k, v)| (s.to_string(), k.to_string(), v)).collect()));
    }

    fn toast(&self, text: &str) {
        self.toast.set_text(text);
        self.toast_rev.set_reveal_child(true);
        let gen = self.toast_gen.get().wrapping_add(1);
        self.toast_gen.set(gen);
        let rev = self.toast_rev.clone();
        let current = self.toast_gen.clone();
        glib::timeout_add_local_once(std::time::Duration::from_secs(3), move || {
            if current.get() == gen {
                rev.set_reveal_child(false);
            }
        });
    }

    fn confirm(self: &Rc<Self>, message: &str, detail: &str, action: &str, then: impl Fn() + 'static) {
        let dialog = gtk::AlertDialog::builder().message(message).detail(detail).buttons(["Cancel", action]).cancel_button(0).default_button(0).modal(true).build();
        dialog.choose(Some(&self.window), None::<&gio::Cancellable>, move |res| {
            if res == Ok(1) {
                then();
            }
        });
    }

    /// Opens the dashboard: home, modes, settings, or a settings page.
    pub fn open(self: &Rc<Self>, page: Option<&str>) {
        let page = page.unwrap_or("home");
        match page {
            "home" | "sessions" => self.go("home"),
            "modes" => self.go("modes"),
            "practice" if self.state.borrow().config.experimental.interview_practice => self.go("practice"),
            // Off: show where to turn it on.
            "practice" => self.go("experimental"),
            "settings" => self.go("general"),
            p if PAGES.iter().any(|(id, _)| *id == p) => self.go(p),
            _ => self.go("home"),
        }
        self.window.present();
    }

    /// The page showing, as `open` takes it.
    pub fn page(&self) -> String {
        match self.stack.visible_child_name().as_deref() {
            Some("settings") => self.settings_stack.visible_child_name().map(|n| n.to_string()).unwrap_or_else(|| "general".into()),
            Some("session") | Some("meeting") | None => "home".into(),
            Some(other) => other.to_string(),
        }
    }

    /// Closes the window for good and drops its stylesheet.
    pub fn destroy(&self) {
        self.stash_practice();
        self.save_notes_now();
        if let Some(display) = gtk::gdk::Display::default() {
            gtk::style_context_remove_provider_for_display(&display, &self.css);
        }
        self.window.destroy();
    }

    fn go(self: &Rc<Self>, id: &str) {
        if id != "session" {
            self.stop_editing_notes();
        }
        let settings_page = PAGES.iter().any(|(p, _)| *p == id);
        if settings_page {
            self.settings_stack.set_visible_child_name(id);
            self.stack.set_visible_child_name("settings");
            self.fill_page(id);
        } else {
            self.stack.set_visible_child_name(id);
        }
        if id == "home" {
            self.refresh_sessions();
        }
        if id == "practice" {
            self.open_practice();
        } else {
            self.practice_quiet();
        }
        if id == "modes" {
            self.render_modes_list();
            let editing = self.state.borrow().editing.clone();
            let current = self.state.borrow().mode.clone();
            self.edit_mode(Some(editing.unwrap_or(current)));
        }
        for (name, b) in self.nav.borrow().iter() {
            if name == id || ((id == "session" || id == "meeting") && name == "home") {
                b.add_css_class("selected");
            } else {
                b.remove_css_class("selected");
            }
        }
    }

    // ----- layout -----

    fn build(self: &Rc<Self>) {
        let root = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        let sidebar = gtk::Box::new(gtk::Orientation::Vertical, 2);
        sidebar.add_css_class("sidebar");
        sidebar.set_size_request(210, -1);
        let mut nav = Vec::new();
        let add_nav = |sidebar: &gtk::Box, nav: &mut Vec<(String, gtk::Button)>, id: &str, icon: &str, text: &str| {
            let b = gtk::Button::new();
            b.set_child(Some(&icon_text(icon, text)));
            sidebar.append(&b);
            nav.push((id.to_string(), b));
        };
        add_nav(&sidebar, &mut nav, "home", "\u{f015}", "Home");
        add_nav(&sidebar, &mut nav, "modes", "\u{f07c}", "Manage modes");
        add_nav(&sidebar, &mut nav, "practice", "\u{f19d}", "Interview practice");
        sidebar.append(&label("SETTINGS", &["side-title"]));
        let icons = ["\u{f013}", "\u{f073}", "\u{f11c}", "\u{f007}", "\u{f023}", "\u{f0ac}", "\u{f084}", "\u{f0c3}"];
        for ((id, text), icon) in PAGES.iter().zip(icons) {
            add_nav(&sidebar, &mut nav, id, icon, text);
        }
        let spacer = gtk::Box::new(gtk::Orientation::Vertical, 0);
        spacer.set_vexpand(true);
        sidebar.append(&spacer);
        sidebar.append(&label("SUPPORT", &["side-title"]));
        let help = gtk::Button::new();
        help.set_child(Some(&icon_text("\u{f059}", "Help and docs")));
        let overlay_btn = gtk::Button::new();
        overlay_btn.set_child(Some(&icon_text("\u{f2d0}", "Show the overlay")));
        let quit = gtk::Button::new();
        quit.set_child(Some(&icon_text("\u{f011}", "Quit Omarchly")));
        sidebar.append(&help);
        sidebar.append(&overlay_btn);
        sidebar.append(&quit);
        for (id, b) in &nav {
            let (d, id) = (self.clone(), id.clone());
            b.connect_clicked(move |_| d.go(&id));
        }
        *self.nav.borrow_mut() = nav;
        let d = self.clone();
        help.connect_clicked(move |_| match paths::source_dir() {
            Some(dir) => open_path(&dir.join("README.md")),
            None => d.toast("The README is in the folder you installed Omarchly from."),
        });
        let d = self.clone();
        overlay_btn.connect_clicked(move |_| d.act("show-overlay"));
        let d = self.clone();
        quit.connect_clicked(move |_| d.act("quit"));

        self.stack.add_named(&self.build_home(), Some("home"));
        self.stack.add_named(&self.build_session(), Some("session"));
        self.stack.add_named(&self.build_meeting(), Some("meeting"));
        self.stack.add_named(&self.build_modes(), Some("modes"));
        self.stack.add_named(&self.build_practice(), Some("practice"));
        self.settings_stack.add_named(&self.build_general(), Some("general"));
        self.settings_stack.add_named(&self.build_calendar(), Some("calendar"));
        self.settings_stack.add_named(&self.build_keybinds(), Some("keybinds"));
        self.settings_stack.add_named(&self.build_profile(), Some("profile"));
        self.settings_stack.add_named(&self.build_privacy(), Some("privacy"));
        self.settings_stack.add_named(&self.build_language(), Some("language"));
        self.settings_stack.add_named(&self.build_models(), Some("models"));
        self.settings_stack.add_named(&self.build_experimental(), Some("experimental"));
        self.stack.add_named(&self.settings_stack, Some("settings"));

        let overlay = gtk::Overlay::new();
        overlay.set_child(Some(&self.stack));
        self.toast_rev.set_child(Some(&self.toast));
        overlay.add_overlay(&self.toast_rev);
        root.append(&sidebar);
        root.append(&overlay);
        self.window.set_child(Some(&root));
        crate::drag::wire(self, &root, false);
        if self.private {
            // Opens in the middle again, where it is sure to be seen.
            let d = self.clone();
            self.window.connect_hide(move |w| {
                if d.dragged.take().is_some() {
                    layer_shell::set_anchor(w, Edge::Top, false);
                    layer_shell::set_anchor(w, Edge::Left, false);
                    layer_shell::set_margin(w, Edge::Top, 0);
                    layer_shell::set_margin(w, Edge::Left, 0);
                    layer_shell::set_monitor(w, None);
                }
            });
        }

        // Recording a shortcut takes the next key press.
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let d = self.clone();
        keys.connect_key_pressed(move |_, key, _, mods| d.on_key(key, mods));
        self.window.add_controller(keys);
        self.go("home");
    }

    fn build_home(self: &Rc<Self>) -> gtk::Widget {
        let col = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let hero = gtk::Box::new(gtk::Orientation::Vertical, 14);
        hero.add_css_class("hero");
        let top = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        self.mark.add_css_class("mark");
        self.mark.set_valign(gtk::Align::Center);
        let colors = self.mark_colors.clone();
        self.mark.set_draw_func(move |_, cr, w, h| crate::ui::draw_mark(cr, w, h, colors.get()));
        let title = label("Omarchly", &["app-title"]);
        let refresh = gtk::Button::with_label("\u{f021}");
        refresh.set_tooltip_text(Some("Refresh meetings and sessions"));
        refresh.add_css_class("pill");
        let vis = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        vis.add_css_class("card");
        vis.append(&icon_text("\u{f06e}", "Detectable"));
        vis.append(&self.home_visible);
        vis.set_valign(gtk::Align::Center);
        vis.set_tooltip_text(Some("On: Omarchly shows in screenshots, recordings and screen shares. Off (undetectable): it's a black box there."));
        let web = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        web.add_css_class("card");
        web.append(&icon_text("\u{f0ac}", "Web search"));
        web.append(&self.home_web);
        web.set_valign(gtk::Align::Center);
        web.set_tooltip_text(Some("On: every model looks things up on the internet when a question needs it. Only the search words are sent, to Exa or Parallel. Off: models answer from what they know."));
        let space = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        space.set_hexpand(true);
        self.start_btn.add_css_class("primary");
        self.start_btn.add_css_class("pill");
        top.append(&self.mark);
        top.append(&title);
        top.append(&refresh);
        top.append(&vis);
        top.append(&web);
        top.append(&space);
        top.append(&self.start_btn);
        hero.append(&top);
        hero.append(&self.meetings_box);
        col.append(&hero);

        let body = gtk::Box::new(gtk::Orientation::Vertical, 4);
        body.add_css_class("page");
        let search_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let ask = gtk::Button::with_label("Ask");
        ask.set_tooltip_text(Some("Answer this from all your saved sessions"));
        search_row.append(&self.search);
        search_row.append(&ask);
        body.append(&search_row);
        body.append(&self.history_box);
        body.append(&self.sessions_box);
        let scroll = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).child(&body).build();
        col.append(&scroll);

        let d = self.clone();
        self.start_btn.connect_clicked(move |_| {
            let listening = d.state.borrow().listening;
            if listening {
                d.send(EngineCmd::Listen(Switch::Off));
            } else {
                d.act("show-overlay");
                d.send(EngineCmd::Listen(Switch::On));
            }
        });
        let d = self.clone();
        refresh.connect_clicked(move |_| {
            d.send(EngineCmd::RefreshCalendar);
            d.refresh_sessions();
        });
        let d = self.clone();
        self.home_visible.connect_active_notify(move |s| d.save(vec![("privacy", "hide_from_screen_share", (!s.is_active()).to_string())]));
        let d = self.clone();
        self.home_web.connect_active_notify(move |s| d.save(vec![("assistant", "web_search", s.is_active().to_string())]));
        let d = self.clone();
        self.search.connect_search_changed(move |_| d.render_sessions());
        let d = self.clone();
        ask.connect_clicked(move |_| {
            let q = d.search.text().trim().to_string();
            if q.is_empty() {
                d.toast("Type a question first, such as: what did we agree on pricing?");
                d.search.grab_focus();
            } else {
                d.ask_history(&q);
            }
        });
        // Enter asks when it reads like a question; a word or two is a search.
        let d = self.clone();
        self.search.connect_activate(move |s| {
            let q = s.text().trim().to_string();
            if q.ends_with('?') || q.split_whitespace().count() > 2 {
                d.ask_history(&q);
            }
        });
        col.upcast()
    }

    fn build_session(self: &Rc<Self>) -> gtk::Widget {
        let (scroll, content) = page("", "");
        // The page() title label stays empty; the session title replaces it.
        if let Some(first) = content.first_child() {
            content.remove(&first);
        }
        let back = gtk::Button::with_label("\u{f060} All sessions");
        back.set_halign(gtk::Align::Start);
        back.add_css_class("pill");
        content.append(&back);
        let title_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        self.sv_title.set_hexpand(true);
        self.sv_title.set_wrap(true);
        self.sv_title_entry.set_visible(false);
        let rename = gtk::Button::with_label("Rename");
        title_row.append(&self.sv_title);
        title_row.append(&self.sv_title_entry);
        title_row.append(&rename);
        content.append(&title_row);
        content.append(&self.sv_meta);
        content.append(&self.sv_overview);

        let actions = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let resume = gtk::Button::with_label("\u{f04b} Resume session");
        resume.set_tooltip_text(Some("Start listening again and add to this session"));
        resume.add_css_class("primary");
        actions.append(&resume);
        let d = self.clone();
        resume.connect_clicked(move |_| {
            let Some(id) = d.state.borrow().current.as_ref().map(|r| r.id.clone()) else { return };
            d.act("show-overlay");
            d.send(EngineCmd::Resume(Some(id)));
        });
        let copy_sum = gtk::Button::with_label("Copy notes");
        let copy_tr = gtk::Button::with_label("Copy transcript");
        let email = gtk::Button::with_label("\u{f0e0} Follow-up email");
        let md = gtk::Button::with_label("Open Markdown");
        let del = gtk::Button::with_label("Delete");
        del.add_css_class("danger");
        for b in [&copy_sum, &copy_tr, &email, &md, &del] {
            actions.append(b);
        }
        content.append(&actions);

        let switcher = gtk::StackSwitcher::builder().stack(&self.sv_tabs).halign(gtk::Align::Start).build();
        content.append(&switcher);
        self.sv_tabs.add_titled(&self.sv_notes, Some("notes"), "Notes");
        self.sv_transcript.set_selectable(true);
        self.sv_tabs.add_titled(&self.sv_transcript, Some("transcript"), "Transcript");
        self.sv_tabs.add_titled(&self.sv_assistant, Some("assistant"), "Answers");
        let mine = gtk::Box::new(gtk::Orientation::Vertical, 6);
        mine.append(&wrapped("Your own notes for this session. Saved with it and included in its Markdown file.", &["muted", "small"]));
        mine.append(&self.sv_my_notes);
        let save_mine = gtk::Button::with_label("Save notes");
        save_mine.set_halign(gtk::Align::Start);
        mine.append(&save_mine);
        self.sv_tabs.add_titled(&mine, Some("mine"), "My notes");
        content.append(&self.sv_tabs);

        content.append(&label("ASK ABOUT THIS MEETING", &["side-title"]));
        let ask_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let ask_btn = gtk::Button::with_label("Ask");
        ask_row.append(&self.sv_ask);
        ask_row.append(&ask_btn);
        content.append(&ask_row);
        content.append(&self.sv_reply);

        let d = self.clone();
        back.connect_clicked(move |_| d.go("home"));
        let d = self.clone();
        rename.connect_clicked(move |_| {
            let editing = WidgetExt::is_visible(&d.sv_title_entry);
            if editing {
                d.save_title();
            } else {
                d.sv_title_entry.set_text(&d.sv_title.text());
                d.sv_title.set_visible(false);
                d.sv_title_entry.set_visible(true);
                d.sv_title_entry.grab_focus();
            }
        });
        let d = self.clone();
        self.sv_title_entry.connect_activate(move |_| d.save_title());
        let d = self.clone();
        copy_sum.connect_clicked(move |b| {
            d.save_notes_now();
            let notes = d.state.borrow().current.as_ref().and_then(|r| r.notes.clone());
            match notes {
                Some(n) => {
                    b.clipboard().set_text(&n);
                    d.toast("Notes copied.");
                }
                None => d.toast("No notes yet: open the Notes tab and write them."),
            }
        });
        let d = self.clone();
        copy_tr.connect_clicked(move |b| {
            let text = d.state.borrow().current.as_ref().map(|r| r.transcript_text()).unwrap_or_default();
            b.clipboard().set_text(&text);
            d.toast("Transcript copied.");
        });
        let d = self.clone();
        email.connect_clicked(move |_| d.session_ask(SessionAsk::Email));
        let d = self.clone();
        md.connect_clicked(move |_| {
            if let Some(r) = d.state.borrow().current.as_ref() {
                open_path(&paths::session_markdown(&r.id));
            }
        });
        let d = self.clone();
        del.connect_clicked(move |_| {
            let Some(id) = d.state.borrow().current.as_ref().map(|r| r.id.clone()) else { return };
            let d2 = d.clone();
            d.confirm("Delete this session?", "Its transcript, notes and answers are deleted from this computer. This can't be undone.", "Delete", move || {
                d2.notes_edit.take();
                paths::delete_session(&id);
                d2.send(EngineCmd::SessionsDeleted(vec![id.clone()]));
                d2.state.borrow_mut().current = None;
                d2.go("home");
                d2.toast("Session deleted.");
            });
        });
        let d = self.clone();
        save_mine.connect_clicked(move |_| {
            let text = text_of(&d.sv_my_notes);
            d.update_current(|r| r.my_notes = text.trim().to_string());
            d.toast("Notes saved.");
        });
        let d = self.clone();
        self.sv_notes_text.buffer().connect_changed(move |_| d.notes_typed());
        let d = self.clone();
        self.sv_ask.connect_activate(move |_| d.ask_current());
        let d = self.clone();
        ask_btn.connect_clicked(move |_| d.ask_current());
        scroll.upcast()
    }

    fn build_modes(self: &Rc<Self>) -> gtk::Widget {
        let root = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        let left = gtk::Box::new(gtk::Orientation::Vertical, 6);
        left.add_css_class("page");
        // A fixed column: its rows ask to expand, which would otherwise
        // split the width with the editor and squeeze the mode's name.
        left.set_size_request(260, -1);
        left.set_hexpand(false);
        let new_btn = gtk::Button::with_label("＋ New mode");
        left.append(&label("Modes", &["page-title"]));
        // A wrapping label asks for its whole text on one line, which would
        // make this column as wide as the sentence.
        let about = wrapped("A mode tells Omarchly how to help: its instructions, notes template and reference files.", &["muted", "small"]);
        about.set_max_width_chars(28);
        left.append(&about);
        left.append(&new_btn);
        left.append(&self.modes_list);
        let spacer = gtk::Box::new(gtk::Orientation::Vertical, 0);
        spacer.set_vexpand(true);
        left.append(&spacer);
        let templates = gtk::MenuButton::builder().label("Templates").build();
        let tbox = gtk::Box::new(gtk::Orientation::Vertical, 2);
        let pop = gtk::Popover::builder().child(&tbox).build();
        for t in prompts::templates() {
            let b = gtk::Button::with_label(&t.label);
            b.add_css_class("flat");
            let (d, p) = (self.clone(), pop.clone());
            b.connect_clicked(move |_| {
                p.popdown();
                d.new_from_template(&t);
            });
            tbox.append(&b);
        }
        templates.set_popover(Some(&pop));
        left.append(&templates);

        let (scroll, content) = page("", "");
        if let Some(first) = content.first_child() {
            content.remove(&first);
        }
        let head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        self.me_name.add_css_class("page-title");
        self.me_name.set_hexpand(true);
        head.append(&self.me_name);
        head.append(&self.me_active);
        content.append(&head);
        content.append(&label("Real-time prompt", &["section-title"]));
        content.append(&wrapped("Tell Omarchly how to respond during the conversation: who you are in it, what to watch for, how to answer.", &["muted", "small"]));
        content.append(&self.me_prompt);
        // As on Cluely: the template's sections as cards, with "Remove
        // template" beside the heading.
        let notes_head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let notes_title = label("Notes template", &["section-title"]);
        notes_title.set_hexpand(true);
        notes_head.append(&notes_title);
        self.me_remove_template.add_css_class("flat");
        self.me_remove_template.add_css_class("link");
        self.me_remove_template.set_valign(gtk::Align::End);
        self.me_remove_template.set_tooltip_text(Some("Remove every section: notes for this mode are then written without fixed sections"));
        notes_head.append(&self.me_remove_template);
        content.append(&notes_head);
        content.append(&wrapped("The sections of this mode's meeting notes, each with what to put in it.", &["muted", "small"]));
        content.append(&self.me_sections);
        self.me_sections_empty.append(&wrapped("No template: notes for this mode are written without fixed sections.", &["muted", "small"]));
        let use_standard = gtk::Button::with_label("Use the standard template");
        use_standard.set_halign(gtk::Align::Start);
        self.me_sections_empty.append(&use_standard);
        content.append(&self.me_sections_empty);
        let add_section = gtk::Button::with_label("＋ Add section");
        add_section.set_halign(gtk::Align::Start);
        content.append(&add_section);
        content.append(&label("Reference files", &["section-title"]));
        content.append(&wrapped("Used as context whenever this mode is active: a product sheet, pricing, an agenda, a syllabus (PDF, Word, Excel, CSV, text; up to 20 MB each). Drop files here too.", &["muted", "small"]));
        content.append(&self.me_files);
        let add_files = gtk::Button::with_label("＋ Add files");
        add_files.set_halign(gtk::Align::Start);
        content.append(&add_files);
        let bottom = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        bottom.set_margin_top(12);
        let save = gtk::Button::with_label("Save mode");
        save.add_css_class("primary");
        self.me_delete.add_css_class("danger");
        bottom.append(&save);
        bottom.append(&self.me_delete);
        content.append(&bottom);
        root.append(&left);
        root.append(&gtk::Separator::new(gtk::Orientation::Vertical));
        root.append(&scroll);

        let d = self.clone();
        new_btn.connect_clicked(move |_| d.edit_mode(None));
        let d = self.clone();
        add_section.connect_clicked(move |_| {
            let (_, title, _) = d.add_section_row("", "");
            title.grab_focus();
        });
        let d = self.clone();
        self.me_remove_template.connect_clicked(move |_| d.clear_sections());
        let d = self.clone();
        use_standard.connect_clicked(move |_| {
            d.clear_sections();
            for n in prompts::standard_notes() {
                d.add_section_row(&n.title, &n.instructions);
            }
        });
        let d = self.clone();
        save.connect_clicked(move |_| {
            if d.save_mode().is_some() {
                d.toast("Mode saved.");
            }
        });
        let d = self.clone();
        self.me_active.connect_clicked(move |_| {
            if let Some(name) = d.save_mode() {
                d.send(EngineCmd::SetMode(name));
                d.toast("Mode is active.");
            }
        });
        let d = self.clone();
        self.me_delete.connect_clicked(move |_| {
            let Some(name) = d.state.borrow().editing.clone() else { return };
            let builtin = prompts::builtin_modes().iter().any(|m| m.name == name);
            let (msg, detail, act) = if builtin {
                ("Reset this mode?", "Your changes and its reference files are removed and the built-in mode comes back.", "Reset")
            } else {
                ("Delete this mode?", "Its instructions, notes template and reference files are deleted. This can't be undone.", "Delete")
            };
            let d2 = d.clone();
            d.confirm(msg, detail, act, move || {
                if let Err(e) = paths::delete_mode(&name) {
                    d2.toast(&e);
                    return;
                }
                if !builtin && d2.state.borrow().mode == name {
                    d2.send(EngineCmd::SetMode("general".into()));
                }
                d2.state.borrow_mut().editing = if builtin { Some(name.clone()) } else { None };
                d2.send(EngineCmd::ModesChanged);
                d2.toast(if builtin { "Mode reset." } else { "Mode deleted." });
            });
        });
        let d = self.clone();
        add_files.connect_clicked(move |_| d.pick_mode_files());
        let drop = gtk::DropTarget::new(gtk::gdk::FileList::static_type(), gtk::gdk::DragAction::COPY);
        let d = self.clone();
        drop.connect_drop(move |_, value, _, _| {
            let Ok(list) = value.get::<gtk::gdk::FileList>() else { return false };
            let files: Vec<PathBuf> = list.files().iter().filter_map(|f| f.path()).collect();
            d.add_mode_files(files);
            true
        });
        scroll.add_controller(drop);
        root.upcast()
    }

    fn build_general(self: &Rc<Self>) -> gtk::Widget {
        let (scroll, c) = page("General", "How Omarchly works for you.");
        let version = gtk::Box::new(gtk::Orientation::Vertical, 2);
        version.append(&self.g_update_btn);
        c.append(&setting_row("\u{f019}", &format!("Omarchly {}", updates::version()), "Looks for a newer version on GitHub and installs it.", &version));
        c.append(&self.g_update);
        c.append(&setting_row("\u{f06e}", "Detectable", "On: Omarchly shows in screenshots, recordings and screen shares. Off (undetectable): it's drawn as a black box there, like a banking app.", &self.g_visible));
        c.append(&setting_row("\u{f11c}", "Avoid stealing focus", "Clicking Omarchly leaves the keyboard with your call or document. It takes the keyboard only while you type a question, and gives it back after.", &self.g_focus));
        c.append(&setting_row("\u{f075}", "Chat outside sessions", "Ask and Assist work even when no session is running.", &self.g_chat));
        c.append(&setting_row("\u{f0ac}", "Web search", "Every model looks things up on the internet when a question needs it. Only the search words leave your computer, to Exa (or Parallel when Exa fails).", &self.g_web));
        c.append(&setting_row("\u{f007}", "Humanize answers", "Every model's answers sound like a person talking: plain words, no em dashes, no stock AI phrases. Code, links and quotes stay exact.", &self.g_humanize));
        c.append(&setting_row("\u{f15c}", "Write notes when a session ends", "The transcript goes to your model once the session is over. Notes you've edited are never written over.", &self.g_notes));
        c.append(&setting_row("\u{f042}", "Color theme", "Follow your Omarchy theme, or always dark or light.", &self.g_theme));

        c.append(&label("Audio", &["section-title"]));
        c.append(&wrapped("Test your microphone before you hop into a call.", &["muted", "small"]));
        c.append(&setting_row("\u{f130}", "Microphone", "What you say is transcribed as \"You\".", &self.g_mic));
        c.append(&setting_row("\u{f028}", "Call audio", "What your speakers play (the other people) is transcribed as \"Them\".", &self.g_system));
        let test = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        self.g_level.set_size_request(160, -1);
        self.g_level.set_valign(gtk::Align::Center);
        test.append(&self.g_level);
        test.append(&self.g_test);
        c.append(&setting_row("\u{f012}", "Test microphone", "Speak and watch the level for up to 30 seconds.", &test));

        c.append(&setting_row("\u{f0e7}", "Live answers", "When someone in your meeting asks something, a reply appears by itself, from your notes, files and the conversation so far. Each one sends the recent conversation to your model, never your screen. For meetings, not for interviews or tests you're taking.", &self.g_auto));

        let adv = gtk::Box::new(gtk::Orientation::Vertical, 8);
        adv.set_margin_top(8);
        adv.append(&setting_row("\u{f108}", "Use the screen", "Attach a screenshot to Assist and questions (slower, but sees what you see).", &self.g_screen));
        adv.append(&setting_row("\u{f070}", "Hide everything when hiding", "Off: hiding collapses the overlay to its bar instead.", &self.g_hide_all));
        adv.append(&setting_row("\u{f0c9}", "Icon in the bar's tray", "Click it for this window, right-click for a menu. It stays in the bar when you're undetectable, so sharing your whole screen shows it.", &self.g_tray));
        adv.append(&setting_row("\u{f130}", "AI speech detection", "A small model on this computer tells voices from typing, fans and hum. Off: anything louder than the room counts as speech. Applies from the next session.", &self.g_ai_speech));
        adv.append(&setting_row("\u{f011}", "Open Omarchly when you log in", "Starts hidden, so the first shortcut is instant.", &self.g_login));
        adv.append(&setting_row("\u{f017}", "End idle sessions after (minutes)", "No speech and no questions for this long ends the session. 0 never ends it.", &self.g_idle));
        let expander = gtk::Expander::builder().label("Advanced").child(&adv).build();
        expander.set_margin_top(12);
        c.append(&expander);

        let d = self.clone();
        self.g_update_btn.connect_clicked(move |b| d.check_updates(b));
        let d = self.clone();
        self.g_visible.connect_active_notify(move |s| d.save(vec![("privacy", "hide_from_screen_share", (!s.is_active()).to_string())]));
        let d = self.clone();
        self.g_chat.connect_active_notify(move |s| d.save(vec![("assistant", "chat_outside_sessions", s.is_active().to_string())]));
        let d = self.clone();
        self.g_humanize.connect_active_notify(move |s| d.save(vec![("assistant", "humanize", s.is_active().to_string())]));
        let d = self.clone();
        self.g_notes.connect_active_notify(move |s| d.save(vec![("assistant", "auto_notes", s.is_active().to_string())]));
        let d = self.clone();
        self.g_focus.connect_active_notify(move |s| d.save(vec![("ui", "avoid_focus", s.is_active().to_string())]));
        let d = self.clone();
        self.g_web.connect_active_notify(move |s| d.save(vec![("assistant", "web_search", s.is_active().to_string())]));
        let d = self.clone();
        self.g_theme.connect_selected_notify(move |dd| {
            let v = THEMES.get(dd.selected() as usize).map(|t| t.0).unwrap_or("omarchy");
            d.save(vec![("ui", "theme", paths::toml_string(v))]);
        });
        let d = self.clone();
        self.g_mic.connect_selected_notify(move |dd| {
            let name = d.state.borrow().mic_devices.get(dd.selected() as usize).map(|m| m.0.clone());
            if let Some(n) = name {
                d.save(vec![("audio", "mic_device", paths::toml_string(&n))]);
            }
        });
        let d = self.clone();
        self.g_system.connect_selected_notify(move |dd| {
            let name = d.state.borrow().sys_devices.get(dd.selected() as usize).map(|m| m.0.clone());
            if let Some(n) = name {
                d.save(vec![("audio", "system_device", paths::toml_string(&n))]);
            }
        });
        let d = self.clone();
        self.g_test.connect_clicked(move |b| {
            if b.label().as_deref() == Some("Stop") {
                d.send(EngineCmd::TestMic { on: false, device: None });
            } else {
                let device = d.state.borrow().mic_devices.get(d.g_mic.selected() as usize).map(|m| m.0.clone());
                b.set_label("Stop");
                d.send(EngineCmd::TestMic { on: true, device });
            }
        });
        let d = self.clone();
        self.g_screen.connect_active_notify(move |s| d.save(vec![("assistant", "include_screen", s.is_active().to_string())]));
        let d = self.clone();
        self.g_hide_all.connect_active_notify(move |s| d.save(vec![("ui", "hide_everything", s.is_active().to_string())]));
        let d = self.clone();
        self.g_tray.connect_active_notify(move |s| d.save(vec![("ui", "tray", s.is_active().to_string())]));
        let d = self.clone();
        self.g_ai_speech.connect_active_notify(move |s| d.save(vec![("audio", "detector", paths::toml_string(if s.is_active() { "ai" } else { "loudness" }))]));
        let d = self.clone();
        self.g_login.connect_active_notify(move |s| {
            if d.suppress.get() {
                return;
            }
            let marker = paths::no_autostart_file();
            let res = if s.is_active() {
                std::fs::remove_file(&marker).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
            } else {
                std::fs::create_dir_all(paths::config_dir()).and_then(|_| std::fs::write(&marker, "Omarchly doesn't start at login while this file exists.\n"))
            };
            match res {
                Ok(()) => d.toast(if s.is_active() { "Omarchly starts at login." } else { "Omarchly won't start at login." }),
                Err(e) => d.toast(&format!("Couldn't change it: {e}")),
            }
        });
        let d = self.clone();
        self.g_auto.connect_active_notify(move |s| d.save(vec![("assistant", "auto_assist", s.is_active().to_string())]));
        let d = self.clone();
        self.g_idle.connect_value_changed(move |s| d.save(vec![("assistant", "end_after_idle_mins", s.value_as_int().to_string())]));
        scroll.upcast()
    }

    fn build_calendar(self: &Rc<Self>) -> gtk::Widget {
        let (scroll, c) = page("Calendar", "See upcoming meetings on the home page and get a reminder before they start.");
        c.append(&self.c_status);

        // --- Google sign-in ---
        let g_card = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        g_card.add_css_class("card");
        g_card.add_css_class("account-card");
        let g_icon = label("\u{f133}", &["account-icon"]);
        g_icon.set_valign(gtk::Align::Center);
        let g_text = gtk::Box::new(gtk::Orientation::Vertical, 2);
        g_text.set_hexpand(true);
        g_text.set_valign(gtk::Align::Center);
        g_text.append(&label("Google Calendar", &["row-title"]));
        g_text.append(&self.c_g_status);
        self.c_g_signin.add_css_class("primary");
        self.c_g_signout.add_css_class("danger");
        self.c_g_signin.set_valign(gtk::Align::Center);
        self.c_g_signout.set_valign(gtk::Align::Center);
        g_card.append(&g_icon);
        g_card.append(&g_text);
        g_card.append(&self.c_g_signin);
        g_card.append(&self.c_g_signout);
        c.append(&g_card);
        let setup = gtk::Box::new(gtk::Orientation::Vertical, 8);
        setup.set_margin_top(8);
        setup.append(&wrapped(
            "Google only lets an app sign you in through an OAuth client that someone registers. For your own copy of Omarchly that's you. \
             It's free and you do it once; after that, signing in is one click.",
            &["muted", "small"],
        ));
        let steps: [(&str, &str); 5] = [
            ("Create a Google Cloud project (any name, like Omarchly).", "https://console.cloud.google.com/projectcreate"),
            ("Turn on the Google Calendar API in that project.", "https://console.cloud.google.com/apis/library/calendar-json.googleapis.com"),
            ("Google Auth Platform > Get started: app name Omarchly, your email, Audience: External.", "https://console.cloud.google.com/auth/overview"),
            ("Audience > Publish app (\u{201c}In production\u{201d}), so the sign-in doesn't expire every 7 days.", "https://console.cloud.google.com/auth/audience"),
            ("Clients > Create client > Desktop app > Create, then Download JSON.", "https://console.cloud.google.com/auth/clients"),
        ];
        for (i, (text, url)) in steps.iter().enumerate() {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
            let t = wrapped(&format!("{}. {text}", i + 1), &["small"]);
            t.set_hexpand(true);
            row.append(&t);
            let open = gtk::Button::with_label("Open");
            open.add_css_class("pill");
            open.set_valign(gtk::Align::Center);
            open.set_tooltip_text(Some(url));
            let url = url.to_string();
            open.connect_clicked(move |_| open_uri(&url));
            row.append(&open);
            setup.append(&row);
        }
        setup.append(&wrapped("6. Pick the file you downloaded, or paste the client ID and secret from it:", &["small"]));
        let pick = gtk::Button::with_label("\u{f15b}  Choose the JSON file\u{2026}");
        pick.set_halign(gtk::Align::Start);
        setup.append(&pick);
        self.c_g_secret.set_placeholder_text(Some("Client secret (GOCSPX-…)"));
        setup.append(&self.c_g_id);
        setup.append(&self.c_g_secret);
        let save_client = gtk::Button::with_label("Save client");
        save_client.set_halign(gtk::Align::Start);
        setup.append(&save_client);
        setup.append(&wrapped(
            "When you sign in, Google warns that it hasn't verified the app. It's your own client, so click Advanced > Go to Omarchly. \
             Omarchly asks only to read your calendars and your email address, and keeps the sign-in in secrets.toml on this computer.",
            &["muted", "small"],
        ));
        self.c_g_setup.set_child(Some(&setup));
        c.append(&self.c_g_setup);

        let d = self.clone();
        self.c_g_signin.connect_clicked(move |b| {
            let s = paths::load_secrets();
            if s.google_client_id.trim().is_empty() || s.google_client_secret.trim().is_empty() {
                d.c_g_setup.set_expanded(true);
                d.toast("Do the one-time setup below first, then sign in.");
                return;
            }
            b.set_label("Waiting for the browser\u{2026}");
            d.c_g_status.set_text("Finish signing in in your browser. Click the button again to start over.");
            d.send(EngineCmd::GoogleSignIn);
        });
        let d = self.clone();
        self.c_g_signout.connect_clicked(move |_| d.send(EngineCmd::GoogleSignOut));
        let d = self.clone();
        save_client.connect_clicked(move |_| {
            let (id, secret) = (d.c_g_id.text().trim().to_string(), d.c_g_secret.text().trim().to_string());
            d.save_google_client(id, secret);
        });
        let d = self.clone();
        pick.connect_clicked(move |_| {
            let filter = gtk::FileFilter::new();
            filter.set_name(Some("Google client file (.json)"));
            filter.add_pattern("*.json");
            let filters = gio::ListStore::new::<gtk::FileFilter>();
            filters.append(&filter);
            let dialog = gtk::FileDialog::builder().title("The client file from Google Cloud").modal(true).filters(&filters).build();
            let d2 = d.clone();
            dialog.open(Some(&d.window), None::<&gio::Cancellable>, move |res| {
                let Some(path) = res.ok().and_then(|f| f.path()) else { return };
                match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| omarchly_core::google::parse_client_json(&t)) {
                    Ok((id, secret)) => d2.save_google_client(id, secret),
                    Err(e) => d2.toast(&e),
                }
            });
        });
        self.render_google(&paths::load_secrets().google_account, None);

        // --- or an iCal link ---
        c.append(&label("Or use an iCal link", &["section-title"]));
        let steps = wrapped(
            "Google Calendar: open calendar.google.com > Settings (gear) > pick your calendar under \"Settings for my calendars\" > \
             \"Integrate calendar\" > copy \"Secret address in iCal format\".\n\
             Outlook: Settings > Calendar > Shared calendars > Publish a calendar > copy the ICS link.\n\
             Proton, Fastmail, Apple and others: any private .ics or webcal:// link works.\n\
             The address is a password for your calendar: it is kept only in secrets.toml on this computer.",
            &["muted", "small"],
        );
        c.append(&steps);
        self.c_url.set_placeholder_text(Some("https://calendar.google.com/calendar/ical/…/basic.ics"));
        c.append(&self.c_url);
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let link = gtk::Button::with_label("Save and connect");
        link.add_css_class("primary");
        let unlink = gtk::Button::with_label("Disconnect");
        unlink.add_css_class("danger");
        row.append(&link);
        row.append(&unlink);
        c.append(&row);
        c.append(&setting_row("\u{f0f3}", "Reminder (minutes before)", "A notification with a button to start Omarchly. 0 turns reminders off.", &self.c_remind));
        let people = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let forget_people = gtk::Button::with_label("Forget them");
        forget_people.set_tooltip_text(Some("Deletes what was found about everyone. It's also deleted by itself after 30 days."));
        people.append(&forget_people);
        people.append(&self.c_people);
        c.append(&setting_row("\u{f0c0}", "Look up who you're meeting", "Before your next meeting, searches the web for the people in it and adds their role, city and a line about their work to the brief. Their name and company go to the search service (Exa, or Parallel) and your fast model; their email address doesn't. Only people with a work address.", &people));
        let d = self.clone();
        self.c_people.connect_active_notify(move |s| d.save(vec![("calendar", "look_people_up", s.is_active().to_string())]));
        let d = self.clone();
        forget_people.connect_clicked(move |_| match paths::forget_people() {
            Ok(()) => d.toast("What was found about people is deleted."),
            Err(e) => d.toast(&format!("Couldn't delete it: {e}")),
        });
        c.append(&setting_row("\u{f133}", "Days ahead", "How far ahead to look for meetings.", &self.c_days));
        c.append(&label("Next meetings", &["section-title"]));
        c.append(&self.c_list);

        let d = self.clone();
        link.connect_clicked(move |_| {
            let url = d.c_url.text().trim().to_string();
            if url.is_empty() {
                d.toast("Paste your calendar's iCal address first.");
                return;
            }
            let mut s: Secrets = paths::load_secrets();
            s.calendar_ics_url = url;
            d.send(EngineCmd::SaveSecrets(s));
            d.send(EngineCmd::Reload);
            d.c_url.set_text("");
            d.c_status.set_text("Connecting…");
        });
        let d = self.clone();
        unlink.connect_clicked(move |_| {
            let mut s: Secrets = paths::load_secrets();
            s.calendar_ics_url.clear();
            d.send(EngineCmd::SaveSecrets(s));
            d.send(EngineCmd::Reload);
            d.toast("Calendar disconnected.");
        });
        let d = self.clone();
        self.c_remind.connect_value_changed(move |s| d.save(vec![("calendar", "remind_minutes", s.value_as_int().to_string())]));
        let d = self.clone();
        self.c_days.connect_value_changed(move |s| d.save(vec![("calendar", "days_ahead", s.value_as_int().to_string())]));
        scroll.upcast()
    }

    fn build_keybinds(self: &Rc<Self>) -> gtk::Widget {
        let (scroll, c) = page("Keybinds", "Global shortcuts work everywhere in Hyprland. Type a shortcut, or click Record and press it. Esc cancels; Backspace turns one off.");
        let mut rows = Vec::new();
        for b in keybinds::BINDINGS {
            let entry = gtk::Entry::builder().width_chars(26).build();
            entry.add_css_class("mono");
            let record = gtk::Button::with_label("Record");
            let reset = gtk::Button::with_label("Reset");
            let controls = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            controls.append(&entry);
            controls.append(&record);
            controls.append(&reset);
            c.append(&setting_row("\u{f11c}", b.label, "", &controls));
            let id = b.id.to_string();
            let d = self.clone();
            let i2 = id.clone();
            entry.connect_activate(move |e| d.set_binding(&i2, e.text().trim()));
            let (d, i2) = (self.clone(), id.clone());
            record.connect_clicked(move |btn| {
                *d.capturing.borrow_mut() = Some(i2.clone());
                btn.set_label("Press keys…");
                d.k_status.set_text("Press the new shortcut now (Esc cancels).");
            });
            let (d, i2) = (self.clone(), id.clone());
            reset.connect_clicked(move |_| d.set_binding(&i2, keybinds::default_for(&i2).unwrap_or("")));
            rows.push((id, entry, record));
        }
        *self.k_rows.borrow_mut() = rows;
        c.append(&self.k_status);
        c.append(&label("Inside the overlay", &["section-title"]));
        for (keys, what) in keybinds::OVERLAY_KEYS {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
            let k = label(keys, &["keycap"]);
            row.append(&k);
            row.append(&label(what, &["muted"]));
            c.append(&row);
        }
        scroll.upcast()
    }

    fn build_profile(self: &Rc<Self>) -> gtk::Widget {
        let (scroll, c) = page("Profile", "Omarchly runs on your computer with your own keys, so there's no Omarchly account. What you write here goes into every prompt so answers fit you.");
        c.append(&label("Connected accounts", &["section-title"]));
        c.append(&self.p_accounts);
        self.render_accounts(&paths::load_secrets().google_account);
        c.append(&label("Name", &["section-title"]));
        c.append(&self.p_name);
        c.append(&label("About you", &["section-title"]));
        c.append(&wrapped("Your role, company, what you work on, how you like answers (for example: \"Product manager at a fintech startup. Keep answers short.\").", &["muted", "small"]));
        c.append(&self.p_about);
        let save = gtk::Button::with_label("Save profile");
        save.add_css_class("primary");
        save.set_halign(gtk::Align::Start);
        c.append(&save);
        c.append(&label("Answer styles", &["section-title"]));
        c.append(&wrapped("How answers sound, picked from the style menu under the question box. Built in: Default, Concise, Detailed, Friendly, Professional, Technical, Confident. Add your own here; give one a built-in's name to change that one.", &["muted", "small"]));
        c.append(&self.p_styles);
        let style_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let add_style = gtk::Button::with_label("＋ Add style");
        let save_styles = gtk::Button::with_label("Save styles");
        style_row.append(&add_style);
        style_row.append(&save_styles);
        c.append(&style_row);
        for s in paths::load_personalities() {
            let label_text = if s.label.trim().is_empty() { s.name.clone() } else { s.label.clone() };
            self.add_style_row(&label_text, &s.prompt);
        }
        let d = self.clone();
        add_style.connect_clicked(move |_| {
            let (_, name, _) = d.add_style_row("", "");
            name.grab_focus();
        });
        let d = self.clone();
        save_styles.connect_clicked(move |_| {
            let list: Vec<omarchly_core::config::Personality> = d
                .p_style_rows
                .borrow()
                .iter()
                .map(|(_, n, i)| (n.text().trim().to_string(), text_of(i).trim().to_string()))
                .filter(|(n, _)| !n.is_empty())
                .map(|(label, prompt)| omarchly_core::config::Personality { name: prompts::slug(&label), label, prompt })
                .collect();
            match paths::save_personalities(&list) {
                Ok(()) => {
                    d.send(EngineCmd::Reload);
                    d.toast("Answer styles saved.");
                }
                Err(e) => d.toast(&format!("Couldn't save the styles: {e}")),
            }
        });

        c.append(&label("Context notes", &["section-title"]));
        c.append(&wrapped("Markdown or text files in ~/.config/omarchly/context are added to every prompt, in every mode.", &["muted", "small"]));
        c.append(&self.p_files);
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let add = gtk::Button::with_label("＋ Add notes");
        let open = gtk::Button::with_label("Open folder");
        row.append(&add);
        row.append(&open);
        c.append(&row);

        let d = self.clone();
        save.connect_clicked(move |_| {
            d.send(EngineCmd::SaveConfig(vec![
                ("profile".into(), "name".into(), paths::toml_string(d.p_name.text().trim())),
                ("profile".into(), "about".into(), paths::toml_string(text_of(&d.p_about).trim())),
            ]));
            d.toast("Profile saved.");
        });
        open.connect_clicked(|_| {
            let _ = std::fs::create_dir_all(paths::context_dir());
            open_path(&paths::context_dir());
        });
        let d = self.clone();
        add.connect_clicked(move |_| {
            let filter = gtk::FileFilter::new();
            filter.set_name(Some("Markdown and text"));
            for p in ["*.md", "*.txt", "*.markdown"] {
                filter.add_pattern(p);
            }
            let filters = gio::ListStore::new::<gtk::FileFilter>();
            filters.append(&filter);
            let dialog = gtk::FileDialog::builder().title("Add context notes").modal(true).filters(&filters).build();
            let d2 = d.clone();
            dialog.open_multiple(Some(&d.window), None::<&gio::Cancellable>, move |res| {
                let Ok(list) = res else { return };
                let _ = std::fs::create_dir_all(paths::context_dir());
                for f in (0..list.n_items()).filter_map(|i| list.item(i).and_downcast::<gio::File>()).filter_map(|f| f.path()) {
                    if let Some(name) = f.file_name() {
                        let _ = std::fs::copy(&f, paths::context_dir().join(name));
                    }
                }
                d2.fill_page("profile");
            });
        });
        scroll.upcast()
    }

    fn build_privacy(self: &Rc<Self>) -> gtk::Widget {
        let (scroll, c) = page("Privacy & data", "Everything stays on this computer except what you send to the model and transcription providers you choose.");
        c.append(&setting_row("\u{f06e}", "Detectable", "Off (undetectable): Omarchly leaves the dock and window lists, and screen shares, recordings and screenshots leave it out (whole-screen ones show what's behind it with the capture plugin, a black box without). Also the eye button on the overlay, or omarchly detectable.", &self.x_visible));
        c.append(&setting_row("\u{f108}", "During a whole-screen share", "Undetectable only. With the capture plugin (omarchly doctor says) a whole-screen share already shows what's behind Omarchly; without it Hyprland covers Omarchly with black. Keep it, shrink it to the bar, or hide it until the share ends.", &self.x_share));
        c.append(&setting_row("\u{f245}", "Click-through", "The mouse goes to the window under the overlay; Omarchly's keys still work. Also omarchly clickthrough, or a key in Keybinds.", &self.x_click));
        c.append(&setting_row("\u{f0c7}", "Save sessions", "Transcripts, answers and notes go to ~/.local/share/omarchly/sessions.", &self.x_save));
        c.append(&setting_row("\u{f133}", "Keep sessions for", "Older sessions, and mock interviews, are deleted when Omarchly starts.", &self.x_keep));
        self.x_extra.append(&setting_row("\u{f0f3}", "Meeting reminders", "What the notification says. Automatic names the meeting, except in undetectable mode. Hidden reminders also stay out of the notification history.", &self.x_notify));
        self.x_extra.append(&setting_row("\u{f0f6}", "Application log", "What Omarchly did and what failed, to find out why something went wrong. Never what was said, asked or answered.", &self.x_log));
        self.x_extra.append(&setting_row("\u{f133}", "Keep logs for", "One file a day; older ones are deleted.", &self.x_log_keep));
        let logs = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let open_logs = gtk::Button::with_label("Open folder");
        let clear_logs = gtk::Button::with_label("Delete logs");
        clear_logs.add_css_class("danger");
        logs.append(&open_logs);
        logs.append(&clear_logs);
        self.x_extra.append(&setting_row("\u{f07b}", "Log files", &format!("In {}. The system's own journal and audit logs aren't touched.", paths::logs_dir().display()), &logs));
        c.append(&self.x_extra);
        let d = self.clone();
        self.x_notify.connect_selected_notify(move |dd| {
            let v = NotificationPrivacy::ALL.get(dd.selected() as usize).copied().unwrap_or_default();
            d.save(vec![("privacy", "notifications", paths::toml_string(v.id()))]);
        });
        let d = self.clone();
        self.x_log.connect_active_notify(move |s| d.save(vec![("privacy", "app_log", s.is_active().to_string())]));
        let d = self.clone();
        self.x_log_keep.connect_selected_notify(move |dd| {
            let days = KEEP.get(dd.selected() as usize).map(|k| k.0).unwrap_or(0);
            d.save(vec![("privacy", "log_keep_days", days.to_string())]);
        });
        open_logs.connect_clicked(|_| {
            let _ = std::fs::create_dir_all(paths::logs_dir());
            open_path(&paths::logs_dir());
        });
        let d = self.clone();
        clear_logs.connect_clicked(move |_| {
            let n = omarchly_core::applog::clear(&paths::logs_dir());
            d.toast(&format!("Deleted {n} log file(s)."));
        });
        let open = gtk::Button::with_label("Open folder");
        c.append(&setting_row("\u{f07b}", "Sessions folder", "Each session is a Markdown file plus a JSON copy for the dashboard.", &open));
        let del_all = gtk::Button::with_label("Delete all…");
        del_all.add_css_class("danger");
        c.append(&setting_row("\u{f1f8}", "Delete all sessions", "Removes every saved session and mock interview from this computer, with the résumé and job description kept for practice.", &del_all));
        let forget = gtk::Button::with_label("Forget…");
        forget.add_css_class("danger");
        c.append(&setting_row(
            "\u{f084}",
            "Saved keys and calendar address",
            &format!("Kept in {} (readable only by you).", paths::secrets_file().display()),
            &forget,
        ));

        let d = self.clone();
        self.x_visible.connect_active_notify(move |s| d.save(vec![("privacy", "hide_from_screen_share", (!s.is_active()).to_string())]));
        let d = self.clone();
        self.x_save.connect_active_notify(move |s| d.save(vec![("privacy", "save_sessions", s.is_active().to_string())]));
        let d = self.clone();
        self.x_click.connect_active_notify(move |s| d.save(vec![("privacy", "click_through", s.is_active().to_string())]));
        let d = self.clone();
        self.x_share.connect_selected_notify(move |dd| {
            let v = ShareAction::ALL.get(dd.selected() as usize).copied().unwrap_or_default();
            d.save(vec![("privacy", "whole_screen_share", paths::toml_string(v.id()))]);
        });
        let d = self.clone();
        self.x_keep.connect_selected_notify(move |dd| {
            let days = KEEP.get(dd.selected() as usize).map(|k| k.0).unwrap_or(0);
            d.save(vec![("privacy", "keep_days", days.to_string())]);
        });
        open.connect_clicked(|_| {
            let _ = std::fs::create_dir_all(paths::sessions_dir());
            open_path(&paths::sessions_dir());
        });
        let d = self.clone();
        del_all.connect_clicked(move |_| {
            let d2 = d.clone();
            d.confirm("Delete all saved sessions?", "Every transcript, set of notes, answer and mock interview saved on this computer is deleted. This can't be undone.", "Delete all", move || {
                if d2.state.borrow().config.experimental.interview_practice {
                    // The one that's open would be saved again.
                    d2.send(EngineCmd::Practice(crate::engine::PracticeCmd::Close));
                }
                let sessions = paths::delete_all_sessions();
                let n = sessions.len() + paths::delete_all_practice();
                d2.send(EngineCmd::SessionsDeleted(sessions));
                d2.forget_practice();
                d2.refresh_sessions();
                d2.toast(&format!("Deleted {n} session(s)."));
            });
        });
        let d = self.clone();
        forget.connect_clicked(move |_| {
            let d2 = d.clone();
            d.confirm("Forget saved keys?", "API keys and the calendar address saved in Omarchly are removed. Keys in environment variables and your ant sign-in are not affected.", "Forget", move || {
                d2.send(EngineCmd::SaveSecrets(Secrets::default()));
                d2.send(EngineCmd::Reload);
                d2.toast("Saved keys removed.");
            });
        });
        scroll.upcast()
    }

    fn build_experimental(self: &Rc<Self>) -> gtk::Widget {
        let (scroll, c) = page("Experimental", "New features that are still being tried out. They're off until you turn them on, and turning one off puts everything back as it was.");
        c.append(&setting_row("\u{f19d}", "Interview practice", "Mock interviews to prepare with: six kinds, questions from your résumé and the job description, feedback, and a report. Adds a page to the sidebar.", &self.e_practice));
        c.append(&setting_row("\u{f023}", "Privacy controls", "Choose what meeting reminders show, and keep an application log. Adds settings to Privacy & data.", &self.e_privacy));
        let d = self.clone();
        self.e_practice.connect_active_notify(move |s| d.save(vec![("experimental", "interview_practice", s.is_active().to_string())]));
        let d = self.clone();
        self.e_privacy.connect_active_notify(move |s| d.save(vec![("experimental", "privacy_controls", s.is_active().to_string())]));
        scroll.upcast()
    }

    fn build_language(self: &Rc<Self>) -> gtk::Widget {
        let (scroll, c) = page("Language", "Omarchly's menus are in English. Choose the language you speak and the language for answers and notes.");
        c.append(&setting_row("\u{f130}", "Transcription language", "The language spoken in your meetings. Setting it helps Whisper; automatic works for most.", &self.l_stt));
        c.append(&setting_row("\u{f075}", "Answer language", "For answers and meeting notes. Changing it mid-session makes answers mix languages.", &self.l_out));
        let d = self.clone();
        self.l_stt.connect_selected_notify(move |dd| {
            let code = LANGS.get(dd.selected() as usize).map(|l| l.0).unwrap_or("");
            d.save(vec![("transcription", "language", paths::toml_string(code))]);
        });
        let d = self.clone();
        self.l_out.connect_selected_notify(move |dd| {
            let i = dd.selected() as usize;
            let name = if i == 0 { "" } else { LANGS.get(i).map(|l| l.1).unwrap_or("") };
            d.save(vec![("assistant", "answer_language", paths::toml_string(name))]);
        });
        scroll.upcast()
    }

    fn build_models(self: &Rc<Self>) -> gtk::Widget {
        let (scroll, c) = page("Models & keys", "Bring your own keys: they are saved only on this computer and sent only to their provider. There's no subscription.");
        c.append(&setting_row("\u{f0e7}", "Fast model", "Live help: Assist, Say, quick questions.", &self.m_fast.button));
        c.append(&setting_row("\u{f0eb}", "Reasoning model", "Used when Reasoning is on, for hard questions.", &self.m_reason.button));
        c.append(&self.m_tuning);
        c.append(&setting_row("\u{f0ac}", "Transcribe offline when the service fails", "No internet or a used-up limit: speech is written down on this computer until the service is back. Less accurate. Needs the offline helper (offline-helper/install.sh).", &self.m_offline));
        self.m_offline.update_property(&[gtk::accessible::Property::Label("Transcribe offline when the service fails")]);
        c.append(&self.m_creds);
        c.append(&label("Your keys", &["section-title"]));
        c.append(&wrapped("Claude also works with your `ant auth login` sign-in. The other cloud providers need an API key; each one's models are listed from its own API once the key is saved. Ollama and LM Studio need none: start them and their models appear. Leave a field blank to keep the saved key. Keys stay in ~/.config/omarchly/secrets.toml (readable only by you) and go only to their provider.", &["muted", "small"]));
        let grid = gtk::Grid::builder().row_spacing(6).column_spacing(10).build();
        let mut row = 0;
        for (p, entry, status) in &self.m_keys {
            grid.attach(&label(&key_label(*p), &[]), 0, row, 1, 1);
            // The name screen readers say.
            entry.update_property(&[gtk::accessible::Property::Label(&format!("{} key", key_label(*p)))]);
            grid.attach(entry, 1, row, 1, 1);
            status.set_xalign(0.0);
            grid.attach(status, 2, row, 1, 1);
            row += 1;
        }
        for (p, status) in &self.m_local_status {
            grid.attach(&label(p.label(), &[]), 0, row, 1, 1);
            status.set_xalign(0.0);
            grid.attach(status, 1, row, 2, 1);
            row += 1;
        }
        grid.attach(&label("Custom server URL", &[]), 0, row, 1, 1);
        grid.attach(&self.m_custom_url, 1, row, 1, 1);
        grid.attach(&label("Transcription", &[]), 0, row + 1, 1, 1);
        grid.attach(&self.m_stt, 1, row + 1, 1, 1);
        c.append(&grid);
        let save = gtk::Button::with_label("Save keys");
        save.add_css_class("primary");
        save.set_halign(gtk::Align::Start);
        c.append(&save);

        let d = self.clone();
        self.m_fast.connect_pick(move |p| d.save(vec![("ai", "fast_model", paths::toml_string(&p.reference))]));
        for picker in [&self.m_fast, &self.m_reason] {
            let d = self.clone();
            picker.connect_setup(move |_| d.go("models"));
        }
        let d = self.clone();
        self.m_reason.connect_pick(move |p| d.save(vec![("ai", "reasoning_model", paths::toml_string(&p.reference))]));
        let d = self.clone();
        self.m_offline.connect_active_notify(move |s| {
            d.save(vec![("transcription", "offline_fallback", s.is_active().to_string())]);
            if s.is_active() && !d.suppress.get() && paths::offline_helper().is_none() {
                d.toast(crate::offline::NOT_INSTALLED);
            }
        });
        let d = self.clone();
        save.connect_clicked(move |_| {
            let mut secrets: Secrets = paths::load_secrets();
            let mut changed = false;
            for (p, entry, _) in &d.m_keys {
                let value = entry.text().trim().to_string();
                if let (false, Some(slot)) = (value.is_empty(), p.key_slot(&mut secrets)) {
                    *slot = value;
                    changed = true;
                }
            }
            if changed {
                d.send(EngineCmd::SaveSecrets(secrets));
            }
            let stt = STT.get(d.m_stt.selected() as usize).map(|s| s.0).unwrap_or("groq");
            d.send(EngineCmd::SaveConfig(vec![
                ("providers".into(), "custom_url".into(), paths::toml_string(d.m_custom_url.text().trim())),
                ("transcription".into(), "provider".into(), paths::toml_string(stt)),
            ]));
            d.fill_page("models");
            d.toast("Saved.");
        });
        scroll.upcast()
    }

    // ----- filling widgets from the config -----

    /// Fills the toggles and lists that follow the config (safe at any time).
    fn fill_toggles(&self) {
        let cfg = self.state.borrow().config.clone();
        self.suppress.set(true);
        let visible = !cfg.privacy.hide_from_screen_share;
        self.home_visible.set_active(visible);
        self.g_visible.set_active(visible);
        self.x_visible.set_active(visible);
        self.x_click.set_active(cfg.privacy.click_through);
        self.x_share.set_selected(ShareAction::ALL.iter().position(|a| *a == cfg.privacy.whole_screen_share).unwrap_or(0) as u32);
        self.g_chat.set_active(cfg.assistant.chat_outside_sessions);
        self.g_theme.set_selected(THEMES.iter().position(|t| t.0 == cfg.ui.theme).unwrap_or(0) as u32);
        self.g_screen.set_active(cfg.assistant.include_screen);
        self.g_hide_all.set_active(cfg.ui.hide_everything);
        self.g_tray.set_active(cfg.ui.tray);
        self.g_ai_speech.set_active(cfg.audio.detector == omarchly_core::config::SpeechDetector::Ai);
        self.g_login.set_active(!paths::no_autostart_file().exists());
        self.g_auto.set_active(cfg.assistant.auto_assist);
        self.g_humanize.set_active(cfg.assistant.humanize);
        self.g_notes.set_active(cfg.assistant.auto_notes);
        self.g_focus.set_active(cfg.ui.avoid_focus);
        self.g_web.set_active(cfg.assistant.web_search);
        self.home_web.set_active(cfg.assistant.web_search);
        self.g_idle.set_value(cfg.assistant.end_after_idle_mins as f64);
        self.c_remind.set_value(cfg.calendar.remind_minutes as f64);
        self.c_people.set_active(cfg.calendar.look_people_up);
        self.c_days.set_value(cfg.calendar.days_ahead.max(1) as f64);
        self.x_save.set_active(cfg.privacy.save_sessions);
        self.x_keep.set_selected(KEEP.iter().position(|k| k.0 == cfg.privacy.keep_days).unwrap_or(0) as u32);
        self.x_extra.set_visible(cfg.experimental.privacy_controls);
        self.x_notify.set_selected(NotificationPrivacy::ALL.iter().position(|n| *n == cfg.privacy.notifications).unwrap_or(0) as u32);
        self.x_log.set_active(cfg.privacy.app_log);
        self.x_log_keep.set_model(Some(&gtk::StringList::new(&keep_labels(cfg.privacy.log_keep_days))));
        self.x_log_keep.set_selected(KEEP.iter().position(|k| k.0 == cfg.privacy.log_keep_days).unwrap_or(KEEP.len()) as u32);
        self.e_privacy.set_active(cfg.experimental.privacy_controls);
        self.e_practice.set_active(cfg.experimental.interview_practice);
        for (name, b) in self.nav.borrow().iter() {
            if name == "practice" {
                b.set_visible(cfg.experimental.interview_practice);
            }
        }
        self.l_stt.set_selected(LANGS.iter().position(|l| l.0 == cfg.transcription.language.trim()).unwrap_or(0) as u32);
        let out = cfg.assistant.answer_language.trim().to_lowercase();
        let out_idx = if out.is_empty() { 0 } else { LANGS.iter().skip(1).position(|l| l.1.to_lowercase() == out).map(|i| i + 1).unwrap_or(0) };
        self.l_out.set_selected(out_idx as u32);
        self.m_offline.set_active(cfg.transcription.offline_fallback);
        let stt = serde_json::to_value(cfg.transcription.provider).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
        self.m_stt.set_selected(STT.iter().position(|s| s.0 == stt).unwrap_or(0) as u32);
        self.suppress.set(false);
    }

    /// Fills a page's text fields and lists when it's opened.
    fn fill_page(self: &Rc<Self>, id: &str) {
        let cfg = self.state.borrow().config.clone();
        match id {
            "general" => {
                let (mics, sys) = audio_devices();
                self.suppress.set(true);
                let set = |dd: &gtk::DropDown, list: &[(String, String)], current: &str| {
                    let labels: Vec<&str> = list.iter().map(|(_, d)| d.as_str()).collect();
                    dd.set_model(Some(&gtk::StringList::new(&labels)));
                    dd.set_selected(list.iter().position(|(n, _)| n == current).unwrap_or(0) as u32);
                };
                set(&self.g_mic, &mics, &cfg.audio.mic_device);
                set(&self.g_system, &sys, &cfg.audio.system_device);
                self.suppress.set(false);
                let mut st = self.state.borrow_mut();
                st.mic_devices = mics;
                st.sys_devices = sys;
            }
            "calendar" => self.render_meetings(),
            "keybinds" => {
                let saved = paths::load_keybinds();
                for (id, entry, _) in self.k_rows.borrow().iter() {
                    let v = saved.get(id).cloned().unwrap_or_else(|| keybinds::default_for(id).unwrap_or("").to_string());
                    entry.set_text(&v);
                }
                self.k_status.set_text(&format!("Saved in {}.", paths::keybinds_file().display()));
            }
            "profile" => {
                self.p_name.set_text(&cfg.profile.name);
                self.p_about.buffer().set_text(&cfg.profile.about);
                clear(&self.p_files);
                let docs = paths::load_context_docs();
                if docs.is_empty() {
                    self.p_files.append(&label("No context notes yet.", &["muted", "small"]));
                }
                for doc in docs {
                    self.p_files.append(&label(&format!("\u{f15b} {}  ({} characters)", doc.name, doc.text.chars().count()), &["small"]));
                }
            }
            "models" => {
                let secrets = paths::load_secrets();
                for (p, entry, _) in &self.m_keys {
                    entry.set_text("");
                    entry.set_placeholder_text(Some(if p.saved_key(&secrets).is_empty() { "not set" } else { "saved (leave blank to keep)" }));
                }
                self.render_provider_status();
                self.m_custom_url.set_text(&cfg.providers.custom_url);
            }
            _ => {}
        }
    }

    /// Smart was switched: the other model writes the notes now.
    pub fn set_reasoning(self: &Rc<Self>, on: bool) {
        self.state.borrow_mut().config.ai.reasoning = on;
        self.render_tuning();
    }

    /// Effort and fast mode for the chosen models, each with its provider's
    /// name and levels. Each provider keeps its own settings.
    fn render_tuning(self: &Rc<Self>) {
        let (cfg, chosen) = {
            let st = self.state.borrow();
            let find = |reference: &str| {
                let p = models::resolve(&st.config, reference).ok()?;
                Some(st.menu.iter().find(|m| m.reference == p.reference).cloned().unwrap_or(p))
            };
            (st.config.clone(), [find(&st.config.ai.fast_model), find(&st.config.ai.reasoning_model)])
        };
        let [quick, deep] = &chosen;
        let notes = if cfg.ai.reasoning { deep } else { quick };
        let rows = [
            (quick, Use::Quick, "effort", "quick answers", "live help"),
            (deep, Use::Reasoning, "reasoning_effort", "reasoning", "hard questions, when Reasoning is on"),
            (notes, Use::Notes, "notes_effort", "notes", "meeting notes"),
        ];
        let section = |p: &Profile| if p.is_claude() { "ai".to_string() } else { format!("tuning.{}", p.provider.id()) };
        let mut fast: Vec<(&Profile, &str)> = Vec::new();
        for p in chosen.iter().flatten() {
            if let Some(note) = effort::fast_note(p).filter(|_| fast.iter().all(|(q, _)| q.provider != p.provider)) {
                fast.push((p, note));
            }
        }

        // The same rows as before: only their values may have changed, and a
        // control being used stays where it is.
        let sign = format!("{:?}", rows.iter().map(|(p, ..)| p.as_ref().map(|p| (&p.label, effort::levels(p)))).collect::<Vec<_>>());
        let was = self.suppress.replace(true);
        if self.m_tuned.borrow().sign != sign {
            clear(&self.m_tuning);
            let mut tuned = Tuned { sign, ..Tuned::default() };
            for (p, what, key, name, when) in rows {
                let Some(p) = p else { continue };
                let who = p.provider.label();
                let title = format!("{who} effort: {name}");
                let mut levels = effort::levels(p);
                if levels.is_empty() {
                    let why = format!("{} has no effort setting{}.", p.model, if p.provider == Provider::Lmstudio { " here; change it in LM Studio" } else { "" });
                    self.m_tuning.append(&setting_row("\u{f1de}", &title, &why, &label("not adjustable", &["muted"])));
                    continue;
                }
                if !p.is_claude() {
                    levels.insert(0, effort::AUTO.into());
                }
                let names: Vec<&str> = levels.iter().map(|l| match l.as_str() { effort::AUTO => "automatic", "none" => "off", l => l }).collect();
                let menu = dd(&names);
                // Its name is the level chosen.
                menu.update_property(&[gtk::accessible::Property::Description(&title)]);
                self.m_tuning.append(&setting_row("\u{f1de}", &title, &format!("How hard {} thinks for {when}.", p.model), &menu));
                let (d, section, choices) = (self.clone(), section(p), levels.clone());
                menu.connect_selected_notify(move |dd| {
                    if let Some(v) = choices.get(dd.selected() as usize) {
                        d.save(vec![(&section, key, paths::toml_string(v))]);
                    }
                });
                tuned.efforts.push((menu, p.provider, what, levels));
            }
            for (p, note) in &fast {
                let s = switch();
                let title = format!("{} fast mode", p.provider.label());
                s.update_property(&[gtk::accessible::Property::Label(&title)]);
                self.m_tuning.append(&setting_row("\u{f135}", &title, note, &s));
                let (d, section) = (self.clone(), section(p));
                s.connect_active_notify(move |s| d.save(vec![(&section, "fast_mode", s.is_active().to_string())]));
                tuned.fast.push((s, p.provider));
            }
            self.m_tuning.append(&wrapped("Automatic leaves it to the model. More effort takes longer. Each provider keeps its own settings.", &["muted", "small"]));
            self.m_tuned.replace(tuned);
        }
        let tuned = self.m_tuned.borrow();
        for (menu, provider, what, levels) in &tuned.efforts {
            let set = cfg.effort(*provider, *what);
            let shown = levels.iter().position(|l| *l == set).or_else(|| effort::closest(levels, &set).and_then(|c| levels.iter().position(|l| *l == c)));
            menu.set_selected(shown.unwrap_or(0) as u32);
        }
        for (s, provider) in &tuned.fast {
            s.set_active(cfg.tuning(*provider).fast_mode);
        }
        drop(tuned);
        self.suppress.set(was);
    }

    fn render_model_menus(&self) {
        let st = self.state.borrow();
        self.m_fast.set(&st.menu, &st.fast_ref);
        self.m_reason.set(&st.menu, &st.reasoning_ref);
    }

    // ----- engine events -----

    pub fn set_config(self: &Rc<Self>, config: &Config, modes: &[Mode]) {
        {
            let mut st = self.state.borrow_mut();
            st.config = config.clone();
            st.modes = modes.to_vec();
        }
        self.fill_toggles();
        self.render_tuning();
        let practice = config.experimental.interview_practice;
        if !practice && self.stack.visible_child_name().as_deref() == Some("practice") {
            self.go("home");
        }
        if self.stack.visible_child_name().as_deref() == Some("modes") {
            self.render_modes_list();
            let editing = self.state.borrow().editing.clone();
            if let Some(name) = editing {
                if modes.iter().any(|m| m.name == name) {
                    self.edit_mode(Some(name));
                } else {
                    let current = self.state.borrow().mode.clone();
                    self.edit_mode(Some(current));
                }
            }
        }
    }

    pub fn set_mode(&self, name: &str) {
        self.state.borrow_mut().mode = name.to_string();
        self.render_modes_list();
        self.update_active_button();
    }

    pub fn set_listening(&self, on: bool) {
        self.state.borrow_mut().listening = on;
        self.start_btn.set_label(if on { "● Stop session" } else { "Start session" });
        if on {
            self.start_btn.add_css_class("live");
        } else {
            self.start_btn.remove_css_class("live");
        }
    }

    pub fn set_models(self: &Rc<Self>, menu: &[Profile], fast: &str, reasoning: &str, providers: &[ProviderInfo]) {
        {
            let mut st = self.state.borrow_mut();
            st.menu = menu.to_vec();
            st.fast_ref = fast.to_string();
            st.reasoning_ref = reasoning.to_string();
            // Picked in the overlay or with a command, they come only here.
            st.config.ai.fast_model = fast.to_string();
            st.config.ai.reasoning_model = reasoning.to_string();
            st.providers = providers.to_vec();
        }
        self.m_fast.set_providers(providers);
        self.m_reason.set_providers(providers);
        self.render_model_menus();
        self.render_tuning();
        self.render_provider_status();
    }

    /// Each provider's status beside its key field.
    fn render_provider_status(&self) {
        let st = self.state.borrow();
        let describe = |p: Provider| st.providers.iter().find(|i| i.provider == p).map(|i| i.status.describe()).unwrap_or_default();
        for (p, _, status) in &self.m_keys {
            status.set_text(&describe(*p));
        }
        for (p, status) in &self.m_local_status {
            status.set_text(&describe(*p));
        }
    }

    pub fn set_credentials(&self, text: &str) {
        self.m_creds.set_text(text);
    }

    pub fn apply_palette(&self, p: &Palette, shell: &theme::Shell) {
        self.css.load_from_string(&theme::dashboard_css(p, shell));
        let color = |hex: &str| gtk::gdk::RGBA::parse(hex).unwrap_or(gtk::gdk::RGBA::WHITE);
        self.mark_colors.set((color(&p.accent), color(&p.bright_foreground)));
        self.mark.queue_draw();
    }

    pub fn mic_level(&self, level: Option<f32>) {
        match level {
            Some(l) => {
                // RMS of speech is small; scale it so normal speech fills most of the bar.
                let v = ((l as f64) * 6.0).sqrt().clamp(0.0, 1.0);
                self.g_level.set_value(v);
            }
            None => {
                self.g_level.set_value(0.0);
                self.g_test.set_label("Test microphone");
            }
        }
    }

    /// Saves your own Google OAuth client. A different client can't use the
    /// old sign-in, so that's cleared.
    fn save_google_client(&self, id: String, secret: String) {
        if !id.ends_with(".apps.googleusercontent.com") || secret.is_empty() {
            self.toast("That doesn't look like a Google client: the ID ends in .apps.googleusercontent.com, and the secret is needed too.");
            return;
        }
        let mut s: Secrets = paths::load_secrets();
        if s.google_client_id.trim() != id {
            s.google_refresh_token.clear();
            s.google_account.clear();
        }
        s.google_client_id = id;
        s.google_client_secret = secret;
        self.send(EngineCmd::SaveSecrets(s));
        self.c_g_id.set_text("");
        self.c_g_secret.set_text("");
        self.c_g_setup.set_expanded(false);
        self.render_google(&paths::load_secrets().google_account, None);
        self.c_g_status.set_text("Client saved. Now click Sign in with Google.");
    }

    /// Who's signed in with Google, after signing in or out (or a failure).
    pub fn set_google(&self, account: &str, error: Option<&str>) {
        self.render_google(account, error);
        if let Some(e) = error {
            self.toast(e);
        } else if !account.is_empty() {
            self.toast(&format!("Signed in to Google as {account}."));
        }
    }

    fn render_google(&self, account: &str, error: Option<&str>) {
        let s = paths::load_secrets();
        let has_client = !s.google_client_id.trim().is_empty() && !s.google_client_secret.trim().is_empty();
        self.c_g_signin.set_label("\u{f1a0}  Sign in with Google");
        let signed_in = !account.is_empty();
        self.c_g_signout.set_visible(signed_in);
        self.c_g_signout.set_label("Disconnect");
        self.c_g_signin.set_visible(!signed_in);
        // Once connected, the setup is done; disconnecting brings it back.
        self.c_g_setup.set_visible(!signed_in);
        self.c_g_setup.set_expanded(!has_client);
        let text = match (signed_in, error) {
            (_, Some(e)) => format!("\u{f071} {e}"),
            (true, None) => format!("Account connected: {account}"),
            (false, None) if has_client => "Not connected. Your client is set up: click Sign in with Google.".into(),
            (false, None) => "Not connected. Do the one-time setup below, then sign in.".into(),
        };
        self.c_g_status.set_text(&text);
        self.render_accounts(account);
    }

    /// The next meeting on Home, as on Cluely: when, the title, the brief
    /// (or the invite text) and Join. Click it for the meeting page.
    fn meeting_card(self: &Rc<Self>, m: &Meeting, st: &DashState, now: jiff::Timestamp, tz: &jiff::tz::TimeZone) -> gtk::Widget {
        let card = gtk::Box::new(gtk::Orientation::Vertical, 6);
        card.add_css_class("meeting-card");
        let top = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let when = label(&calendar::when_label(m, now, tz), &["muted", "small"]);
        when.set_hexpand(true);
        top.append(&when);
        if let Some(link) = &m.link {
            top.append(&join_button(link, "\u{f03d}  Join meeting"));
        }
        card.append(&top);
        let title = label(&m.title, &["meeting-title"]);
        title.set_wrap(true);
        card.append(&title);
        let brief = st.briefs.get(&m.id).cloned().unwrap_or_default();
        let text = if !brief.trim().is_empty() {
            brief
        } else if st.briefs_writing.contains(&m.id) {
            "Writing a brief\u{2026}".into()
        } else {
            m.description.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ")
        };
        if !text.trim().is_empty() {
            let b = wrapped(&text, &["meeting-brief"]);
            b.set_lines(4);
            b.set_ellipsize(gtk::pango::EllipsizeMode::End);
            card.append(&b);
        }
        let bottom = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let my_name = st.config.profile.name.trim().to_string();
        let people = omarchly_core::meetings::others(m, &paths::load_secrets().google_account)
            .into_iter()
            .filter(|a| my_name.is_empty() || !a.name.trim().eq_ignore_ascii_case(&my_name))
            .count();
        let who = label(
            &if people > 0 { format!("\u{f0c0}  {people} {}", if people == 1 { "other person" } else { "other people" }) } else { String::new() },
            &["muted", "small"],
        );
        who.set_hexpand(true);
        who.set_xalign(0.0);
        bottom.append(&who);
        // The whole card opens the meeting; this is the same for the keyboard.
        let details = gtk::Button::with_label("Details \u{f054}");
        details.add_css_class("link");
        let (d, id) = (self.clone(), m.id.clone());
        details.connect_clicked(move |_| d.open_meeting(&id));
        bottom.append(&details);
        card.append(&bottom);
        card.set_tooltip_text(Some("Open the meeting: the brief, the people and earlier meetings with them"));
        let click = gtk::GestureClick::new();
        let (d, id) = (self.clone(), m.id.clone());
        click.connect_released(move |g, _, _, _| {
            g.set_state(gtk::EventSequenceState::Claimed);
            d.open_meeting(&id);
        });
        card.add_controller(click);
        card.set_cursor_from_name(Some("pointer"));
        card.upcast()
    }

    fn build_meeting(self: &Rc<Self>) -> gtk::Widget {
        let (scroll, content) = page("", "");
        if let Some(first) = content.first_child() {
            content.remove(&first);
        }
        let back = gtk::Button::with_label("\u{f060} Home");
        back.set_halign(gtk::Align::Start);
        back.add_css_class("pill");
        content.append(&back);
        content.append(&self.mv_box);
        let d = self.clone();
        back.connect_clicked(move |_| d.go("home"));
        scroll.upcast()
    }

    fn open_meeting(self: &Rc<Self>, id: &str) {
        self.state.borrow_mut().open_meeting = Some(id.to_string());
        if self.state.borrow().sessions.is_empty() {
            self.state.borrow_mut().sessions = paths::list_sessions();
        }
        let cached = self.state.borrow().briefs.contains_key(id);
        if !cached {
            self.state.borrow_mut().briefs_writing.insert(id.to_string());
            self.send(EngineCmd::MeetingBrief { id: id.to_string(), force: false });
        }
        self.render_meeting_page();
        self.go("meeting");
    }

    /// The meeting page: when, Join, the brief, the people in the call with
    /// earlier meetings and sessions with each, and the invite.
    fn render_meeting_page(self: &Rc<Self>) {
        clear(&self.mv_box);
        let st = self.state.borrow();
        let Some(id) = st.open_meeting.clone() else { return };
        let Some(m) = st.meetings.iter().chain(st.past.iter()).find(|m| m.id == id).cloned() else {
            self.mv_box.append(&label("That meeting isn't in your calendar any more.", &["muted"]));
            return;
        };
        let (now, tz) = (jiff::Timestamp::now(), jiff::tz::TimeZone::system());
        let me = paths::load_secrets().google_account;
        let my_name = st.config.profile.name.clone();
        let top = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let when = label(&calendar::when_label(&m, now, &tz), &["muted"]);
        when.set_hexpand(true);
        top.append(&when);
        if let Some(link) = &m.link {
            top.append(&join_button(link, "\u{f03d}  Join meeting"));
        }
        self.mv_box.append(&top);
        let title = label(&m.title, &["meeting-title", "big"]);
        title.set_wrap(true);
        self.mv_box.append(&title);

        // The brief.
        let brief = st.briefs.get(&id).cloned().unwrap_or_default();
        let writing = st.briefs_writing.contains(&id);
        if !brief.trim().is_empty() {
            let b = wrapped(&brief, &["meeting-brief"]);
            b.set_selectable(true);
            self.mv_box.append(&b);
        } else if writing {
            self.mv_box.append(&wrapped("Writing a brief from the invite and earlier meetings\u{2026}", &["muted"]));
        }
        if let Some(e) = st.brief_errors.get(&id) {
            self.mv_box.append(&wrapped(&format!("\u{f071} Couldn't write the brief: {e}"), &["warn", "small"]));
        }
        let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let rewrite = gtk::Button::with_label(if brief.trim().is_empty() { "Write a brief" } else { "Rewrite the brief" });
        rewrite.add_css_class("link");
        rewrite.set_sensitive(!writing);
        let (d, id2) = (self.clone(), id.clone());
        rewrite.connect_clicked(move |_| {
            {
                let mut st = d.state.borrow_mut();
                st.briefs.remove(&id2);
                st.brief_errors.remove(&id2);
                st.briefs_writing.insert(id2.clone());
            }
            d.send(EngineCmd::MeetingBrief { id: id2.clone(), force: true });
            d.render_meeting_page();
        });
        actions.append(&rewrite);
        let soon = m.start.as_second() - now.as_second() < 15 * 60 && m.end > now;
        if soon && !st.listening {
            let start = gtk::Button::with_label("Start Omarchly for this meeting");
            start.add_css_class("primary");
            let d = self.clone();
            start.connect_clicked(move |_| {
                d.act("show-overlay");
                d.send(EngineCmd::Listen(Switch::On));
            });
            actions.append(&start);
        }
        self.mv_box.append(&actions);

        // People in this call.
        self.mv_box.append(&label("People in this call", &["section-title"]));
        // iCal feeds don't mark you; your Profile name finds you there.
        let people = omarchly_core::meetings::guests(&m, &me, &my_name);
        if people.is_empty() {
            self.mv_box.append(&label("Nobody else is on the invite.", &["muted"]));
        }
        let found = paths::load_people();
        if st.looking_up.contains(&id) {
            self.mv_box.append(&label("Looking them up on the web\u{2026}", &["muted"]));
        } else if people.iter().any(|a| !found.contains_key(&a.email.to_lowercase()) && Lookup::new(a).is_some()) {
            let look = gtk::Button::with_label("\u{f002}  Look them up");
            look.set_halign(gtk::Align::Start);
            look.set_tooltip_text(Some("Searches the web for their name and company, and your fast model reads the pages. Their email address isn't sent."));
            let (d, id) = (self.clone(), id.clone());
            look.connect_clicked(move |b| {
                b.set_sensitive(false);
                d.send(EngineCmd::LookUpPeople(id.clone()));
            });
            self.mv_box.append(&look);
        }
        for a in people {
            let name = omarchly_core::meetings::display_name(a);
            let person = gtk::Box::new(gtk::Orientation::Horizontal, 12);
            let avatar = label(&omarchly_core::meetings::initials(&name), &["avatar"]);
            avatar.set_valign(gtk::Align::Start);
            person.append(&avatar);
            let info = gtk::Box::new(gtk::Orientation::Vertical, 2);
            info.set_hexpand(true);
            let name_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            name_row.append(&label(&name, &["row-title"]));
            if a.organizer {
                name_row.append(&label("Organizer", &["badge"]));
            }
            let r = omarchly_core::meetings::response_label(&a.response);
            if !r.is_empty() {
                name_row.append(&label(r, &["muted", "small"]));
            }
            info.append(&name_row);
            let mut line = a.email.clone();
            if let Some(org) = omarchly_core::meetings::org_domain(&a.email) {
                line.push_str(&format!("  \u{2022}  {org}"));
            }
            let l = label(&line, &["muted", "small"]);
            l.set_selectable(true);
            info.append(&l);
            match found.get(&a.email.to_lowercase()) {
                Some(p) if p.known() => {
                    for (text, classes) in [(p.line(), &[][..]), (p.about.clone(), &["muted"][..])] {
                        if !text.is_empty() {
                            info.append(&wrapped(&text, classes));
                        }
                    }
                    let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
                    row.append(&label("From the web, so check it:", &["muted", "small"]));
                    for (n, url) in p.pages.iter().enumerate() {
                        let b = gtk::Button::with_label(&format!("page {}", n + 1));
                        b.add_css_class("link");
                        b.set_tooltip_text(Some(url));
                        let url = url.clone();
                        b.connect_clicked(move |_| open_uri(&url));
                        row.append(&b);
                    }
                    info.append(&row);
                }
                Some(_) => info.append(&label("The web has nothing certain about them.", &["muted", "small"])),
                None => {}
            }
            // Earlier meetings with them: Omarchly sessions, then calendar events.
            let sessions: Vec<&SessionRecord> = st.sessions.iter().filter(|r| r.with_person(&a.email)).collect();
            let calendar_only: Vec<&Meeting> = omarchly_core::meetings::previous_with(&a.email, &st.past)
                .into_iter()
                .filter(|p| p.id != m.id && !sessions.iter().any(|r| r.meeting.as_ref().is_some_and(|x| x.id == p.id)))
                .collect();
            let total = sessions.len() + calendar_only.len();
            if total > 0 {
                info.append(&label("Previous meetings", &["muted", "small", "prev-title"]));
                for r in sessions.iter().take(5) {
                    let b = gtk::Button::new();
                    b.add_css_class("prev-meeting");
                    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
                    let col = gtk::Box::new(gtk::Orientation::Vertical, 0);
                    col.set_hexpand(true);
                    let t = label(&r.display_title(), &["row-title"]);
                    t.set_ellipsize(gtk::pango::EllipsizeMode::End);
                    col.append(&t);
                    col.append(&label(&format!("{} \u{2022} Omarchly session", day_clock(r.started_unix)), &["muted", "small"]));
                    row.append(&col);
                    row.append(&label("\u{f054}", &["muted"]));
                    b.set_child(Some(&row));
                    let (d, sid) = (self.clone(), r.id.clone());
                    b.connect_clicked(move |_| d.open_session(&sid));
                    info.append(&b);
                }
                for p in calendar_only.iter().take(5) {
                    let row = gtk::Box::new(gtk::Orientation::Vertical, 0);
                    row.add_css_class("prev-meeting");
                    let t = label(&p.title, &["row-title"]);
                    t.set_ellipsize(gtk::pango::EllipsizeMode::End);
                    row.append(&t);
                    row.append(&label(&p.start.to_zoned_datetime(tz.clone()).strftime("%a %d %b, %H:%M").to_string(), &["muted", "small"]));
                    info.append(&row);
                }
                info.append(&label(&format!("{total} total"), &["muted", "small"]));
            }
            person.append(&info);
            self.mv_box.append(&person);
        }

        // The invite itself.
        if !m.location.trim().is_empty() || !m.description.trim().is_empty() {
            self.mv_box.append(&label("From the invite", &["section-title"]));
            if !m.location.trim().is_empty() {
                self.mv_box.append(&wrapped(&format!("\u{f3c5}  {}", m.location.trim()), &["small"]));
            }
            if !m.description.trim().is_empty() {
                let dsc = wrapped(m.description.trim(), &["small"]);
                dsc.set_selectable(true);
                self.mv_box.append(&dsc);
            }
        }
    }

    /// A meeting brief arrived (or is arriving) from the engine.
    pub fn set_looking_up(self: &Rc<Self>, id: &str, done: bool, error: Option<&str>) {
        {
            let mut st = self.state.borrow_mut();
            if done {
                st.looking_up.remove(id);
            } else {
                st.looking_up.insert(id.to_string());
            }
        }
        if let Some(e) = error {
            self.toast(e);
        }
        if self.state.borrow().open_meeting.as_deref() == Some(id) && self.stack.visible_child_name().as_deref() == Some("meeting") {
            self.render_meeting_page();
        }
    }

    pub fn set_brief(self: &Rc<Self>, id: &str, text: &str, done: bool, error: Option<&str>) {
        {
            let mut st = self.state.borrow_mut();
            if !text.trim().is_empty() {
                st.briefs.insert(id.to_string(), text.to_string());
            }
            if done {
                st.briefs_writing.remove(id);
            } else {
                st.briefs_writing.insert(id.to_string());
            }
            match error {
                Some(e) => {
                    st.brief_errors.insert(id.to_string(), e.to_string());
                }
                None => {
                    st.brief_errors.remove(id);
                }
            }
        }
        self.render_meetings();
        if self.state.borrow().open_meeting.as_deref() == Some(id) && self.stack.visible_child_name().as_deref() == Some("meeting") {
            self.render_meeting_page();
        }
    }

    /// Profile > Connected accounts.
    fn render_accounts(&self, account: &str) {
        clear(&self.p_accounts);
        if account.is_empty() {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
            row.append(&label("No accounts connected.", &["muted"]));
            let connect = gtk::Button::with_label("\u{f067}  Connect account");
            connect.add_css_class("link");
            let (stack, settings) = (self.stack.clone(), self.settings_stack.clone());
            connect.connect_clicked(move |_| {
                settings.set_visible_child_name("calendar");
                stack.set_visible_child_name("settings");
            });
            row.append(&connect);
            self.p_accounts.append(&row);
            return;
        }
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        row.append(&label("\u{f1a0}", &["account-glyph"]));
        let t = label(&format!("Google \u{2022} {account}"), &["row-title"]);
        t.set_hexpand(true);
        row.append(&t);
        row.append(&label("Calendar", &["badge"]));
        self.p_accounts.append(&row);
    }

    pub fn set_meetings(self: &Rc<Self>, linked: bool, result: Result<Vec<Meeting>, String>, past: Vec<Meeting>) {
        {
            let mut st = self.state.borrow_mut();
            st.linked = linked;
            st.past = past;
            match result {
                Ok(list) => {
                    st.meetings = list;
                    st.meetings_error = None;
                }
                Err(e) => st.meetings_error = Some(e),
            }
        }
        self.render_meetings();
        if self.stack.visible_child_name().as_deref() == Some("meeting") {
            self.render_meeting_page();
        }
    }

    fn render_meetings(self: &Rc<Self>) {
        let st = self.state.borrow();
        let now = jiff::Timestamp::now();
        let tz = jiff::tz::TimeZone::system();
        clear(&self.meetings_box);
        clear(&self.c_list);
        if !st.linked {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
            row.append(&label("No calendar linked.", &["muted"]));
            let link = gtk::Button::with_label("Link your calendar");
            link.add_css_class("pill");
            let stack = self.stack.clone();
            let settings = self.settings_stack.clone();
            link.connect_clicked(move |_| {
                settings.set_visible_child_name("calendar");
                stack.set_visible_child_name("settings");
            });
            row.append(&link);
            self.meetings_box.prepend(&label("UPCOMING MEETINGS", &["side-title"]));
            self.meetings_box.append(&row);
            self.c_status.set_text("Not connected.");
            self.c_list.append(&label("Connect a calendar to see meetings here.", &["muted"]));
            return;
        }
        match &st.meetings_error {
            Some(e) => {
                self.c_status.set_text(&format!("\u{f071} {e}"));
                self.meetings_box.append(&wrapped(&format!("\u{f071} {e}"), &["warn", "small"]));
            }
            None => self.c_status.set_text(&format!("Connected. {} meeting(s) in the next {} days.", st.meetings.len(), st.config.calendar.days_ahead.max(1))),
        }
        if st.meetings.is_empty() && st.meetings_error.is_none() {
            self.meetings_box.append(&label("No upcoming meetings.", &["muted"]));
            self.c_list.append(&label("No upcoming meetings.", &["muted"]));
        }
        // Home: the next meeting as a card with its brief, then the rest.
        let next = omarchly_core::meetings::next_meeting(&st.meetings, now).cloned();
        if let Some(m) = &next {
            self.meetings_box.append(&self.meeting_card(m, &st, now, &tz));
        }
        let rest: Vec<&Meeting> = st.meetings.iter().filter(|m| Some(&m.id) != next.as_ref().map(|n| &n.id)).take(4).collect();
        if !rest.is_empty() {
            self.meetings_box.append(&label("LATER", &["side-title"]));
        }
        for m in rest {
            let b = gtk::Button::new();
            b.add_css_class("session-row");
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
            let t = label(&m.title, &["row-title"]);
            t.set_hexpand(true);
            t.set_ellipsize(gtk::pango::EllipsizeMode::End);
            row.append(&t);
            row.append(&label(&calendar::when_label(m, now, &tz), &["muted", "small"]));
            b.set_child(Some(&row));
            let (d, id) = (self.clone(), m.id.clone());
            b.connect_clicked(move |_| d.open_meeting(&id));
            self.meetings_box.append(&b);
        }
        // Settings > Calendar: the plain list.
        for m in st.meetings.iter().take(30) {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
            let t = label(&m.title, &["row-title"]);
            t.set_hexpand(true);
            t.set_ellipsize(gtk::pango::EllipsizeMode::End);
            row.append(&t);
            row.append(&label(&calendar::when_label(m, now, &tz), &["muted", "small"]));
            if let Some(link) = &m.link {
                row.append(&join_button(link, "Join"));
            }
            self.c_list.append(&row);
        }
    }

    // ----- sessions -----

    pub fn refresh_sessions(self: &Rc<Self>) {
        let list = paths::list_sessions();
        self.state.borrow_mut().sessions = list;
        self.render_sessions();
    }

    fn render_sessions(self: &Rc<Self>) {
        clear(&self.sessions_box);
        let query = self.search.text().to_string();
        let st = self.state.borrow();
        if let Some((_, name)) = &st.person {
            let all = gtk::Button::with_label(&format!("Sessions with {name}  \u{f00d}"));
            all.set_tooltip_text(Some("Show every session again"));
            all.add_css_class("pill");
            all.set_halign(gtk::Align::Start);
            let d = self.clone();
            all.connect_clicked(move |_| d.filter_person(None));
            self.sessions_box.append(&all);
        } else {
            let people = omarchly_core::history::people(&st.sessions, &query);
            if !people.is_empty() {
                self.sessions_box.append(&label("People", &["day"]));
            }
            for p in people.into_iter().take(5) {
                let name = if p.name.is_empty() { p.email.clone() } else { p.name.clone() };
                let b = gtk::Button::new();
                b.add_css_class("session-row");
                let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
                let title = label(&format!("\u{f007}  {name}"), &["row-title"]);
                title.set_hexpand(true);
                row.append(&title);
                if !p.name.is_empty() {
                    row.append(&label(&p.email, &["muted", "small"]));
                }
                row.append(&label(&if p.sessions == 1 { "1 session".to_string() } else { format!("{} sessions", p.sessions) }, &["muted", "small"]));
                b.set_child(Some(&row));
                let d = self.clone();
                b.connect_clicked(move |_| d.filter_person(Some((p.email.clone(), name.clone()))));
                self.sessions_box.append(&b);
            }
        }
        let shown: Vec<&SessionRecord> =
            st.sessions.iter().filter(|s| s.matches(&query) && st.person.as_ref().is_none_or(|(email, _)| s.with_person(email))).collect();
        if shown.is_empty() {
            let text = if st.sessions.is_empty() {
                "No sessions yet. Press Start session (or SUPER+ALT+M) and they'll appear here, titled and searchable."
            } else {
                "No sessions match. Ask looks for an answer across all of them."
            };
            self.sessions_box.append(&wrapped(text, &["muted"]));
            return;
        }
        let mut last_day = String::new();
        for s in shown {
            let day = day_label(s.started_unix);
            if day != last_day {
                self.sessions_box.append(&label(&day, &["day"]));
                last_day = day;
            }
            let b = gtk::Button::new();
            b.add_css_class("session-row");
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
            let title = label(&s.display_title(), &["row-title"]);
            title.set_hexpand(true);
            title.set_ellipsize(gtk::pango::EllipsizeMode::End);
            row.append(&title);
            if !s.mode.is_empty() {
                row.append(&label(&s.mode, &["muted", "small"]));
            }
            if s.duration_ms > 0 {
                row.append(&label(&duration_badge(s.duration_ms), &["badge"]));
            }
            row.append(&label(&clock(s.started_unix), &["muted", "small"]));
            b.set_child(Some(&row));
            if !s.overview.is_empty() {
                b.set_tooltip_text(Some(&s.overview));
            }
            let (d, id) = (self.clone(), s.id.clone());
            b.connect_clicked(move |_| d.open_session(&id));
            self.sessions_box.append(&b);
        }
    }

    fn filter_person(self: &Rc<Self>, person: Option<(String, String)>) {
        self.state.borrow_mut().person = person;
        self.search.set_text("");
        self.render_sessions();
    }

    /// Asks a question of every saved session, on the home page.
    pub fn ask_history(self: &Rc<Self>, question: &str) {
        {
            let mut st = self.state.borrow_mut();
            st.history_q = Some(question.to_string());
            st.person = None;
        }
        self.search.set_text("");
        self.go("home");
        self.on_history("", false, None, &[]);
        self.send(EngineCmd::AskHistory(question.to_string()));
    }

    /// The answer so far, with the sessions it was drawn from.
    pub fn on_history(self: &Rc<Self>, text: &str, done: bool, error: Option<&str>, sources: &[(String, String)]) {
        // Closed while it was being written.
        let Some(question) = self.state.borrow().history_q.clone() else { return };
        clear(&self.history_box);
        let card = gtk::Box::new(gtk::Orientation::Vertical, 6);
        card.add_css_class("card");
        let head = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let title = wrapped(&question, &["section-title"]);
        title.set_hexpand(true);
        head.append(&title);
        if done && !text.trim().is_empty() {
            let copy = gtk::Button::with_label("Copy");
            let t = text.to_string();
            copy.connect_clicked(move |b| b.clipboard().set_text(&t));
            head.append(&copy);
        }
        let close = gtk::Button::with_label("\u{f00d}");
        close.set_tooltip_text(Some("Close the answer"));
        let d = self.clone();
        close.connect_clicked(move |_| {
            d.state.borrow_mut().history_q = None;
            clear(&d.history_box);
        });
        head.append(&close);
        card.append(&head);
        if done {
            card.append(&markdown_box(text));
        } else {
            card.append(&wrapped(if text.is_empty() { "Reading your sessions…" } else { text }, if text.is_empty() { &["muted"] } else { &[] }));
        }
        if let Some(e) = error {
            card.append(&wrapped(&format!("\u{f071} {e}"), &["error"]));
            let again = gtk::Button::with_label("Try again");
            again.set_halign(gtk::Align::Start);
            let d = self.clone();
            again.connect_clicked(move |_| d.ask_history(&question));
            card.append(&again);
        } else if !sources.is_empty() {
            card.append(&label("Read in full", &["muted", "small"]));
            let row = gtk::FlowBox::builder().selection_mode(gtk::SelectionMode::None).max_children_per_line(4).column_spacing(6).row_spacing(6).build();
            for (id, title) in sources {
                let l = gtk::Label::builder().label(title).ellipsize(gtk::pango::EllipsizeMode::End).max_width_chars(28).build();
                let b = gtk::Button::builder().child(&l).tooltip_text(format!("Open {title}")).build();
                let (d, id) = (self.clone(), id.clone());
                b.connect_clicked(move |_| d.open_session(&id));
                row.insert(&b, -1);
            }
            card.append(&row);
        }
        self.history_box.append(&card);
    }

    pub fn open_session(self: &Rc<Self>, id: &str) {
        self.stop_editing_notes();
        let Some(rec) = paths::load_session(id) else {
            self.toast("That session is gone.");
            self.refresh_sessions();
            return;
        };
        self.show_record(&rec);
        self.sv_tabs.set_visible_child_name(if rec.notes.is_some() || rec.transcript.is_empty() { "notes" } else { "transcript" });
        clear(&self.sv_reply);
        self.sv_ask.set_text("");
        self.state.borrow_mut().current = Some(rec);
        self.go("session");
    }

    fn show_record(self: &Rc<Self>, rec: &SessionRecord) {
        self.sv_title.set_text(&rec.display_title());
        self.sv_title.set_visible(true);
        self.sv_title_entry.set_visible(false);
        let mut meta = vec![rec.started.clone()];
        if rec.duration_ms > 0 {
            meta.push(duration_badge(rec.duration_ms));
        }
        if !rec.mode.is_empty() {
            meta.push(rec.mode.clone());
        }
        meta.push(format!("{} lines", rec.transcript.len()));
        self.sv_meta.set_text(&meta.join("  ·  "));
        self.sv_overview.set_text(&rec.overview);
        self.sv_overview.set_visible(!rec.overview.is_empty());
        self.render_notes(rec.notes.as_deref(), false);
        self.sv_transcript.set_text(&if rec.transcript.is_empty() { "No transcript (nothing was transcribed in this session).".to_string() } else { rec.transcript_text() });
        clear(&self.sv_assistant);
        if rec.exchanges.is_empty() {
            self.sv_assistant.append(&label("No questions were asked in this session.", &["muted"]));
        }
        for e in &rec.exchanges {
            let card = gtk::Box::new(gtk::Orientation::Vertical, 6);
            card.add_css_class("card");
            card.append(&wrapped(&format!("{} · {}", e.title, omarchly_core::transcript::format_clock(e.at_ms)), &["muted", "small"]));
            if !e.request.starts_with('[') {
                card.append(&wrapped(&e.request, &["row-title"]));
            }
            card.append(&markdown_box(&e.answer));
            self.sv_assistant.append(&card);
        }
        self.sv_my_notes.buffer().set_text(&rec.my_notes);
    }

    fn render_notes(self: &Rc<Self>, notes: Option<&str>, streaming: bool) {
        clear(&self.sv_notes);
        match notes {
            Some(n) if streaming => self.sv_notes.append(&wrapped(n, &[])),
            Some(n) => {
                self.sv_notes.append(&markdown_box(n));
                let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
                let edit = gtk::Button::with_label("Edit");
                let again = gtk::Button::with_label("Write the notes again");
                let d = self.clone();
                edit.connect_clicked(move |_| d.edit_notes());
                let d = self.clone();
                again.connect_clicked(move |_| {
                    let edited = d.state.borrow().current.as_ref().is_some_and(|r| r.notes_edited);
                    if edited {
                        let d2 = d.clone();
                        d.confirm("Write the notes again?", "You've edited these notes. New ones replace them, with your changes.", "Write again", move || d2.write_notes());
                    } else {
                        d.write_notes();
                    }
                });
                row.append(&edit);
                row.append(&again);
                self.sv_notes.append(&row);
            }
            None => {
                self.sv_notes.append(&wrapped("No notes yet. Omarchly can write them from the transcript, using this session's mode template.", &["muted"]));
                let write = gtk::Button::with_label("Write notes");
                write.add_css_class("primary");
                write.set_halign(gtk::Align::Start);
                let d = self.clone();
                write.connect_clicked(move |_| d.write_notes());
                self.sv_notes.append(&write);
            }
        }
    }

    /// Shows the notes' Markdown to change. It's saved as you type.
    fn edit_notes(self: &Rc<Self>) {
        let Some(id) = self.state.borrow().current.as_ref().map(|r| r.id.clone()) else { return };
        // As they are now: they may have been written again meanwhile.
        let Some(rec) = paths::load_session(&id) else { return self.toast("That session is gone.") };
        self.notes_edit.take();
        self.sv_notes_text.buffer().set_text(rec.notes.as_deref().unwrap_or_default());
        self.state.borrow_mut().current = Some(rec);
        clear(&self.sv_notes);
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let done = gtk::Button::with_label("Done");
        done.add_css_class("primary");
        let d = self.clone();
        done.connect_clicked(move |_| d.stop_editing_notes());
        row.append(&done);
        self.sv_notes_state.set_text("Saved as you type. Markdown works: **bold**, # heading, - list.");
        row.append(&self.sv_notes_state);
        self.sv_notes.append(&row);
        self.sv_notes.append(&self.sv_notes_text);
        *self.notes_edit.borrow_mut() = Some(NotesEdit { id, timer: None });
        self.sv_notes_text.grab_focus();
    }

    /// Saves a moment after the last key, not with every one.
    fn notes_typed(self: &Rc<Self>) {
        let mut edit = self.notes_edit.borrow_mut();
        let Some(e) = edit.as_mut() else { return };
        if let Some(t) = e.timer.take() {
            t.remove();
        }
        let d = self.clone();
        e.timer = Some(glib::timeout_add_local_once(std::time::Duration::from_millis(700), move || {
            // It has run, so it can't be removed any more.
            if let Some(e) = d.notes_edit.borrow_mut().as_mut() {
                e.timer = None;
            }
            d.save_notes();
        }));
        self.sv_notes_state.set_text("Saving…");
    }

    /// Saves what was typed in the last moment, if anything was.
    pub fn save_notes_now(&self) {
        let timer = self.notes_edit.borrow_mut().as_mut().and_then(|e| e.timer.take());
        if let Some(t) = timer {
            t.remove();
            self.save_notes();
        }
    }

    fn save_notes(&self) {
        let Some(id) = self.notes_edit.borrow().as_ref().map(|e| e.id.clone()) else { return };
        let text = text_of(&self.sv_notes_text);
        let saved = {
            let _lock = paths::sessions_lock();
            match paths::load_session(&id) {
                Some(mut rec) => {
                    rec.edit_notes(&text);
                    paths::write_session(&rec).map(|_| rec).map_err(|e| e.to_string())
                }
                None => Err("the session is gone".into()),
            }
        };
        match saved {
            Ok(rec) => {
                let mut st = self.state.borrow_mut();
                if st.current.as_ref().is_some_and(|r| r.id == id) {
                    st.current = Some(rec);
                }
                self.sv_notes_state.set_text("Saved");
            }
            Err(e) => self.sv_notes_state.set_text(&format!("\u{f071} Not saved: {e}")),
        }
    }

    /// Back to the notes as they read.
    fn stop_editing_notes(self: &Rc<Self>) {
        self.save_notes_now();
        let Some(edit) = self.notes_edit.take() else { return };
        let rec = paths::load_session(&edit.id);
        self.render_notes(rec.as_ref().and_then(|r| r.notes.as_deref()), false);
        if let Some(rec) = rec {
            self.state.borrow_mut().current = Some(rec);
        }
    }

    fn write_notes(self: &Rc<Self>) {
        self.session_ask(SessionAsk::Notes);
    }

    fn session_ask(self: &Rc<Self>, kind: SessionAsk) {
        let Some(id) = self.state.borrow().current.as_ref().map(|r| r.id.clone()) else { return };
        if matches!(kind, SessionAsk::Email | SessionAsk::Question(_)) {
            clear(&self.sv_reply);
            self.sv_reply.append(&label(if kind == SessionAsk::Email { "Drafting a follow-up email…" } else { "Thinking…" }, &["muted"]));
        }
        self.send(EngineCmd::SessionAsk { id, kind });
    }

    fn ask_current(self: &Rc<Self>) {
        let q = self.sv_ask.text().trim().to_string();
        if q.is_empty() {
            return;
        }
        self.session_ask(SessionAsk::Question(q));
    }

    fn save_title(self: &Rc<Self>) {
        let title = self.sv_title_entry.text().trim().to_string();
        if !title.is_empty() {
            self.update_current(|r| r.title = title.clone());
        }
        let rec = self.state.borrow().current.clone();
        if let Some(r) = rec {
            self.sv_title.set_text(&r.display_title());
        }
        self.sv_title.set_visible(true);
        self.sv_title_entry.set_visible(false);
    }

    /// Changes the open session and saves it.
    fn update_current(self: &Rc<Self>, f: impl FnOnce(&mut SessionRecord)) {
        let Some(id) = self.state.borrow().current.as_ref().map(|r| r.id.clone()) else { return };
        let lock = paths::sessions_lock();
        let Some(mut rec) = paths::load_session(&id) else { return };
        f(&mut rec);
        let written = paths::write_session(&rec);
        drop(lock);
        match written {
            Ok(_) => {
                self.state.borrow_mut().current = Some(rec);
                self.refresh_sessions();
            }
            Err(e) => self.toast(&format!("Couldn't save: {e}")),
        }
    }

    pub fn on_reply(self: &Rc<Self>, id: &str, kind: &str, text: &str, done: bool, error: Option<&str>) {
        let current = self.state.borrow().current.as_ref().map(|r| r.id.clone());
        if current.as_deref() != Some(id) {
            return;
        }
        if let Some(e) = error {
            let problem = wrapped(&format!("\u{f071} {e}"), &["error"]);
            if kind != "notes" {
                clear(&self.sv_reply);
                self.sv_reply.append(&problem);
            } else if self.notes_edit.borrow().is_none() {
                // With what there was before, and the button to try again.
                let notes = self.state.borrow().current.as_ref().and_then(|r| r.notes.clone());
                self.render_notes(notes.as_deref(), false);
                self.sv_notes.prepend(&problem);
            }
            return;
        }
        match kind {
            "notes" => {
                if done {
                    if let Some(rec) = paths::load_session(id) {
                        self.state.borrow_mut().current = Some(rec);
                    }
                }
                if self.notes_edit.borrow().is_some() {
                    // What you're typing stays; it's what gets saved.
                } else if text.is_empty() && !done {
                    clear(&self.sv_notes);
                    self.sv_notes.append(&label("Writing notes…", &["muted"]));
                } else {
                    self.render_notes(Some(text), !done);
                }
            }
            "title" if done => {
                if let Some(rec) = paths::load_session(id) {
                    self.sv_title.set_text(&rec.display_title());
                    self.sv_overview.set_text(&rec.overview);
                    self.sv_overview.set_visible(!rec.overview.is_empty());
                    self.state.borrow_mut().current = Some(rec);
                }
            }
            "email" | "question" => {
                self.state.borrow_mut().reply_text = text.to_string();
                clear(&self.sv_reply);
                let card = gtk::Box::new(gtk::Orientation::Vertical, 6);
                card.add_css_class("card");
                card.append(&label(if kind == "email" { "Follow-up email" } else { "Answer" }, &["section-title"]));
                if done {
                    card.append(&markdown_box(text));
                } else {
                    card.append(&wrapped(text, &[]));
                }
                if done {
                    let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
                    let copy = gtk::Button::with_label("Copy");
                    let t = text.to_string();
                    copy.connect_clicked(move |b| b.clipboard().set_text(&t));
                    row.append(&copy);
                    if kind == "email" {
                        let open_mail = gtk::Button::with_label("Open in mail app");
                        let (subject, body) = mail::split_email(text);
                        let uri = mail::mailto(&subject, &body);
                        open_mail.connect_clicked(move |_| open_uri(&uri));
                        let gmail = gtk::Button::with_label("Send with Gmail");
                        gmail.set_tooltip_text(Some("Opens the draft in Gmail in your browser. You add who it's for and send it."));
                        let d = self.clone();
                        gmail.connect_clicked(move |b| {
                            let draft = mail::gmail(&subject, &body);
                            if draft.paste_body {
                                b.clipboard().set_text(&body);
                                d.toast("The email is too long to fill in for you. It's copied: paste it into Gmail.");
                            }
                            open_uri(&draft.url);
                        });
                        row.append(&gmail);
                        row.append(&open_mail);
                    }
                    card.append(&row);
                }
                self.sv_reply.append(&card);
            }
            _ => {}
        }
    }

    // ----- modes -----

    fn render_modes_list(&self) {
        clear(&self.modes_list);
        let st = self.state.borrow();
        for m in &st.modes {
            let b = gtk::Button::new();
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            let l = label(&format!("\u{f15b} {}", m.label), &[]);
            l.set_hexpand(true);
            l.set_ellipsize(gtk::pango::EllipsizeMode::End);
            row.append(&l);
            if m.name == st.mode {
                row.append(&label("\u{f00c}", &["ok"]));
            }
            b.set_child(Some(&row));
            b.add_css_class("flat");
            if st.editing.as_deref() == Some(m.name.as_str()) {
                b.add_css_class("selected");
            }
            let name = m.name.clone();
            b.connect_clicked(move |btn| {
                let _ = btn.activate_action("win.edit-mode", Some(&name.to_variant()));
            });
            self.modes_list.append(&b);
        }
    }

    /// Loads a mode into the editor (None: a new, empty mode).
    fn edit_mode(self: &Rc<Self>, name: Option<String>) {
        self.ensure_edit_action();
        let mode = name.as_ref().and_then(|n| self.state.borrow().modes.iter().find(|m| &m.name == n).cloned());
        self.state.borrow_mut().editing = mode.as_ref().map(|m| m.name.clone());
        match &mode {
            Some(m) => {
                self.me_name.set_text(&m.label);
                self.me_prompt.buffer().set_text(&m.prompt);
            }
            None => {
                self.me_name.set_text("");
                self.me_prompt.buffer().set_text("");
            }
        }
        self.clear_sections();
        // A new mode starts with the standard template, as on Cluely.
        let notes = mode.as_ref().map(|m| m.notes.clone()).unwrap_or_else(prompts::standard_notes);
        for n in &notes {
            self.add_section_row(&n.title, &n.instructions);
        }
        self.render_mode_files();
        self.update_active_button();
        self.render_modes_list();
        if mode.is_none() {
            self.me_name.grab_focus();
        }
    }

    /// Mode rows are buttons inside a list that is rebuilt often; a window
    /// action keeps their handler simple.
    fn ensure_edit_action(self: &Rc<Self>) {
        if self.window.lookup_action("edit-mode").is_some() {
            return;
        }
        let action = gio::SimpleAction::new("edit-mode", Some(glib::VariantTy::STRING));
        let d = Rc::downgrade(self);
        action.connect_activate(move |_, v| {
            if let (Some(d), Some(name)) = (d.upgrade(), v.and_then(|v| v.get::<String>())) {
                d.edit_mode(Some(name));
            }
        });
        self.window.add_action(&action);
    }

    fn update_active_button(&self) {
        let st = self.state.borrow();
        let active = st.editing.is_some() && st.editing.as_deref() == Some(st.mode.as_str());
        self.me_active.set_label(if active { "\u{f00c} Active" } else { "Set active" });
        self.me_active.set_sensitive(!active);
        let deletable = st.editing.as_ref().map(|n| paths::mode_has_folder(n)).unwrap_or(false);
        let builtin = st.editing.as_ref().map(|n| prompts::builtin_modes().iter().any(|m| &m.name == n)).unwrap_or(false);
        self.me_delete.set_label(if builtin { "Reset to default" } else { "Delete mode" });
        self.me_delete.set_visible(deletable);
    }

    /// Adds a section card: its title in bold, what to put in it below,
    /// both edited in place, and a button to remove it.
    fn add_section_row(self: &Rc<Self>, title: &str, instructions: &str) -> SectionRow {
        let card = gtk::Box::new(gtk::Orientation::Vertical, 2);
        card.add_css_class("card");
        card.add_css_class("note-card");
        let head = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let t = gtk::Entry::builder().placeholder_text("Section title").text(title).hexpand(true).has_frame(false).build();
        t.add_css_class("note-title");
        let x = gtk::Button::with_label("\u{f00d}");
        x.add_css_class("flat");
        x.add_css_class("note-remove");
        x.set_tooltip_text(Some("Remove this section"));
        x.set_valign(gtk::Align::Start);
        head.append(&t);
        head.append(&x);
        let i = gtk::TextView::builder().wrap_mode(gtk::WrapMode::WordChar).accepts_tab(false).build();
        i.add_css_class("note-text");
        i.buffer().set_text(instructions);
        // A text view measures nothing until it has some height, so start it
        // at two lines; it grows from there to fit what's written.
        let line = i.create_pango_layout(Some("Ag")).pixel_size().1.max(14);
        i.set_size_request(-1, line * 2);
        i.update_property(&[gtk::accessible::Property::Label("What to put in this section")]);
        card.append(&head);
        card.append(&i);
        self.me_sections.append(&card);
        let d = Rc::downgrade(self);
        let c2 = card.clone();
        x.connect_clicked(move |_| {
            if let Some(d) = d.upgrade() {
                d.me_section_rows.borrow_mut().retain(|(c, _, _)| c != &c2);
                d.me_sections.remove(&c2);
                d.refresh_sections_state();
            }
        });
        let row = (card, t, i);
        self.me_section_rows.borrow_mut().push(row.clone());
        self.refresh_sections_state();
        row
    }

    /// One of your answer styles: its name over how it should sound.
    fn add_style_row(self: &Rc<Self>, name: &str, prompt: &str) -> SectionRow {
        let card = gtk::Box::new(gtk::Orientation::Vertical, 2);
        card.add_css_class("card");
        card.add_css_class("note-card");
        let head = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let n = gtk::Entry::builder().placeholder_text("Style name, e.g. Pirate").text(name).hexpand(true).has_frame(false).build();
        n.add_css_class("note-title");
        let x = gtk::Button::with_label("\u{f00d}");
        x.add_css_class("flat");
        x.add_css_class("note-remove");
        x.set_tooltip_text(Some("Remove this style (Save styles to keep the change)"));
        x.set_valign(gtk::Align::Start);
        head.append(&n);
        head.append(&x);
        let i = gtk::TextView::builder().wrap_mode(gtk::WrapMode::WordChar).accepts_tab(false).build();
        i.add_css_class("note-text");
        i.buffer().set_text(prompt);
        i.update_property(&[gtk::accessible::Property::Label("How answers in this style should sound")]);
        let line = i.create_pango_layout(Some("Ag")).pixel_size().1.max(14);
        i.set_size_request(-1, line * 2);
        card.append(&head);
        card.append(&i);
        self.p_styles.append(&card);
        let d = Rc::downgrade(self);
        let c2 = card.clone();
        x.connect_clicked(move |_| {
            if let Some(d) = d.upgrade() {
                d.p_style_rows.borrow_mut().retain(|(c, _, _)| c != &c2);
                d.p_styles.remove(&c2);
            }
        });
        let row = (card, n, i);
        self.p_style_rows.borrow_mut().push(row.clone());
        row
    }

    /// Removes every section card (Remove template).
    fn clear_sections(&self) {
        for (card, _, _) in self.me_section_rows.borrow_mut().drain(..) {
            self.me_sections.remove(&card);
        }
        self.refresh_sections_state();
    }

    /// The empty note and "Remove template" follow whether there are cards.
    fn refresh_sections_state(&self) {
        let any = !self.me_section_rows.borrow().is_empty();
        self.me_sections.set_visible(any);
        self.me_sections_empty.set_visible(!any);
        self.me_remove_template.set_visible(any);
    }

    fn render_mode_files(self: &Rc<Self>) {
        clear(&self.me_files);
        let Some(name) = self.state.borrow().editing.clone() else {
            self.me_files.append(&label("Save the mode to add files.", &["muted", "small"]));
            return;
        };
        let files = paths::mode_files(&name);
        if files.is_empty() {
            self.me_files.append(&label("No reference files.", &["muted", "small"]));
        }
        for f in files {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            row.add_css_class("card");
            let size = std::fs::metadata(&f).map(|m| omarchly_core::attach::human_bytes(m.len())).unwrap_or_default();
            let n = label(&format!("\u{f15b} {}", f.file_name().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default()), &[]);
            n.set_hexpand(true);
            n.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
            row.append(&n);
            row.append(&label(&size, &["muted", "small"]));
            let x = gtk::Button::with_label("Remove");
            let d = Rc::downgrade(self);
            x.connect_clicked(move |_| {
                let _ = std::fs::remove_file(&f);
                if let Some(d) = d.upgrade() {
                    d.render_mode_files();
                    d.send(EngineCmd::ModesChanged);
                }
            });
            row.append(&x);
            self.me_files.append(&row);
        }
    }

    /// Saves the editor's mode. Returns its name.
    fn save_mode(self: &Rc<Self>) -> Option<String> {
        let label_text = self.me_name.text().trim().to_string();
        if label_text.is_empty() {
            self.toast("Give the mode a name first.");
            return None;
        }
        let editing = self.state.borrow().editing.clone();
        let name = match editing {
            Some(n) => n,
            None => {
                let base = prompts::slug(&label_text);
                let taken: Vec<String> = self.state.borrow().modes.iter().map(|m| m.name.clone()).collect();
                let mut name = base.clone();
                let mut i = 2;
                while taken.contains(&name) {
                    name = format!("{base}-{i}");
                    i += 1;
                }
                name
            }
        };
        let sections: Vec<NoteSection> = self
            .me_section_rows
            .borrow()
            .iter()
            .map(|(_, t, i)| NoteSection { title: t.text().trim().to_string(), instructions: text_of(i).trim().to_string() })
            .filter(|n| !n.title.is_empty())
            .collect();
        let (notes, free_form_notes) = prompts::store_notes(sections);
        let mode = CustomMode { name: name.clone(), label: label_text, prompt: text_of(&self.me_prompt).trim().to_string(), notes, free_form_notes };
        if let Err(e) = paths::save_mode(&mode) {
            self.toast(&format!("Couldn't save the mode: {e}"));
            return None;
        }
        self.state.borrow_mut().editing = Some(name.clone());
        self.send(EngineCmd::ModesChanged);
        self.render_mode_files();
        self.update_active_button();
        Some(name)
    }

    fn new_from_template(self: &Rc<Self>, t: &CustomMode) {
        self.edit_mode(None);
        self.me_name.set_text(&t.label);
        self.me_prompt.buffer().set_text(&t.prompt);
        self.clear_sections();
        for n in &t.notes {
            self.add_section_row(&n.title, &n.instructions);
        }
    }

    fn pick_mode_files(self: &Rc<Self>) {
        let dialog = gtk::FileDialog::builder().title("Add reference files").modal(true).build();
        let d = self.clone();
        dialog.open_multiple(Some(&self.window), None::<&gio::Cancellable>, move |res| {
            let Ok(list) = res else { return };
            let files: Vec<PathBuf> = (0..list.n_items()).filter_map(|i| list.item(i).and_downcast::<gio::File>()).filter_map(|f| f.path()).collect();
            d.add_mode_files(files);
        });
    }

    fn add_mode_files(self: &Rc<Self>, files: Vec<PathBuf>) {
        if files.is_empty() {
            return;
        }
        let Some(name) = self.save_mode() else { return };
        let mut added = 0;
        for f in files {
            match paths::add_mode_file(&name, &f) {
                Ok(_) => added += 1,
                Err(e) => self.toast(&e),
            }
        }
        if added > 0 {
            self.toast(&format!("Added {added} file(s)."));
        }
        self.render_mode_files();
        self.send(EngineCmd::ModesChanged);
    }

    // ----- keybinds -----

    fn set_binding(&self, id: &str, value: &str) {
        let value = if value.trim().is_empty() { "none" } else { value.trim() };
        let mut map: BTreeMap<String, String> = paths::load_keybinds();
        if Some(value) == keybinds::default_for(id) {
            map.remove(id);
        } else {
            map.insert(id.to_string(), value.to_string());
        }
        for (rid, entry, record) in self.k_rows.borrow().iter() {
            if rid == id {
                entry.set_text(value);
                record.set_label("Record");
            }
        }
        match paths::save_keybinds(&map) {
            Ok(()) => {
                if hyprland::running() {
                    hyprland::hyprctl(vec!["reload".into()]);
                    self.k_status.set_text("Saved. Hyprland reloaded with the new shortcut.");
                } else {
                    self.k_status.set_text("Saved. It takes effect the next time Hyprland loads its config.");
                }
            }
            Err(e) => self.k_status.set_text(&format!("Couldn't save: {e}")),
        }
    }

    fn on_key(&self, key: gtk::gdk::Key, mods: gtk::gdk::ModifierType) -> glib::Propagation {
        use gtk::gdk::{Key, ModifierType};
        let Some(id) = self.capturing.borrow().clone() else {
            if matches!(key, Key::k | Key::K) && mods.contains(ModifierType::CONTROL_MASK) {
                self.act("palette");
                return glib::Propagation::Stop;
            }
            return glib::Propagation::Proceed;
        };
        match key {
            Key::Escape => {
                *self.capturing.borrow_mut() = None;
                for (_, _, record) in self.k_rows.borrow().iter() {
                    record.set_label("Record");
                }
                self.k_status.set_text("Cancelled.");
            }
            Key::BackSpace | Key::Delete => {
                *self.capturing.borrow_mut() = None;
                self.set_binding(&id, "none");
            }
            _ => {
                let m = Mods {
                    super_: mods.intersects(ModifierType::SUPER_MASK | ModifierType::META_MASK | ModifierType::HYPER_MASK),
                    ctrl: mods.contains(ModifierType::CONTROL_MASK),
                    alt: mods.contains(ModifierType::ALT_MASK),
                    shift: mods.contains(ModifierType::SHIFT_MASK),
                };
                let name = key.to_lower().name().map(|n| n.to_string()).unwrap_or_default();
                match keybinds::combo(m, &name) {
                    Some(c) => {
                        *self.capturing.borrow_mut() = None;
                        self.set_binding(&id, &c);
                    }
                    None => return glib::Propagation::Stop, // a modifier alone: keep waiting
                }
            }
        }
        glib::Propagation::Stop
    }

    // ----- updates -----

    fn check_updates(self: &Rc<Self>, b: &gtk::Button) {
        let Some(dir) = paths::source_dir() else {
            self.g_update.set_text("Omarchly doesn't know where it was installed from. Run git pull && ./install.sh in the project folder to update.");
            return;
        };
        let install = b.label().as_deref() == Some("Update now");
        if install && self.state.borrow().listening {
            self.g_update.set_text("Stop the session first: updating restarts Omarchly.");
            return;
        }
        b.set_sensitive(false);
        self.g_update.set_text("Checking GitHub…");
        let (d, b) = (self.clone(), b.clone());
        glib::spawn_future_local(async move {
            let folder = dir.clone();
            let result = gio::spawn_blocking(move || updates::check(&folder)).await.unwrap_or_else(|_| Err("the check crashed".into()));
            b.set_sensitive(true);
            b.set_label("Check for updates");
            let text = match result {
                Err(e) => format!("Couldn't check: {e}"),
                Ok(Found { new: 0, own_changes: false }) => "You're up to date.".into(),
                Ok(Found { new: 0, own_changes: true }) => "You're up to date. Your copy also has changes that aren't on GitHub.".into(),
                Ok(_) if install => {
                    if updates::install(&dir) {
                        // It would cover the terminal.
                        d.window.set_visible(false);
                        "Updating in the terminal that just opened. Omarchly restarts when it's done.".into()
                    } else {
                        format!("Couldn't open a terminal. Run this yourself: cd {} && git pull && ./install.sh", dir.display())
                    }
                }
                Ok(Found { new, own_changes }) => {
                    b.set_label("Update now");
                    let changes = if new == 1 { "1 new change".into() } else { format!("{new} new changes") };
                    let lost = if own_changes { " Your copy has changes that aren't on GitHub, and the update replaces it." } else { "" };
                    format!("{changes} on GitHub. Update now opens a terminal that builds and installs the newest version, which takes a few minutes.{lost}")
                }
            };
            d.g_update.set_text(&text);
        });
    }
}

impl Movable for Dashboard {
    fn window(&self) -> gtk::ApplicationWindow {
        self.window.clone()
    }

    fn is_layer(&self) -> bool {
        self.private
    }

    fn monitor(&self) -> Option<gtk::gdk::Monitor> {
        let moved_to = self.dragged.borrow().as_ref().and_then(|(_, m)| m.clone()).filter(|m| m.is_valid());
        moved_to.or_else(|| self.window.surface().and_then(|s| WidgetExt::display(&self.window).monitor_at_surface(&s)))
    }

    fn stay_on(&self, monitor: &gtk::gdk::Monitor) {
        if let Some(at) = self.margins() {
            self.dragged.replace(Some((at, Some(monitor.clone()))));
        }
    }

    fn margins(&self) -> Option<(i32, i32)> {
        let (_, _, w, h) = screen_of(&self.monitor()?);
        // In the middle until it's dragged.
        Some(self.dragged.borrow().as_ref().map_or(((w - self.window.width()) / 2, (h - self.window.height()) / 2), |(at, _)| *at))
    }

    fn set_margins(&self, (left, top): (i32, i32)) {
        let Some(mon) = self.monitor() else { return };
        let (_, _, w, h) = screen_of(&mon);
        let at = (left.clamp(0, (w - self.window.width()).max(0)), top.clamp(0, (h - 40).max(0)));
        let moved_to = self.dragged.borrow().as_ref().and_then(|(_, m)| m.clone());
        self.dragged.replace(Some((at, moved_to)));
        layer_shell::place(&self.window, at);
        self.window.queue_draw();
    }

    fn origin(&self, monitor: &gtk::gdk::Monitor) -> (i32, i32) {
        // It is placed from the edge of the monitor: see `ignore_bars`.
        let (x, y, ..) = screen_of(monitor);
        (x, y)
    }

    fn put_on_screen(&self, monitor: &gtk::gdk::Monitor, margins: (i32, i32)) {
        self.dragged.replace(Some((margins, Some(monitor.clone()))));
        self.set_margins(margins);
        layer_shell::set_monitor(&self.window, Some(monitor));
    }
}
