//! Platform-independent core of Omarchly.
//!
//! Everything in this crate is pure Rust with no GTK, Linux or network
//! dependencies, so it can be unit-tested on any machine. The `omarchly`
//! binary crate wires these pieces to GTK4, PipeWire, Hyprland and the
//! network.

pub mod applog;
pub mod attach;
pub mod audio;
pub mod calendar;
pub mod claude;
pub mod cli;
pub mod config;
pub mod effort;
pub mod google;
pub mod highlight;
pub mod history;
pub mod humanize;
pub mod hypr;
pub mod keybinds;
pub mod mail;
pub mod live;
pub mod markdown;
pub mod maths;
pub mod meetings;
pub mod models;
pub mod openai;
pub mod people;
pub mod picture;
pub mod practice;
pub mod prompts;
pub mod retrieve;
pub mod session;
pub mod sse;
pub mod theme;
pub mod transcript;
pub mod tray;
pub mod vad;
pub mod websearch;

/// The GApplication id, Wayland app id and desktop-file name.
pub const APP_ID: &str = "dev.omarchly.Omarchly";
/// The overlay window title (Hyprland rules match it).
pub const WINDOW_TITLE: &str = "Omarchly";
/// The dashboard window title (a normal window, not pinned like the overlay).
pub const DASHBOARD_TITLE: &str = "Omarchly Dashboard";
