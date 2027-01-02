//! The model menu: a button showing the current model and a popover that
//! searches every model as you type.
//!
//! GTK's dropdown search compared the raw label text, so it missed
//! "opus 5.5" in "claude-opus-5-5" and couldn't search by provider, model
//! id or "local". This searches with [`models::search`], which forgives
//! case, punctuation and word order and ranks the best matches first.
//!
//! The current model only changes when you pick one (click it, or Enter on
//! the highlighted row); closing the popover keeps it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::glib;
use gtk::prelude::*;
use omarchly_core::models::{self, Entry, Profile, Provider, ProviderInfo, Status, ALL_PROVIDERS};

type PickFn = Box<dyn Fn(&Profile)>;
type SetupFn = Box<dyn Fn(Provider)>;
type OpenFn = Box<dyn Fn(bool)>;

pub struct ModelPicker {
    pub button: gtk::MenuButton,
    current: gtk::Label,
    popover: gtk::Popover,
    entry: gtk::SearchEntry,
    list: gtk::ListBox,
    scroll: gtk::ScrolledWindow,
    empty: gtk::Label,
    menu: RefCell<Vec<Profile>>,
    selected: RefCell<String>,
    /// The rows shown, in order.
    shown: RefCell<Vec<Entry>>,
    /// Provider filter buttons, and which provider is picked (None: all).
    provider_row: gtk::Box,
    provider: Cell<Option<Provider>>,
    /// How each provider stands; every provider is listed, set up or not.
    statuses: RefCell<Vec<ProviderInfo>>,
    on_setup: RefCell<Option<SetupFn>>,
    /// A new menu that arrived while the popover was open: applied on close
    /// so the list doesn't change under the cursor.
    pending: RefCell<Option<Vec<Profile>>>,
    open: Cell<bool>,
    on_pick: RefCell<Option<PickFn>>,
    on_open: RefCell<Option<OpenFn>>,
}

/// What the menu shows for a model.
pub fn display(p: &Profile) -> String {
    if p.vision {
        p.label.clone()
    } else {
        format!("{}  (text only)", p.label)
    }
}

impl ModelPicker {
    /// `button_chars` caps the button's text; the list is wider.
    pub fn new(button_chars: i32) -> Rc<Self> {
        let current = gtk::Label::new(Some("No models"));
        current.set_ellipsize(gtk::pango::EllipsizeMode::End);
        current.set_max_width_chars(button_chars);
        current.set_xalign(0.0);
        current.set_hexpand(true);
        let inner = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        inner.append(&current);
        let arrow = gtk::Image::from_icon_name("pan-down-symbolic");
        arrow.add_css_class("arrow");
        inner.append(&arrow);

        let entry = gtk::SearchEntry::new();
        entry.set_placeholder_text(Some("Search models \u{b7} Tab: next provider"));
        // Filter on every keystroke rather than after GTK's default pause.
        entry.set_search_delay(0);
        let list = gtk::ListBox::new();
        list.set_selection_mode(gtk::SelectionMode::Single);
        list.add_css_class("model-list");
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .min_content_height(80)
            .max_content_height(360)
            .propagate_natural_height(true)
            .propagate_natural_width(true)
            .child(&list)
            .build();
        let empty = gtk::Label::new(None);
        empty.add_css_class("muted");
        empty.set_wrap(true);
        empty.set_max_width_chars(40);
        empty.set_visible(false);
        let body = gtk::Box::new(gtk::Orientation::Vertical, 4);
        body.add_css_class("model-picker");
        let provider_row = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        provider_row.add_css_class("providers");
        let providers_scroll = gtk::ScrolledWindow::builder().vscrollbar_policy(gtk::PolicyType::Never).hscrollbar_policy(gtk::PolicyType::Automatic).propagate_natural_height(true).child(&provider_row).build();
        body.append(&providers_scroll);
        body.append(&entry);
        body.append(&scroll);
        body.append(&empty);
        let popover = gtk::Popover::builder().child(&body).has_arrow(false).build();
        popover.add_css_class("menu");

        let button = gtk::MenuButton::new();
        button.set_child(Some(&inner));
        button.set_popover(Some(&popover));
        button.set_hexpand(true);
        button.add_css_class("model-button");

        let p = Rc::new(ModelPicker {
            button,
            current,
            popover,
            entry,
            list,
            scroll,
            empty,
            menu: RefCell::new(Vec::new()),
            selected: RefCell::new(String::new()),
            shown: RefCell::new(Vec::new()),
            provider_row,
            provider: Cell::new(None),
            statuses: RefCell::new(Vec::new()),
            on_setup: RefCell::new(None),
            pending: RefCell::new(None),
            open: Cell::new(false),
            on_pick: RefCell::new(None),
            on_open: RefCell::new(None),
        });
        p.wire();
        p
    }

    fn wire(self: &Rc<Self>) {
        let me = Rc::downgrade(self);
        self.popover.connect_show(move |_| {
            let Some(p) = me.upgrade() else { return };
            p.open.set(true);
            if let Some(f) = &*p.on_open.borrow() {
                f(true);
            }
            // Open on every provider, so the current model is in view.
            p.provider.set(None);
            p.entry.set_text("");
            p.render_providers();
            p.filter();
            p.entry.grab_focus();
        });
        let me = Rc::downgrade(self);
        self.popover.connect_closed(move |_| {
            let Some(p) = me.upgrade() else { return };
            p.open.set(false);
            if let Some(menu) = p.pending.take() {
                *p.menu.borrow_mut() = menu;
                p.render_button();
            }
            if let Some(f) = &*p.on_open.borrow() {
                f(false);
            };
        });
        let me = Rc::downgrade(self);
        self.entry.connect_search_changed(move |_| {
            if let Some(p) = me.upgrade() {
                p.filter();
            }
        });
        // Enter picks the highlighted row.
        let me = Rc::downgrade(self);
        self.entry.connect_activate(move |_| {
            if let Some(p) = me.upgrade() {
                if let Some(row) = p.list.selected_row() {
                    p.pick_row(row.index());
                }
            }
        });
        // Escape closes and keeps the current model.
        let me = Rc::downgrade(self);
        self.entry.connect_stop_search(move |_| {
            if let Some(p) = me.upgrade() {
                p.popover.popdown();
            }
        });
        // Up and Down move the highlight while typing stays in the search.
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let me = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, _| {
            use gtk::gdk::Key;
            let Some(p) = me.upgrade() else { return glib::Propagation::Proceed };
            // Tab and Shift+Tab switch provider; typing stays in the search.
            if matches!(key, Key::Tab | Key::KP_Tab | Key::ISO_Left_Tab) {
                p.cycle_provider(if key == Key::ISO_Left_Tab { -1 } else { 1 });
                return glib::Propagation::Stop;
            }
            let step = match key {
                Key::Down | Key::KP_Down => 1,
                Key::Up | Key::KP_Up => -1,
                Key::Page_Down | Key::KP_Page_Down => 8,
                Key::Page_Up | Key::KP_Page_Up => -8,
                _ => return glib::Propagation::Proceed,
            };
            p.move_highlight(step);
            glib::Propagation::Stop
        });
        self.entry.add_controller(keys);
        let me = Rc::downgrade(self);
        self.list.connect_row_activated(move |_, row| {
            if let Some(p) = me.upgrade() {
                p.pick_row(row.index());
            }
        });
    }

    /// Called with the model when the user picks one.
    pub fn connect_pick(&self, f: impl Fn(&Profile) + 'static) {
        *self.on_pick.borrow_mut() = Some(Box::new(f));
    }

    /// Called when the menu opens (its search needs the keyboard) and closes.
    pub fn connect_open(&self, f: impl Fn(bool) + 'static) {
        *self.on_open.borrow_mut() = Some(Box::new(f));
    }

    pub fn is_open(&self) -> bool {
        self.open.get()
    }

    /// Called with a provider that isn't set up when its row is picked:
    /// the place to open Settings.
    pub fn connect_setup(&self, f: impl Fn(Provider) + 'static) {
        *self.on_setup.borrow_mut() = Some(Box::new(f));
    }

    /// How each provider stands. Shown at once, even while open: a status
    /// changing doesn't move the rows under the cursor.
    pub fn set_providers(self: &Rc<Self>, list: &[ProviderInfo]) {
        *self.statuses.borrow_mut() = list.to_vec();
        if self.open.get() {
            self.render_providers();
        }
    }

    fn status_of(&self, p: Provider) -> Option<Status> {
        self.statuses.borrow().iter().find(|i| i.provider == p).map(|i| i.status.clone())
    }

    /// Every provider, in registry order.
    fn all_providers(&self) -> Vec<Provider> {
        let list: Vec<Provider> = self.statuses.borrow().iter().map(|i| i.provider).collect();
        if list.is_empty() { ALL_PROVIDERS.to_vec() } else { list }
    }

    /// Replaces the models and which one is current. Doesn't call the pick
    /// handler. While the popover is open the new list waits until it closes.
    pub fn set(&self, menu: &[Profile], selected: &str) {
        *self.selected.borrow_mut() = selected.to_string();
        if self.open.get() {
            *self.pending.borrow_mut() = Some(menu.to_vec());
        } else {
            *self.menu.borrow_mut() = menu.to_vec();
        }
        self.render_button();
    }

    pub fn set_tooltip(&self, text: &str) {
        self.button.set_tooltip_text(Some(text));
    }

    fn render_button(&self) {
        let selected = self.selected.borrow();
        let menu = self.menu.borrow();
        let text = match menu.iter().find(|p| p.reference == *selected) {
            Some(p) => display(p),
            None if selected.is_empty() && menu.is_empty() => "No models".to_string(),
            None if selected.is_empty() => "Choose a model".to_string(),
            None => selected.clone(),
        };
        self.current.set_text(&text);
    }

    /// "All", then a button for every provider, set up or not: a dot for
    /// connected, a ring for not set up, an exclamation mark for not
    /// reachable, and how many models each has.
    fn render_providers(self: &Rc<Self>) {
        while let Some(c) = self.provider_row.first_child() {
            self.provider_row.remove(&c);
        }
        let counts = models::providers_in(&self.menu.borrow());
        let count = |p: Provider| counts.iter().find(|(q, _)| *q == p).map(|(_, n)| *n).unwrap_or(0);
        let total: usize = counts.iter().map(|(_, n)| n).sum();
        let mut choices: Vec<(Option<Provider>, String, String, &str)> = vec![(None, format!("All {total}"), "Every provider".into(), "connected")];
        for p in self.all_providers() {
            let status = self.status_of(p);
            let (glyph, class) = match &status {
                Some(Status::Unconfigured(_)) => ("\u{25cb}", "unconfigured"),
                Some(Status::Disconnected(_)) => ("!", "disconnected"),
                _ if count(p) > 0 => ("\u{25cf}", "connected"),
                Some(_) => ("\u{25cf}", "connected"),
                None => ("\u{25cb}", "unconfigured"),
            };
            let n = count(p);
            let text = if n > 0 { format!("{glyph} {} {n}", p.label()) } else { format!("{glyph} {}", p.label()) };
            let tip = format!("{}: {}", p.label(), status.map(|s| s.describe()).unwrap_or_else(|| "checking\u{2026}".into()));
            choices.push((Some(p), text, tip, class));
        }
        for (choice, text, tip, class) in choices {
            let b = gtk::Button::with_label(&text);
            b.add_css_class("flat");
            b.add_css_class(class);
            b.set_tooltip_text(Some(&tip));
            b.set_focus_on_click(false);
            b.set_focusable(false);
            if choice == self.provider.get() {
                b.add_css_class("active");
            }
            let me = Rc::downgrade(self);
            b.connect_clicked(move |_| {
                if let Some(p) = me.upgrade() {
                    p.provider.set(choice);
                    p.render_providers();
                    p.filter();
                    p.entry.grab_focus();
                }
            });
            self.provider_row.append(&b);
        }
    }

    fn cycle_provider(self: &Rc<Self>, step: i32) {
        let mut choices: Vec<Option<Provider>> = vec![None];
        choices.extend(self.all_providers().into_iter().map(Some));
        let at = choices.iter().position(|c| *c == self.provider.get()).unwrap_or(0) as i32;
        let n = choices.len() as i32;
        self.provider.set(choices[((at + step) % n + n) as usize % n as usize]);
        self.render_providers();
        self.filter();
    }

    /// Shows the models matching the search, best first, and highlights the
    /// current model (or, while searching, the best match).
    fn filter(&self) {
        while let Some(row) = self.list.row_at_index(0) {
            self.list.remove(&row);
        }
        let query = self.entry.text().to_string();
        let menu = self.menu.borrow();
        let hits = models::picker_entries(&menu, &self.all_providers(), &query, self.provider.get());
        let selected = self.selected.borrow().clone();
        for entry in &hits {
            let row = gtk::ListBoxRow::new();
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            let (title, detail, tip) = match *entry {
                Entry::Model(i) => {
                    let p = &menu[i];
                    if p.reference == selected {
                        row.add_css_class("current");
                    }
                    (display(p), p.reference.clone(), p.reference.clone())
                }
                Entry::Setup(p) => {
                    row.add_css_class("setup");
                    let status = self.status_of(p).map(|s| s.describe()).unwrap_or_else(|| "checking\u{2026}".into());
                    (format!("{} \u{b7} {status}", p.label()), "open Settings".into(), format!("{}: {status}. Enter opens Settings > Models & keys.", p.label()))
                }
            };
            let name = gtk::Label::new(Some(&title));
            name.set_xalign(0.0);
            name.set_hexpand(true);
            name.set_ellipsize(gtk::pango::EllipsizeMode::End);
            name.set_max_width_chars(48);
            if row.has_css_class("current") {
                name.add_css_class("current");
            }
            line.append(&name);
            let where_ = gtk::Label::new(Some(&detail));
            where_.add_css_class("muted");
            where_.add_css_class("small");
            where_.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
            where_.set_max_width_chars(28);
            line.append(&where_);
            row.set_child(Some(&line));
            row.set_tooltip_text(Some(&tip));
            self.list.append(&row);
        }
        let none = hits.is_empty();
        self.scroll.set_visible(!none);
        self.empty.set_visible(none);
        if none {
            self.empty.set_text(if menu.is_empty() {
                "No models yet. Add a key in Settings, or start Ollama or LM Studio."
            } else if self.provider.get().is_some() {
                "No models match here. Tab to another provider, or try a model id."
            } else {
                "No models match. Try a provider, a model id, or \u{201c}local\u{201d}."
            });
        }
        let highlight = if query.trim().is_empty() { hits.iter().position(|e| matches!(*e, Entry::Model(i) if menu[i].reference == selected)).unwrap_or(0) } else { 0 };
        *self.shown.borrow_mut() = hits;
        drop(menu);
        if let Some(row) = self.list.row_at_index(highlight as i32) {
            self.list.select_row(Some(&row));
            self.reveal(&row);
        }
    }

    fn move_highlight(&self, step: i32) {
        let count = self.shown.borrow().len() as i32;
        if count == 0 {
            return;
        }
        let at = self.list.selected_row().map(|r| r.index()).unwrap_or(-1);
        let next = (at + step).clamp(0, count - 1);
        if let Some(row) = self.list.row_at_index(next) {
            self.list.select_row(Some(&row));
            self.reveal(&row);
        }
    }

    /// Scrolls just enough to show `row`.
    fn reveal(&self, row: &gtk::ListBoxRow) {
        let adj = self.scroll.vadjustment();
        let list = self.list.clone();
        let row = row.clone();
        // Rows have no size until laid out; wait a frame when they're new.
        glib::idle_add_local_once(move || {
            let Some(b) = row.compute_bounds(&list) else { return };
            let (top, bottom) = (b.y() as f64, (b.y() + b.height()) as f64);
            let page = adj.page_size();
            if top < adj.value() {
                adj.set_value(top);
            } else if bottom > adj.value() + page {
                adj.set_value(bottom - page);
            }
        });
    }

    fn pick_row(&self, index: i32) {
        let entry = self.shown.borrow().get(index.max(0) as usize).copied();
        let profile = match entry {
            Some(Entry::Model(i)) => self.menu.borrow().get(i).cloned(),
            Some(Entry::Setup(provider)) => {
                self.popover.popdown();
                if let Some(f) = self.on_setup.borrow().as_ref() {
                    f(provider);
                }
                return;
            }
            None => None,
        };
        let Some(p) = profile else { return };
        *self.selected.borrow_mut() = p.reference.clone();
        self.render_button();
        self.popover.popdown();
        if let Some(f) = self.on_pick.borrow().as_ref() {
            f(&p);
        }
    }
}
