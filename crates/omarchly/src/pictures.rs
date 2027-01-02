//! Formulas, diagrams and colored code in answers. Pictures are drawn off
//! the main thread and kept, so an answer that is still being written
//! doesn't wait for them; their text shows until they're ready.

use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use omarchly_core::highlight;
use omarchly_core::picture::{self, Kind, Look, Picture};
use omarchly_core::theme::Palette;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Pictures kept for showing again.
const KEPT: usize = 60;
/// A diagram this wide still fits the overlay.
const MARGINS: i32 = 70;

/// A widget with the theme's colors in it, and how to draw it in new ones.
struct Shown {
    widget: glib::WeakRef<gtk::Widget>,
    redraw: Rc<dyn Fn()>,
}

/// What a picture is of, and the picture, or None when it can't be drawn.
type Drawn = ((Kind, String), Option<gdk::Paintable>);

thread_local! {
    static LOOK: RefCell<Look> = RefCell::new(Look { palette: Palette::default(), text_px: 13.0, width: 560.0, scale: 2.0 });
    /// Counts looks, so a picture drawn for an old one isn't used.
    static VERSION: Cell<u64> = const { Cell::new(0) };
    static DRAWN: RefCell<Vec<Drawn>> = const { RefCell::new(Vec::new()) };
    static SHOWN: RefCell<Vec<Shown>> = const { RefCell::new(Vec::new()) };
}

/// Takes the theme's colors and the text size. What's on screen is redrawn
/// when they changed.
pub fn set_look(palette: &Palette, text_px: f64, panel_width: i32) {
    let look = Look { palette: palette.clone(), text_px: text_px as f32, width: (panel_width - MARGINS).max(280) as f32, scale: 2.0 };
    if LOOK.with_borrow(|l| *l == look) {
        return;
    }
    LOOK.set(look);
    VERSION.set(VERSION.get() + 1);
    DRAWN.with_borrow_mut(Vec::clear);
    let all: Vec<Rc<dyn Fn()>> = SHOWN.with_borrow_mut(|s| {
        s.retain(|w| w.widget.upgrade().is_some());
        s.iter().map(|w| w.redraw.clone()).collect()
    });
    for redraw in all {
        redraw();
    }
}

/// Draws it now, and again whenever the colors change.
fn keep_drawn(widget: &impl IsA<gtk::Widget>, redraw: impl Fn() + 'static) {
    redraw();
    SHOWN.with_borrow_mut(|s| {
        // An answer replaces its last block with every few words.
        if s.len() % 64 == 63 {
            s.retain(|w| w.widget.upgrade().is_some());
        }
        s.push(Shown { widget: widget.upcast_ref::<gtk::Widget>().downgrade(), redraw: Rc::new(redraw) });
    });
}

/// A label with code in the theme's colors.
pub fn code_label(lang: &str, code: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(code));
    let weak = l.downgrade();
    let (lang, code) = (lang.to_string(), code.to_string());
    keep_drawn(&l, move || {
        let Some(l) = weak.upgrade() else { return };
        match LOOK.with_borrow(|look| highlight::markup(&lang, &code, &look.palette)) {
            Some(markup) => l.set_markup(&markup),
            None => l.set_text(&code),
        }
    });
    l
}

/// The picture of a formula or a diagram. `plain` shows its text: until it's
/// drawn, and for good when it can't be.
pub fn picture(kind: Kind, source: &str, plain: impl IsA<gtk::Widget>) -> gtk::Widget {
    let holder = gtk::Box::new(gtk::Orientation::Vertical, 0);
    holder.append(&plain);
    let weak = holder.downgrade();
    let source = source.to_string();
    let plain: gtk::Widget = plain.upcast();
    keep_drawn(&holder, move || {
        let Some(holder) = weak.upgrade() else { return };
        let key = (kind, source.clone());
        if let Some(done) = DRAWN.with_borrow(|d| d.iter().find(|(k, _)| *k == key).map(|(_, p)| p.clone())) {
            put(&holder, &plain, done.as_ref(), &source);
            return;
        }
        let (weak, plain) = (holder.downgrade(), plain.clone());
        let (look, version) = (LOOK.with_borrow(Look::clone), VERSION.get());
        glib::spawn_future_local(async move {
            let source = key.1.clone();
            let result = gio::spawn_blocking(move || picture::draw(kind, &source, &look)).await;
            if VERSION.get() != version {
                // The colors changed meanwhile: it's being drawn again.
                return;
            }
            let drawn = result.ok().and_then(Result::ok).and_then(paintable);
            if let Some(holder) = weak.upgrade() {
                put(&holder, &plain, drawn.as_ref(), &key.1);
            }
            DRAWN.with_borrow_mut(|d| {
                d.push((key, drawn));
                let extra = d.len().saturating_sub(KEPT);
                d.drain(..extra);
            });
        });
    });
    holder.upcast()
}

fn put(holder: &gtk::Box, plain: &gtk::Widget, drawn: Option<&gdk::Paintable>, source: &str) {
    while let Some(child) = holder.first_child() {
        holder.remove(&child);
    }
    let Some(drawn) = drawn else {
        holder.append(plain);
        return;
    };
    let p = gtk::Picture::for_paintable(drawn);
    p.set_can_shrink(false);
    p.set_halign(gtk::Align::Start);
    p.set_alternative_text(Some(source));
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Automatic)
        .vscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .child(&p)
        .build();
    holder.append(&scroll);
}

fn paintable(p: Picture) -> Option<gdk::Paintable> {
    let (columns, rows) = (p.columns as i32, p.rows as i32);
    let bytes = glib::Bytes::from_owned(p.pixels);
    let texture = gdk::MemoryTexture::new(columns, rows, gdk::MemoryFormat::R8g8b8a8Premultiplied, &bytes, p.columns as usize * 4);
    // At its real size, with the extra pixels for dense screens.
    let snapshot = gtk::Snapshot::new();
    snapshot.append_scaled_texture(&texture, gtk::gsk::ScalingFilter::Trilinear, &gtk::graphene::Rect::new(0.0, 0.0, p.width, p.height));
    snapshot.to_paintable(Some(&gtk::graphene::Size::new(p.width, p.height)))
}
