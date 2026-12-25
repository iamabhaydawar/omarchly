//! The command palette: a search box over everything Omarchly can do, at the
//! top of the overlay's panel. It only draws and filters; `ui.rs` fills it
//! with items and runs the one picked. Matching is in
//! `omarchly_core::history::palette_score`.

use gtk::glib;
use gtk::prelude::*;
use omarchly_core::history::palette_score;
use std::cell::RefCell;
use std::rc::Rc;

/// Most rows shown at once.
const MAX_ROWS: usize = 40;
const LIST_HEIGHT: i32 = 280;

/// What a command needs of the keyboard once the palette closes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    /// Nothing: it goes back to the app you were in.
    Return,
    /// The overlay keeps it (it opens the question box or a file dialog).
    Keep,
    /// Another Omarchly window takes it.
    Elsewhere,
}

#[derive(Clone)]
pub struct Item {
    pub label: String,
    /// Shown on the right: the group or the shortcut.
    pub hint: String,
    pub keywords: String,
    pub focus: Focus,
    pub run: Rc<dyn Fn()>,
}

type PickFn = Rc<dyn Fn(Item)>;
type AskFn = Rc<dyn Fn(&str) -> Vec<Item>>;

pub struct CommandPalette {
    pub rev: gtk::Revealer,
    pub entry: gtk::Entry,
    list: gtk::ListBox,
    scroll: gtk::ScrolledWindow,
    items: RefCell<Vec<Item>>,
    shown: RefCell<Vec<Item>>,
    pick: RefCell<Option<PickFn>>,
    /// Rows for the typed text itself ("Ask: ...").
    ask: RefCell<Option<AskFn>>,
}

impl CommandPalette {
    pub fn new() -> Rc<CommandPalette> {
        let card = gtk::Box::new(gtk::Orientation::Vertical, 6);
        card.add_css_class("palette");
        let entry = gtk::Entry::builder().placeholder_text("Search for a command, or type a question").hexpand(true).build();
        let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Browse).activate_on_single_click(true).build();
        list.add_css_class("palette-list");
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .max_content_height(LIST_HEIGHT)
            .child(&list)
            .build();
        card.append(&entry);
        card.append(&scroll);
        // No animation: the search box can only take the keyboard once shown.
        let rev = gtk::Revealer::builder().transition_duration(0).child(&card).build();
        let p = Rc::new(CommandPalette {
            rev,
            entry,
            list,
            scroll,
            items: RefCell::new(Vec::new()),
            shown: RefCell::new(Vec::new()),
            pick: RefCell::new(None),
            ask: RefCell::new(None),
        });

        let q = Rc::downgrade(&p);
        p.entry.connect_changed(move |_| {
            if let Some(p) = q.upgrade() {
                p.render();
            }
        });
        let q = Rc::downgrade(&p);
        p.entry.connect_activate(move |_| {
            let Some(p) = q.upgrade() else { return };
            if let Some(row) = p.list.selected_row() {
                p.picked(row.index());
            }
        });
        let q = Rc::downgrade(&p);
        p.list.connect_row_activated(move |_, row| {
            if let Some(p) = q.upgrade() {
                p.picked(row.index());
            }
        });
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let q = Rc::downgrade(&p);
        keys.connect_key_pressed(move |_, key, _, mods| {
            let Some(p) = q.upgrade() else { return glib::Propagation::Proceed };
            let plain = !mods.intersects(gtk::gdk::ModifierType::CONTROL_MASK | gtk::gdk::ModifierType::ALT_MASK);
            match key {
                gtk::gdk::Key::Up if plain => p.step(-1),
                gtk::gdk::Key::Down | gtk::gdk::Key::Tab if plain => p.step(1),
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
        p.entry.add_controller(keys);
        p
    }

    pub fn connect_pick(&self, f: PickFn) {
        *self.pick.borrow_mut() = Some(f);
    }

    pub fn connect_ask(&self, f: AskFn) {
        *self.ask.borrow_mut() = Some(f);
    }

    pub fn is_open(&self) -> bool {
        self.rev.reveals_child()
    }

    pub fn open(&self, items: Vec<Item>) {
        *self.items.borrow_mut() = items;
        self.entry.set_text("");
        self.render();
        self.rev.set_reveal_child(true);
    }

    pub fn close(&self) {
        self.rev.set_reveal_child(false);
    }

    fn picked(&self, index: i32) {
        let item = self.shown.borrow().get(index.max(0) as usize).cloned();
        let f = self.pick.borrow().clone();
        if let (Some(item), Some(f)) = (item, f) {
            f(item);
        }
    }

    fn render(&self) {
        let query = self.entry.text().trim().to_string();
        let mut shown: Vec<Item> = if query.is_empty() {
            self.items.borrow().clone()
        } else {
            let items = self.items.borrow();
            let mut scored: Vec<(i32, &Item)> = items.iter().filter_map(|i| palette_score(&query, &i.label, &i.keywords).map(|s| (s, i))).collect();
            // Stable: equal scores keep the menu's order.
            scored.sort_by_key(|(s, _)| std::cmp::Reverse(*s));
            scored.into_iter().map(|(_, i)| i.clone()).collect()
        };
        shown.truncate(MAX_ROWS);
        if !query.is_empty() {
            let ask = self.ask.borrow().clone();
            if let Some(ask) = ask {
                shown.extend(ask(&query));
            }
        }
        while let Some(row) = self.list.row_at_index(0) {
            self.list.remove(&row);
        }
        for item in &shown {
            let b = gtk::Box::new(gtk::Orientation::Horizontal, 10);
            let l = gtk::Label::builder().label(&item.label).xalign(0.0).hexpand(true).ellipsize(gtk::pango::EllipsizeMode::End).build();
            let h = gtk::Label::new(Some(&item.hint));
            h.add_css_class("palette-hint");
            b.append(&l);
            b.append(&h);
            // The keyboard stays in the search box.
            let row = gtk::ListBoxRow::builder().child(&b).can_focus(false).build();
            self.list.append(&row);
        }
        *self.shown.borrow_mut() = shown;
        self.list.select_row(self.list.row_at_index(0).as_ref());
        self.scroll.vadjustment().set_value(0.0);
    }

    fn step(&self, by: i32) {
        let n = self.shown.borrow().len() as i32;
        if n == 0 {
            return;
        }
        let at = self.list.selected_row().map(|r| r.index()).unwrap_or(-by);
        let Some(row) = self.list.row_at_index((at + by).rem_euclid(n)) else { return };
        self.list.select_row(Some(&row));
        if let Some(b) = row.compute_bounds(&self.list) {
            let (top, bottom) = (b.y() as f64, (b.y() + b.height()) as f64);
            let adj = self.scroll.vadjustment();
            if top < adj.value() {
                adj.set_value(top);
            } else if bottom > adj.value() + adj.page_size() {
                adj.set_value(bottom - adj.page_size());
            }
        }
    }
}
