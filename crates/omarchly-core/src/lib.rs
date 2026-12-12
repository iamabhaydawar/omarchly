//! Platform-independent core of Omarchly.
//!
//! Everything in this crate is pure Rust with no GTK, Linux or network
//! dependencies, so it can be unit-tested on any machine. The `omarchly`
//! binary crate wires these pieces to GTK4, PipeWire, Hyprland and the
//! network.

pub mod attach;
pub mod audio;
pub mod claude;
pub mod cli;
pub mod config;
pub mod hypr;
pub mod markdown;
pub mod models;
pub mod openai;
pub mod prompts;
pub mod session;
pub mod sse;
pub mod theme;
pub mod transcript;
pub mod vad;

/// The GApplication id, Wayland app id and desktop-file name.
pub const APP_ID: &str = "dev.omarchly.Omarchly";
/// The overlay window title (Hyprland rules can match it too).
pub const WINDOW_TITLE: &str = "Omarchly";
