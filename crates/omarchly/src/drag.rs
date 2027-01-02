//! Dragging Omarchly's windows with the mouse.
//!
//! The compositor moves a normal window. A private one, or an overlay that
//! leaves the keyboard alone, is a layer surface,
//! which no compositor moves, so it follows the pointer here. A layer
//! surface also belongs to one monitor and is cut off at its edge, so while
//! it is dragged a copy shows the rest on the others.

use crate::hyprland;
use crate::layer_shell::{self, Screen};
use gtk::gdk::Monitor;
use gtk::prelude::*;
use gtk::{glib, graphene};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

pub trait Movable {
    fn window(&self) -> gtk::ApplicationWindow;
    /// Whether it is a layer surface.
    fn is_layer(&self) -> bool;
    /// The monitor a private window is on.
    fn monitor(&self) -> Option<Monitor>;
    /// Remembers that monitor. Partly over another one, a window can seem to
    /// be there.
    fn stay_on(&self, monitor: &Monitor);
    /// How far a private window is from that monitor's left and top edges.
    fn margins(&self) -> Option<(i32, i32)>;
    /// Moves it there, or as near as it can go and stay on the monitor.
    fn set_margins(&self, margins: (i32, i32));
    fn put_on_screen(&self, monitor: &Monitor, margins: (i32, i32));
    /// Where margins on a monitor are measured from, on the desktop.
    fn origin(&self, monitor: &Monitor) -> (i32, i32);
}

pub fn screen_of(m: &Monitor) -> Screen {
    let g = m.geometry();
    (g.x(), g.y(), g.width(), g.height())
}

pub fn monitors(w: &impl IsA<gtk::Widget>) -> Vec<Monitor> {
    WidgetExt::display(w).monitors().iter::<Monitor>().flatten().collect()
}

/// A mouse press, and the drag it may become. Everything is counted from
/// the press, so no step can be counted twice.
#[derive(Clone, Copy, Default)]
struct Drag {
    /// Whether a private window is following the pointer.
    on: bool,
    /// Where the pointer was on the desktop, when Hyprland can say. The
    /// gesture measures from the window, which moves, and its idea of where
    /// the pointer is can be from before the last move.
    pointer: Option<(i32, i32)>,
    /// How far the pointer has gone, as the gesture tells it.
    gone: (i32, i32),
    /// The private window's corner on the desktop at the press.
    corner: (i32, i32),
    /// Where the pointer took hold, from the window's corner.
    held: (i32, i32),
}

impl Drag {
    fn distance(&self) -> (i32, i32) {
        match (self.pointer, self.pointer.and_then(|_| hyprland::pointer())) {
            (Some(from), Some(to)) => (to.0 - from.0, to.1 - from.1),
            _ => self.gone,
        }
    }

    fn corner_now(&self, (dx, dy): (i32, i32)) -> (i32, i32) {
        (self.corner.0 + dx, self.corner.1 + dy)
    }
}

/// A private window being dragged, and its copies on the other monitors.
struct Across {
    window: gtk::ApplicationWindow,
    /// Where its margins are measured from.
    origin: (i32, i32),
    screens: Vec<Screen>,
    /// One for each other monitor.
    copies: Vec<(Screen, gtk::Window)>,
}

impl Across {
    fn new(window: gtk::ApplicationWindow, origin: (i32, i32), from: &Monitor) -> Across {
        let all = monitors(&window);
        let copies = all.iter().filter(|m| *m != from).map(|m| (screen_of(m), copy_of(&window, m))).collect();
        Across { window, origin, screens: all.iter().map(screen_of).collect(), copies }
    }

    /// Shows the window with its corner at `at` on the desktop, or as near
    /// as it can be and stay on the screens.
    fn show(&self, at: (i32, i32)) {
        let size = (self.window.width(), self.window.height());
        let at = layer_shell::keep_on_desktop(&self.screens, at, size.0);
        layer_shell::place(&self.window, (at.0 - self.origin.0, at.1 - self.origin.1));
        self.window.queue_draw();
        for (screen, copy) in &self.copies {
            let on = layer_shell::overlap(*screen, at, size) > 0;
            if on {
                layer_shell::place(copy, (at.0 - screen.0, at.1 - screen.1));
                copy.queue_draw();
            }
            copy.set_visible(on);
        }
    }
}

/// A live picture of a private window, just as private, on another monitor.
/// The mouse and the keyboard pass it by.
fn copy_of(window: &gtk::ApplicationWindow, monitor: &Monitor) -> gtk::Window {
    let picture = gtk::Picture::for_paintable(&gtk::WidgetPaintable::new(Some(window)));
    picture.set_can_shrink(false);
    let copy = gtk::Window::builder().decorated(false).resizable(false).css_classes(["omarchly-across"]).child(&picture).build();
    layer_shell::init(&copy, &layer_shell::namespace(window), layer_shell::Layer::Overlay, layer_shell::Keyboard::Never);
    layer_shell::ignore_bars(&copy);
    layer_shell::set_monitor(&copy, Some(monitor));
    copy.connect_realize(|w| {
        let pass = |s: &gtk::gdk::Surface| s.set_input_region(Some(&gtk::cairo::Region::create()));
        if let Some(surface) = w.surface() {
            pass(&surface);
            surface.connect_layout(move |s, _, _| pass(s));
        }
    });
    copy
}

/// Lets the mouse drag `window` by `handle`. A press becomes a drag only
/// once it has moved, so what's on the handle still takes a click. With
/// `over_buttons` a drag can start on a button too, and nothing on the
/// handle may need dragging itself; without, it starts where nothing under
/// the pointer wants the drag (text, sliders, scroll bars).
pub fn wire<T: Movable + 'static>(window: &Rc<T>, handle: &impl IsA<gtk::Widget>, over_buttons: bool) {
    let handle = handle.clone().upcast::<gtk::Widget>();
    let drag = Rc::new(Cell::new(Drag::default()));
    let gesture = gtk::GestureDrag::new();
    gesture.set_propagation_phase(if over_buttons { gtk::PropagationPhase::Capture } else { gtk::PropagationPhase::Bubble });

    let state = drag.clone();
    let t = window.clone();
    gesture.connect_drag_begin(move |g, _, _| {
        // A menu's own surface: its clicks pass through here as well.
        if g.current_event().and_then(|e| e.surface()) != t.window().surface() {
            g.set_state(gtk::EventSequenceState::Denied);
            return;
        }
        state.set(Drag { pointer: hyprland::pointer(), ..Drag::default() });
    });

    let across: Rc<RefCell<Option<Rc<Across>>>> = Rc::default();
    let (state, shown, t, h) = (drag.clone(), across.clone(), window.clone(), handle.clone());
    gesture.connect_drag_update(move |g, dx, dy| {
        let d = Drag { gone: (dx.round() as i32, dy.round() as i32), ..state.get() };
        state.set(d);
        if d.on {
            return;
        }
        let (x, y) = d.distance();
        if !h.drag_check_threshold(0, 0, x, y) {
            return;
        }
        let w = t.window();
        let Some(held) = g.start_point().and_then(|(x, y)| h.compute_point(&w, &graphene::Point::new(x as f32, y as f32))) else { return };
        // Takes the press away from the button under it.
        g.set_state(gtk::EventSequenceState::Claimed);
        if !t.is_layer() {
            let (Some(surface), Some(device)) = (w.surface(), g.current_event_device()) else { return };
            if let Ok(top) = surface.downcast::<gtk::gdk::Toplevel>() {
                top.begin_move(&device, g.current_button() as i32, held.x() as f64, held.y() as f64, g.current_event_time());
                // The release goes to the compositor, not here.
                g.reset();
            }
            return;
        }
        let (Some(from), Some(margins)) = (t.monitor(), t.margins()) else { return };
        t.stay_on(&from);
        let origin = t.origin(&from);
        state.set(Drag { on: true, corner: (origin.0 + margins.0, origin.1 + margins.1), held: (held.x() as i32, held.y() as i32), ..d });
        let across = Rc::new(Across::new(w, origin, &from));
        shown.replace(Some(across.clone()));
        let state = state.clone();
        h.add_tick_callback(move |_, _| {
            let d = state.get();
            if !d.on {
                return glib::ControlFlow::Break;
            }
            across.show(d.corner_now(d.distance()));
            glib::ControlFlow::Continue
        });
    });

    let t = window.clone();
    gesture.connect_drag_end(move |_, dx, dy| {
        let d = Drag { gone: (dx.round() as i32, dy.round() as i32), ..drag.take() };
        if let Some(across) = across.take().filter(|_| d.on) {
            // Changing monitor takes the surface down, which GTK can't have
            // happen while it is handling the release.
            let (t, distance) = (t.clone(), d.distance());
            glib::idle_add_local_once(move || {
                if t.is_layer() && across.window.is_visible() {
                    land(&*t, &across, d, distance);
                }
                // Until the window is up where its copy is.
                glib::timeout_add_local_once(Duration::from_millis(80), move || across.copies.iter().for_each(|(_, c)| c.destroy()));
            });
        }
    });
    handle.add_controller(gesture);
}

/// The end of a drag: the window goes to the monitor it was taken to.
fn land(t: &impl Movable, across: &Across, d: Drag, distance: (i32, i32)) {
    let Some(from) = t.monitor() else { return };
    let size = (across.window.width(), across.window.height());
    let at = layer_shell::keep_on_desktop(&across.screens, d.corner_now(distance), size.0);
    let pointer = match d.pointer {
        Some((x, y)) => (x + distance.0, y + distance.1),
        None => (at.0 + d.held.0, at.1 + d.held.1),
    };
    let to = layer_shell::landing(&across.screens, screen_of(&from), pointer, at, size);
    match monitors(&across.window).iter().find(|m| **m != from && screen_of(m) == to) {
        Some(monitor) => {
            let at = layer_shell::keep_whole(to, at, size);
            let origin = t.origin(monitor);
            t.put_on_screen(monitor, (at.0 - origin.0, at.1 - origin.1));
        }
        None => t.set_margins((at.0 - across.origin.0, at.1 - across.origin.1)),
    }
}
