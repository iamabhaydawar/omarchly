# How it's built

```
crates/omarchly-core   pure Rust, unit-tested anywhere: config, theme→CSS, speech detection,
                       transcript (echo + phantom filtering), prompts and mode templates, Claude/OpenAI
                       request bodies and stream decoding, SSE, Markdown→Pango, session records,
                       iCalendar parsing with recurrence, Google sign-in (PKCE) and Calendar API
                       events, keybinds, CLI, hyprctl, mock interviews (practice.rs), application
                       log (applog.rs), tray menu (tray.rs), email drafts (mail.rs)
crates/omarchly        the app: GTK4 overlay (ui.rs), dashboard (dashboard.rs), tokio engine (engine.rs), PipeWire capture,
                       interview practice (engine/practice.rs, dashboard/practice.rs),
                       Whisper client, Claude streaming over HTTPS, grim screenshots, Hyprland
                       control, tray icon, Superwhisper voice, `doctor`
omarchy/omarchly.lua   Hyprland window rules and keybindings
```

One process runs the overlay. Each later `omarchly <command>` forwards to it over D-Bus (GApplication) and exits, which is what the keybindings use. The engine runs on tokio and talks to the GTK thread over channels. Claude answers stream into an incremental Markdown view with copyable code blocks.

Development: `cargo test -p omarchly-core` runs anywhere. On Omarchy, `cargo run -p omarchly` runs the app.

---

[← Back to the README](../README.md)
