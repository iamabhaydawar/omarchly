# Configuration

`~/.config/omarchly/config.toml` is written on first run, with every option commented. Highlights:

- `[ai]`: `fast_model` and `reasoning_model` (both `anthropic:claude-opus-5-5` to start) and Claude's effort: `effort` (`low`) for quick answers, `reasoning_effort` (`high`) when Reasoning is on, `notes_effort` (`medium`) for notes. `fast_mode` switches on Claude's fast output (it costs more). `fallbacks` lets the API retry a declined request on another Claude model.
- `[tuning.openai]`, `[tuning.groq]`, `[tuning.ollama]` and so on: the same `effort`, `reasoning_effort`, `notes_effort` (all `auto` to start) and `fast_mode` for each other provider. Levels: `none`, `minimal`, `low`, `medium`, `high`, `xhigh`, `max`, or `on` for a model that only thinks or doesn't; the nearest one the model takes is used.
- `[providers]`: whether to list each provider's models, and the Ollama, LM Studio and custom server URLs.
- `[files]`: how much attached text goes with each request, and Claude code execution for data files.
- `[transcription]`: provider, model, language and a vocabulary hint. `offline_fallback` writes speech down on this computer when the provider fails ([offline transcription](offline.md)).
- `[audio]`: devices (`@DEFAULT_SOURCE@` and `@DEFAULT_MONITOR@`), what counts as speech (`detector`: `ai`, a small model on this computer, or `loudness`), timing and sensitivity (raise it if quiet voices are missed).
- `[assistant]`: mode, live answers (`auto_assist`, and the least seconds between two, `auto_assist_cooldown_secs`), notes when a session ends (`auto_notes`), whether to include the screen, how much transcript to send, answer language, chat outside sessions, end idle sessions.
- `[profile]`: your name and a note about you for every prompt.
- `[calendar]`: reminder minutes, days ahead, refresh interval, briefs, looking people up (`look_people_up`) (the iCal address and the Google client and sign-in are secrets, kept in secrets.toml).
- `[screen]`: monitor or all monitors, size and quality, and what the overlay does during a screenshot.
- `[privacy]`: hide from screen share, click-through, what to do during a whole-screen share (`keep`, `bar`, `hide`), save sessions, how many days to keep them. With the experimental privacy controls: `notifications` (`auto`, `full`, `private`, `off`), `app_log` and `log_keep_days` (14; 0 keeps everything).
- `[ui]`: size, text, theme, the tray icon, and `avoid_focus` (clicking the overlay leaves the keyboard with the window you're in).
- `[experimental]`: `interview_practice` and `privacy_controls`, both `false` to start.
- `[voice]`: the dictation start and stop commands.
- `[ui]`: theme, the tray icon (`tray`), hide everything or collapse to the bar, width, maximum answer height, opacity, font size (0 follows Omarchy's text size). The overlay also follows the theme's `shell.toml` and Hyprland's window rounding, so it looks like the rest of the shell.
- `[[modes]]`: your own modes, each with its own prompt. Modes made in the dashboard live in `~/.config/omarchly/modes/<name>/` (`mode.toml` plus a `files/` folder).
- `[[models]]`: your own named models.

Omarchly's own instructions to the model are in [system_prompt.md](../system_prompt.md), built into the app: to change them, edit the file and run `./install.sh --no-deps`. Modes, answer styles and the notes below are added to them and need no rebuild.

Notes in `~/.config/omarchly/context/*.md` (your role, a product sheet, an agenda) are added to every prompt. Sessions are saved in `~/.local/share/omarchly/sessions/` as Markdown plus a JSON copy the dashboard reads. Keys saved from Settings go in `~/.config/omarchly/secrets.toml` (mode 600).

---

[← Back to the README](../README.md)
