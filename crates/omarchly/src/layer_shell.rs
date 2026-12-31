//! Private windows: Wayland layer surfaces, the kind Omarchy's own bar,
//! menus and launcher use.
//!
//! A layer surface is not an app window, so it isn't in the dock, the
//! workspace indicators, the window switcher or a screen-share picker's
//! window list. Omarchly uses one for the overlay and the dashboard while
//! undetectable mode is on, and normal windows otherwise. The process
//! itself stays visible to `ps`, system monitors and security tools.
//!
//! This binds the few functions it needs from libgtk4-layer-shell (the
//! `gtk4-layer-shell` package), which must load before libwayland-client:
//! linking it into the binary does that.

use gtk::glib::translate::ToGlibPtr;
use gtk::prelude::*;
use std::ffi::{c_char, c_int, CString};

/// The namespace Hyprland's layer rule in omarchly.lua blacks out of
/// whole-screen shares and leaves out of workspace and window shares.
pub const PRIVATE_NAMESPACE: &str = "omarchly-private";

#[allow(non_camel_case_types)]
type gboolean = c_int;

#[link(name = "gtk4-layer-shell")]
extern "C" {
    fn gtk_layer_is_supported() -> gboolean;
    fn gtk_layer_init_for_window(window: *mut gtk::ffi::GtkWindow);
    fn gtk_layer_set_namespace(window: *mut gtk::ffi::GtkWindow, name_space: *const c_char);
    fn gtk_layer_set_layer(window: *mut gtk::ffi::GtkWindow, layer: c_int);
    fn gtk_layer_set_anchor(window: *mut gtk::ffi::GtkWindow, edge: c_int, anchor_to_edge: gboolean);
    fn gtk_layer_set_margin(window: *mut gtk::ffi::GtkWindow, edge: c_int, margin_size: c_int);
    fn gtk_layer_set_keyboard_mode(window: *mut gtk::ffi::GtkWindow, mode: c_int);
    fn gtk_layer_set_monitor(window: *mut gtk::ffi::GtkWindow, monitor: *mut gtk::gdk::ffi::GdkMonitor);
}

#[derive(Clone, Copy)]
pub enum Layer {
    Top = 2,
    Overlay = 3,
}

#[derive(Clone, Copy)]
pub enum Edge {
    Left = 0,
    Top = 2,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Keyboard {
    /// Doesn't take the keyboard, not even when it appears.
    Never = 0,
    /// Takes the keyboard until told otherwise.
    Exclusive = 1,
    /// Takes the keyboard when clicked, like a normal window.
    OnDemand = 2,
}

fn ptr(w: &impl IsA<gtk::Window>) -> *mut gtk::ffi::GtkWindow {
    w.as_ref().to_glib_none().0
}

/// Whether the compositor offers layer surfaces (Hyprland, Sway, KDE...).
pub fn supported() -> bool {
    gtk::gdk::Display::default().is_some_and(|d| d.backend().is_wayland()) && unsafe { gtk_layer_is_supported() != 0 }
}

/// Turns a window that hasn't been shown yet into a private layer surface.
pub fn init(w: &impl IsA<gtk::Window>, layer: Layer, keyboard: Keyboard) {
    let ns = CString::new(PRIVATE_NAMESPACE).expect("no NUL");
    unsafe {
        gtk_layer_init_for_window(ptr(w));
        gtk_layer_set_namespace(ptr(w), ns.as_ptr());
        gtk_layer_set_layer(ptr(w), layer as c_int);
        gtk_layer_set_keyboard_mode(ptr(w), keyboard as c_int);
    }
}

pub fn set_anchor(w: &impl IsA<gtk::Window>, edge: Edge, on: bool) {
    unsafe { gtk_layer_set_anchor(ptr(w), edge as c_int, on as gboolean) }
}

pub fn set_margin(w: &impl IsA<gtk::Window>, edge: Edge, px: i32) {
    unsafe { gtk_layer_set_margin(ptr(w), edge as c_int, px) }
}

pub fn set_keyboard(w: &impl IsA<gtk::Window>, mode: Keyboard) {
    unsafe { gtk_layer_set_keyboard_mode(ptr(w), mode as c_int) }
}

/// The monitor a layer surface is on; `None` lets the compositor choose.
/// One that is showing is taken down and put up again there.
pub fn set_monitor(w: &impl IsA<gtk::Window>, monitor: Option<&gtk::gdk::Monitor>) {
    let monitor = monitor.map_or(std::ptr::null_mut(), |m| m.to_glib_none().0);
    unsafe { gtk_layer_set_monitor(ptr(w), monitor) }
}

/// A monitor's place in the layout: x, y, width and height.
pub type Screen = (i32, i32, i32, i32);

/// The nearest of `screens` beyond the edge of `from` that (dx, dy) points
/// at. A layer surface belongs to one monitor, so moving a private overlay
/// off the side of it means putting it on the next.
pub fn next_screen(screens: &[Screen], from: Screen, (dx, dy): (i32, i32)) -> Option<usize> {
    let overlap = |a: i32, a_len: i32, b: i32, b_len: i32| a < b + b_len && b < a + a_len;
    let (x, y, w, h) = from;
    let distance = |s: &Screen| match (dx.signum(), dy.signum()) {
        (1, 0) if overlap(s.1, s.3, y, h) => s.0 - (x + w),
        (-1, 0) if overlap(s.1, s.3, y, h) => x - (s.0 + s.2),
        (0, 1) if overlap(s.0, s.2, x, w) => s.1 - (y + h),
        (0, -1) if overlap(s.0, s.2, x, w) => y - (s.1 + s.3),
        _ => -1,
    };
    screens.iter().enumerate().map(|(i, s)| (distance(s), i)).filter(|(d, _)| *d >= 0).min().map(|(_, i)| i)
}

/// Where a private overlay sits: `offset` from top-centre of a monitor
/// `mon_w` wide, for a window `win_w` wide, 3% of `mon_h` from the top like
/// the overlay's window rule. Returns the left and top margins, kept on
/// screen.
pub fn overlay_margins(mon_w: i32, mon_h: i32, win_w: i32, offset: (i32, i32)) -> (i32, i32) {
    let left = (mon_w - win_w) / 2 + offset.0;
    let top = mon_h * 3 / 100 + offset.1;
    (left.clamp(0, (mon_w - win_w).max(0)), top.clamp(0, (mon_h - 40).max(0)))
}

/// The offset that gives these margins. Kept instead of the one asked for,
/// so pressing on at the edge of the screen doesn't have to be undone.
pub fn offset_of(mon_w: i32, mon_h: i32, win_w: i32, margins: (i32, i32)) -> (i32, i32) {
    let start = overlay_margins(mon_w, mon_h, win_w, (0, 0));
    (margins.0 - start.0, margins.1 - start.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlay_starts_top_centre_and_stays_on_screen() {
        assert_eq!(overlay_margins(1920, 1080, 720, (0, 0)), (600, 32));
        assert_eq!(overlay_margins(1920, 1080, 720, (-40, 40)), (560, 72));
        assert_eq!(overlay_margins(1920, 1080, 720, (-9000, -9000)), (0, 0));
        assert_eq!(overlay_margins(1920, 1080, 720, (9000, 9000)), (1200, 1040));
        assert_eq!(overlay_margins(600, 400, 720, (0, 0)), (0, 12));
    }

    #[test]
    fn next_screen_is_the_one_past_the_edge() {
        let (laptop, right, above) = ((0, 0, 1536, 864), (1536, 0, 1536, 864), (200, -1080, 1920, 1080));
        let all = [laptop, right, above];
        assert_eq!(next_screen(&all, laptop, (40, 0)), Some(1));
        assert_eq!(next_screen(&all, right, (-40, 0)), Some(0));
        assert_eq!(next_screen(&all, laptop, (0, -40)), Some(2));
        assert_eq!(next_screen(&all, above, (0, 40)), Some(0));
        assert_eq!(next_screen(&all, laptop, (-40, 0)), None);
        assert_eq!(next_screen(&all, right, (40, 0)), None);
        assert_eq!(next_screen(&all, laptop, (0, 40)), None);
        // The nearest of two in a row.
        assert_eq!(next_screen(&[(3072, 0, 1536, 864), right, laptop], laptop, (40, 0)), Some(1));
        assert_eq!(next_screen(&[laptop], laptop, (40, 0)), None);
    }

    #[test]
    fn overlay_comes_back_from_the_edge_at_once() {
        let mut offset = (0, 0);
        let mut press = |dx: i32| {
            let margins = overlay_margins(1920, 1080, 720, (offset.0 + dx, offset.1));
            offset = offset_of(1920, 1080, 720, margins);
            margins.0
        };
        for _ in 0..40 {
            press(-40);
        }
        assert_eq!(press(-40), 0);
        assert_eq!(press(40), 40);
        for _ in 0..60 {
            press(40);
        }
        assert_eq!(press(40), 1200);
        assert_eq!(press(-40), 1160);
    }
}
