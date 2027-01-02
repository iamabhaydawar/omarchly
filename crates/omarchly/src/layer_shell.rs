//! Private windows: Wayland layer surfaces, the kind Omarchy's own bar,
//! menus and launcher use.
//!
//! A layer surface is not an app window, so it isn't in the dock, the
//! workspace indicators, the window switcher or a screen-share picker's
//! window list. Omarchly uses one for the overlay and the dashboard while
//! undetectable mode is on, and for the overlay with "Avoid stealing focus",
//! since a layer surface can be clicked without taking the keyboard. They
//! are normal windows otherwise. The process
//! itself stays visible to `ps`, system monitors and security tools.
//!
//! This binds the few functions it needs from libgtk4-layer-shell (the
//! `gtk4-layer-shell` package), which must load before libwayland-client:
//! linking it into the binary does that.

use gtk::glib::translate::ToGlibPtr;
use gtk::prelude::*;
use std::ffi::{c_char, c_int, CStr, CString};

/// The namespace Hyprland's layer rule in omarchly.lua blacks out of
/// whole-screen shares and leaves out of workspace and window shares.
pub const PRIVATE_NAMESPACE: &str = "omarchly-private";
/// An overlay that shows in shares and only leaves the keyboard alone.
pub const NAMESPACE: &str = "omarchly";

#[allow(non_camel_case_types)]
type gboolean = c_int;

#[link(name = "gtk4-layer-shell")]
extern "C" {
    fn gtk_layer_is_supported() -> gboolean;
    fn gtk_layer_init_for_window(window: *mut gtk::ffi::GtkWindow);
    fn gtk_layer_set_namespace(window: *mut gtk::ffi::GtkWindow, name_space: *const c_char);
    fn gtk_layer_get_namespace(window: *mut gtk::ffi::GtkWindow) -> *const c_char;
    fn gtk_layer_set_layer(window: *mut gtk::ffi::GtkWindow, layer: c_int);
    fn gtk_layer_set_anchor(window: *mut gtk::ffi::GtkWindow, edge: c_int, anchor_to_edge: gboolean);
    fn gtk_layer_set_margin(window: *mut gtk::ffi::GtkWindow, edge: c_int, margin_size: c_int);
    fn gtk_layer_set_exclusive_zone(window: *mut gtk::ffi::GtkWindow, zone: c_int);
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

/// Turns a window that hasn't been shown yet into a layer surface.
pub fn init(w: &impl IsA<gtk::Window>, namespace: &str, layer: Layer, keyboard: Keyboard) {
    let ns = CString::new(namespace).expect("no NUL");
    unsafe {
        gtk_layer_init_for_window(ptr(w));
        gtk_layer_set_namespace(ptr(w), ns.as_ptr());
        gtk_layer_set_layer(ptr(w), layer as c_int);
        gtk_layer_set_keyboard_mode(ptr(w), keyboard as c_int);
    }
}

/// A layer surface's namespace, so a copy of it is treated the same.
pub fn namespace(w: &impl IsA<gtk::Window>) -> String {
    // Safety: a string the library keeps for as long as the window lives.
    let ns = unsafe { gtk_layer_get_namespace(ptr(w)) };
    if ns.is_null() {
        return PRIVATE_NAMESPACE.into();
    }
    unsafe { CStr::from_ptr(ns) }.to_string_lossy().into_owned()
}

pub fn set_anchor(w: &impl IsA<gtk::Window>, edge: Edge, on: bool) {
    unsafe { gtk_layer_set_anchor(ptr(w), edge as c_int, on as gboolean) }
}

pub fn set_margin(w: &impl IsA<gtk::Window>, edge: Edge, px: i32) {
    unsafe { gtk_layer_set_margin(ptr(w), edge as c_int, px) }
}

/// Puts a layer surface this far from the left and top of its monitor.
pub fn place(w: &impl IsA<gtk::Window>, (left, top): (i32, i32)) {
    set_anchor(w, Edge::Top, true);
    set_anchor(w, Edge::Left, true);
    set_margin(w, Edge::Left, left);
    set_margin(w, Edge::Top, top);
}

/// Measures from the edges of the monitor, not from a bar that takes up
/// space along one.
pub fn ignore_bars(w: &impl IsA<gtk::Window>) {
    unsafe { gtk_layer_set_exclusive_zone(ptr(w), -1) }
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

/// The screen that has this point, if any.
pub fn screen_at(screens: &[Screen], (px, py): (i32, i32)) -> Option<usize> {
    screens.iter().position(|(x, y, w, h)| (*x..x + w).contains(&px) && (*y..y + h).contains(&py))
}

/// How much of a window at `at` is on a screen, in square pixels.
pub fn overlap(s: Screen, at: (i32, i32), size: (i32, i32)) -> i64 {
    let w = (s.0 + s.2).min(at.0 + size.0) - s.0.max(at.0);
    let h = (s.1 + s.3).min(at.1 + size.1) - s.1.max(at.1);
    w.max(0) as i64 * h.max(0) as i64
}

/// The nearest place to `at` for a window being dragged: anywhere on the
/// screens, its whole width and at least its bar.
pub fn keep_on_desktop(screens: &[Screen], at: (i32, i32), width: i32) -> (i32, i32) {
    let left = screens.iter().map(|s| s.0).min().unwrap_or(0);
    let top = screens.iter().map(|s| s.1).min().unwrap_or(0);
    let right = screens.iter().map(|s| s.0 + s.2).max().unwrap_or(0);
    let bottom = screens.iter().map(|s| s.1 + s.3).max().unwrap_or(0);
    (at.0.min(right - width).max(left), at.1.min(bottom - 40).max(top))
}

/// The screen a dragged window goes to when it's let go at `at`: the one
/// the pointer went to, or else the one most of the window is on.
pub fn landing(screens: &[Screen], from: Screen, pointer: (i32, i32), at: (i32, i32), size: (i32, i32)) -> Screen {
    if let Some(i) = screen_at(screens, pointer).filter(|i| screens[*i] != from) {
        return screens[i];
    }
    let most = screens.iter().copied().max_by_key(|s| (overlap(*s, at, size), *s == from));
    most.filter(|s| overlap(*s, at, size) > 0).unwrap_or(from)
}

/// The nearest place to `at` where the whole window is on the screen, or
/// its top left corner if it's too big for that.
pub fn keep_whole(s: Screen, at: (i32, i32), size: (i32, i32)) -> (i32, i32) {
    (at.0.min(s.0 + s.2 - size.0).max(s.0), at.1.min(s.1 + s.3 - size.1).max(s.1))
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
    fn finds_the_screen_under_the_pointer() {
        let all = [(0, 0, 1536, 864), (1536, 0, 1536, 864)];
        assert_eq!(screen_at(&all, (1535, 863)), Some(0));
        assert_eq!(screen_at(&all, (1536, 0)), Some(1));
        assert_eq!(screen_at(&all, (-1, 5)), None);
    }

    #[test]
    fn a_dragged_window_lands_where_it_was_taken() {
        // A laptop, a bigger screen to its right, and one above the laptop.
        let (laptop, big, above) = ((0, 0, 1536, 864), (1536, -200, 2560, 1440), (0, -1080, 1920, 1080));
        let all = [laptop, big, above];
        let size = (660, 450);
        let land = |from, pointer, at| landing(&all, from, pointer, at, size);
        // The pointer crossed, whichever part of the window it holds.
        assert_eq!(land(laptop, (1600, 300), (1400, 280)), big);
        assert_eq!(land(big, (1500, 300), (1480, 280)), laptop);
        // It didn't, but most of the window did.
        assert_eq!(land(laptop, (1500, 300), (1300, 280)), big);
        assert_eq!(land(laptop, (1100, 300), (1000, 280)), laptop);
        assert_eq!(land(laptop, (500, 5), (400, -300)), above);
        // Exactly half: it stays.
        assert_eq!(land(laptop, (1300, 300), (1206, 280)), laptop);
        // Nowhere at all: it stays.
        assert_eq!(land(laptop, (9000, 9000), (9000, 9000)), laptop);
        assert_eq!(landing(&[laptop], laptop, (1535, 300), (1400, 280), size), laptop);
    }

    #[test]
    fn a_window_arrives_whole() {
        let above = (160, -900, 1600, 900);
        assert_eq!(keep_whole(above, (300, -493), (1104, 740)), (300, -740));
        assert_eq!(keep_whole(above, (100, -950), (1104, 740)), (160, -900));
        assert_eq!(keep_whole(above, (1500, -800), (1104, 740)), (656, -800));
        assert_eq!(keep_whole(above, (1500, -100), (2000, 1000)), (160, -900));
    }

    #[test]
    fn a_dragged_window_can_be_across_screens_but_not_off_them() {
        let two = [(0, 0, 1536, 864), (1536, 0, 1536, 864)];
        assert_eq!(keep_on_desktop(&two, (1200, 300), 660), (1200, 300));
        assert_eq!(keep_on_desktop(&two, (-50, -50), 660), (0, 0));
        assert_eq!(keep_on_desktop(&two, (5000, 5000), 660), (3072 - 660, 824));
        assert_eq!(keep_on_desktop(&two[..1], (1200, 300), 660), (1536 - 660, 300));
        assert_eq!(keep_on_desktop(&[(-1080, -900, 1080, 1920), (0, 0, 1920, 1080)], (-2000, -2000), 660), (-1080, -900));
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
