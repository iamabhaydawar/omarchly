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
use omarchly_core::models::{self, Profile, Provider};

type PickFn = Box<dyn Fn(&Profile)>;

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
    /// Menu positions of the rows shown, in order.
    shown: RefCell<Vec<usize>>,
    /// Provider filter buttons, and which provider is picked (None: all).
    providers: gtk::Box,
    provider: Cell<Option<Provider>>,
    /// A new menu that arrived while the popover was open: applied on close
    /// so the list doesn't change under the cursor.
    pending: RefCell<Option<Vec<Profile>>>,
    open: Cell<bool>,
    on_pick: RefCell<Option<PickFn>>,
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
        let providers = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        providers.add_css_class("providers");
        let providers_scroll = gtk::ScrolledWindow::builder().vscrollbar_policy(gtk::PolicyType::Never).hscrollbar_policy(gtk::PolicyType::Automatic).propagate_natural_height(true).child(&providers).build();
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
            providers,
            provider: Cell::new(None),
            pending: RefCell::new(None),
            open: Cell::new(false),
            on_pick: RefCell::new(None),
        });
        p.wire();
        p
    }

    fn wire(self: &Rc<Self>) {
        let me = Rc::downgrade(self);
        self.popover.connect_show(move |_| {
            let Some(p) = me.upgrade() else { return };
            p.open.set(true);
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

    /// One button per provider in the menu, after "All".
    fn render_providers(self: &Rc<Self>) {
        while let Some(c) = self.providers.first_child() {
            self.providers.remove(&c);
        }
        let list = models::providers_in(&self.menu.borrow());
        if self.provider.get().is_some_and(|p| !list.iter().any(|(q, _)| *q == p)) {
            self.provider.set(None);
        }
        let total: usize = list.iter().map(|(_, n)| n).sum();
        let mut choices: Vec<(Option<Provider>, String)> = vec![(None, format!("All {total}"))];
        choices.extend(list.iter().map(|(p, n)| (Some(*p), format!("{} {n}", p.label()))));
        for (choice, text) in choices {
            let b = gtk::Button::with_label(&text);
            b.add_css_class("flat");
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
            self.providers.append(&b);
        }
        // One provider: the row would only repeat it.
        self.providers.parent().and_then(|v| v.parent()).inspect(|w| w.set_visible(list.len() > 1));
    }

    fn cycle_provider(self: &Rc<Self>, step: i32) {
        let mut choices: Vec<Option<Provider>> = vec![None];
        choices.extend(models::providers_in(&self.menu.borrow()).into_iter().map(|(p, _)| Some(p)));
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
        let hits = models::search_in(&menu, &query, self.provider.get());
        let selected = self.selected.borrow().clone();
        for &i in &hits {
            let p = &menu[i];
            let row = gtk::ListBoxRow::new();
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            let name = gtk::Label::new(Some(&display(p)));
            name.set_xalign(0.0);
            name.set_hexpand(true);
            name.set_ellipsize(gtk::pango::EllipsizeMode::End);
            name.set_max_width_chars(48);
            line.append(&name);
            let where_ = gtk::Label::new(Some(&p.reference));
            where_.add_css_class("muted");
            where_.add_css_class("small");
            where_.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
            where_.set_max_width_chars(28);
            line.append(&where_);
            if p.reference == selected {
                row.add_css_class("current");
                name.add_css_class("current");
            }
            row.set_child(Some(&line));
            row.set_tooltip_text(Some(&p.reference));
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
        let highlight = if query.trim().is_empty() { hits.iter().position(|&i| menu[i].reference == selected).unwrap_or(0) } else { 0 };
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
        let profile = {
            let shown = self.shown.borrow();
            let menu = self.menu.borrow();
            shown.get(index.max(0) as usize).and_then(|&i| menu.get(i)).cloned()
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
