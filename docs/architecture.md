# How it's built

```
crates/omarchly-core   pure Rust, unit-tested anywhere: config, theme→CSS, speech detection,
                       transcript (echo + phantom filtering), prompts and mode templates, Claude/OpenAI
                       request bodies and stream decoding, SSE, Markdown→Pango, session records,
                       iCalendar parsing with recurrence, Google sign-in (PKCE) and Calendar API
                       events, keybinds, CLI, hyprctl, mock interviews (practice.rs), application
                       log (applog.rs), tray menu (tray.rs), email drafts (mail.rs), the Humanizer (humanize.rs)
system_prompt.md       the base instructions sent to the model in every mode, built into the app
crates/omarchly        the app: GTK4 overlay (ui.rs), dashboard (dashboard.rs), tokio engine (engine.rs), PipeWire capture,
                       interview practice (engine/practice.rs, dashboard/practice.rs),
                       Whisper client, Claude streaming over HTTPS, grim screenshots, Hyprland
                       control, tray icon, Superwhisper voice, `doctor`
omarchy/omarchly.lua   Hyprland window rules and keybindings
offline-helper         optional, GPL-3.0, its own workspace: speech to text on this computer (tinyasr)
```

One process runs the overlay. Each later `omarchly <command>` forwards to it over D-Bus (GApplication) and exits, which is what the keybindings use. The engine runs on tokio and talks to the GTK thread over channels. Speech is hard to replace, so it's handled with care: a transcription request that hits a limit or a dropped connection is tried again and can then go to the offline helper (stt.rs), quitting or logging out waits up to 2.5 seconds for the last words, and a running session is saved within 3 seconds of each new line, and one that another session replaces waits for its own last words. Settings, keys and sessions are written to a new file that then takes the old one's place (paths.rs), so a crash never leaves half a file.

The offline helper is a separate program because tinyasr and its models are GPL-3.0 and Omarchly is MIT: nothing of it is linked into, built with or installed by Omarchly. Omarchly starts it when it's first needed (offline.rs), sends it speech over localhost the way it does to whisper.cpp, and the helper ends when Omarchly does. While the online service is failing, speech goes straight to the helper; the service is asked again after a minute, or after as long as it asked for.

Answers stream into an incremental Markdown view with copyable code blocks.

Development: `cargo test -p omarchly-core` runs anywhere. `tests/e2e/run.py` runs the built app on an invisible screen with stand-in services (see [TESTING.md](../TESTING.md)). On Omarchy, `cargo run -p omarchly` runs the app.

---

[← Back to the README](../README.md)
