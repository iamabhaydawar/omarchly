# Omarchly

An AI meeting copilot overlay for [Omarchy](https://omarchy.org) and Hyprland, written in Rust and GTK4. It sits at the top of your screen and:

- listens to your microphone and the call (PipeWire) and shows a live two-speaker transcript;
- reads your screen (grim/slurp);
- answers in real time with the model you pick: Claude by default, or OpenAI, Gemini, OpenRouter, Ollama, LM Studio or any OpenAI-style server, with your own keys;
- reads files you drop on it (CSV, Excel, PDF, Word, JSON, SQL, Python and other code) and, with Claude, runs real analysis over every row;
- takes dictated questions through Superwhisper;
- writes meeting notes and saves every session as Markdown.

It follows your Omarchy theme, stays out of screen shares, and never takes focus unless you're typing. See [FEATURES.md](FEATURES.md) for how each feature maps to Cluely's, and [TESTING.md](TESTING.md) for a step-by-step test on Omarchy.

> **Recording consent.** Omarchly transcribes other people's voices. Many places require everyone's consent before a conversation is recorded or transcribed. Tell the people you're talking to, and follow your workplace's and school's rules.

## Install (Omarchy 4)

```sh
git clone <your copy of this repo> ~/omarchly   # or copy the folder over
cd ~/omarchly
./install.sh
```

The installer:
- installs missing packages (`gtk4 pkgconf base-devel openssl grim slurp libpulse xdg-utils poppler`, and `rust` if there's no `cargo`);
- builds a release binary into `~/.local/bin/omarchly` and adds a desktop entry;
- copies [omarchy/omarchly.lua](omarchy/omarchly.lua) to `~/.config/hypr/`, loads it from `hyprland.lua` and reloads Hyprland;
- starts Omarchly hidden and runs `omarchly doctor`.

`./uninstall.sh` removes it again (`--purge` also deletes settings and sessions).

### Sign in

- **Claude:** run `ant auth login` (the Claude CLI, see the [quickstart](https://platform.claude.com/docs/en/cli-sdks-libraries/cli/quickstart)) and Omarchly uses that sign-in. Or paste an API key in Settings (⚙), or set `ANTHROPIC_API_KEY`.
- **Other models:** paste an OpenAI, Gemini or OpenRouter key in Settings (or set `OPENAI_API_KEY`, `GEMINI_API_KEY`, `OPENROUTER_API_KEY`). Ollama and LM Studio need no key: start them and their models show up. See [Models and your own keys](#models-and-your-own-keys).
- **Transcription** (for listening): a [Groq](https://console.groq.com) key is the default: free tier, fast `whisper-large-v3-turbo`. Paste it in Settings or set `GROQ_API_KEY`. OpenAI, any OpenAI-compatible server, or a local [whisper.cpp server](https://github.com/ggml-org/whisper.cpp/tree/master/examples/server) (fully offline) work too.

## Models and your own keys

The second row of the overlay picks the model:

- **Fast / Reasoning** switches between two models you choose: a quick one for live help and a deeper one for hard questions (`omarchly reasoning`). With Claude, Reasoning also raises the thinking effort.
- **The model menu** sets the model for the current slot. Type to search. It lists the Claude models, plus every model each provider offers once its key is saved (OpenAI, Gemini, OpenRouter), plus whatever Ollama and LM Studio are serving right now. Models marked *text only* can't see screenshots or images; Omarchly answers without them.
- From a terminal: `omarchly models` lists the menu, `omarchly model ollama:llama3.2` picks one.

Keys stay on your machine in `~/.config/omarchly/secrets.toml` (mode 600) and go only to the provider they belong to. Claude can also use your `ant auth login` sign-in. OpenAI, Gemini and OpenRouter don't offer a sign-in for apps like this, so those need an API key.

| Provider | Reference | Key |
|---|---|---|
| Claude | `anthropic:claude-opus-5-5` | `ant auth login`, Settings, or `ANTHROPIC_API_KEY` |
| OpenAI | `openai:<model>` | Settings or `OPENAI_API_KEY` |
| Gemini | `gemini:<model>` | Settings or `GEMINI_API_KEY` |
| OpenRouter | `openrouter:<vendor/model>` | Settings or `OPENROUTER_API_KEY` |
| Ollama | `ollama:<model>` | none (`[providers] ollama_url`) |
| LM Studio | `lmstudio:<model>` | none (`[providers] lmstudio_url`) |
| Any OpenAI-style server | `custom:<model>` | Settings → Custom server, URL in Settings |

You can also name models yourself with `[[models]]` in config.toml (for example a GPU box on your network); they come first in the menu.

## Files

Drop files anywhere on the overlay, click 📎, or run `omarchly attach report.pdf sales.xlsx`. They show as chips under the model row and stay attached across questions and mode changes until you remove them (✕, `omarchly detach`) or start a new session. Attach as many as you like while a session runs.

- **CSV and Excel** are read in full, every sheet. When a table is too big to send whole, Omarchly sends column statistics computed over every row plus the first and last rows, and says so.
- **With Claude, data files are also uploaded for code execution** (chip shows 🧮): Claude loads the whole file with Python and computes exact answers (sums, filters, trends) instead of estimating. This uses Claude's code execution tool: 1,550 free hours a month per organisation, then $0.05 an hour. Turn it off with `[files] code_execution = false`.
- **PDF:** Claude reads the PDF itself, including tables and charts. Other models get its text (`pdftotext`, from `poppler`).
- **Word (.docx)**, **JSON, SQL, Python and other code or text** are sent as text. **Images** go to models that can see them.
- Ask about the files with Ask, or press Assist with nothing else going on for a brief on what they contain. Files go with Assist, Say and every question.
- Limits: 50 MB per file, images under 5 MB. Text sent per request is capped by `[files] max_inline_chars` (300,000 characters; 24,000 for local models, whose memory is smaller).

## Keyboard

| Keys | Action |
|---|---|
| `SUPER + ALT + \` | show / hide |
| `SUPER + ALT + A` | assist now (screen + recent conversation) |
| `SUPER + ALT + Q` | type a question |
| `SUPER + ALT + V` | dictate a question (Superwhisper); press again to send |
| `SUPER + ALT + M` | start / stop listening |
| `SUPER + ALT + R` | ask about a region you select |
| `SUPER + ALT + .` | meeting notes |
| `SUPER + ALT + N` | new session (the old one is saved) |

Inside the overlay: Esc closes or hides it, Ctrl+Enter assists, Ctrl+R starts a new session, Ctrl+Shift+\ toggles listening, Ctrl+arrows move it, Ctrl+Shift+Up/Down scroll the answer. Right-click **Screen** to pick a region. Drop files on the overlay to attach them. The **⋯** menu has follow-up questions, a recap, notes and a new session.

Everything is also a command, so you can bind your own keys or script it:

```
omarchly [toggle|show|hide|assist|ask [text]|screen [--region] [text]|say|followups|recap|notes|
          listen [on|off]|voice [start|stop]|reasoning [on|off]|model <ref>|models|attach <file>...|
          detach [name]|mode <name>|move <dir>|scroll <dir>|clear|stop|settings|reload|status|quit|
          doctor|config-path]
```

## Voice with Superwhisper

Superwhisper's Linux app types what you say into the focused text field, and Omarchy runs it through `omarchy-dictation`, its dictation launcher (choose Superwhisper as the dictation backend in the Omarchy menu; the choice is stored in `~/.config/omarchy/defaults/dictation`). `SUPER+ALT+V` focuses Omarchly's question box and starts dictation. Press it again to stop: Superwhisper types the text, and Omarchly sends the question once the text stops changing. Omarchy's own dictation keys (Alt+Space, Right Alt) also type into the box when it's focused.

Superwhisper isn't used for meeting listening. It's built for dictating into the focused app, and its CLI doesn't offer continuous transcription of another app's audio. Omarchly records the call itself through PipeWire and sends speech segments to Whisper. Sources: [Superwhisper CLI](https://superwhisper.com/cli), [CLI and MCP announcement](https://superwhisper.com/blog/cli-mcp), [Linux launch](https://alternativeto.net/news/2026/11/superwhisper-launches-on-linux-for-seamless-voice-input-across-major-distributions/), [file transcription docs](https://superwhisper.com/docs/get-started/transcribe-files).

## Configuration

`~/.config/omarchly/config.toml` is written on first run, with every option commented. Highlights:

- `[ai]`: `fast_model` and `reasoning_model` (both `anthropic:claude-opus-5-5` to start) and Claude's effort: `effort` (`low`) for quick answers, `reasoning_effort` (`high`) when Reasoning is on, `notes_effort` (`medium`) for notes. `fast_mode` switches on Claude Opus 5.5's fast output (it costs more). `fallbacks` lets the API retry a declined request on another Claude model.
- `[providers]`: whether to list each provider's models, and the Ollama, LM Studio and custom server URLs.
- `[files]`: how much attached text goes with each request, and Claude code execution for data files.
- `[transcription]`: provider, model, language and a vocabulary hint.
- `[audio]`: devices (`@DEFAULT_SOURCE@` and `@DEFAULT_MONITOR@`), speech-detection timing and sensitivity.
- `[assistant]`: mode, auto-assist, whether to include the screen, how much transcript to send, answer language.
- `[screen]`: monitor or all monitors, size and quality, and what the overlay does during a screenshot.
- `[privacy]`: hide from screen share, save sessions.
- `[voice]`: the dictation start and stop commands.
- `[ui]`: width, maximum answer height, opacity, font size (0 follows Omarchy's text size). The overlay also follows the theme's `shell.toml` and Hyprland's window rounding, so it looks like the rest of the shell.
- `[[modes]]`: your own modes, each with its own prompt.
- `[[models]]`: your own named models.

Notes in `~/.config/omarchly/context/*.md` (your role, a product sheet, an agenda) are added to every prompt. Sessions are saved in `~/.local/share/omarchly/sessions/`. Keys saved from Settings go in `~/.config/omarchly/secrets.toml` (mode 600).

## How it's built

```
crates/omarchly-core   pure Rust, unit-tested anywhere: config, theme→CSS, speech detection,
                       transcript (echo + phantom filtering), prompts, Claude/OpenAI request
                       bodies and stream decoding, SSE, Markdown→Pango, session log, CLI, hyprctl
crates/omarchly        the app: GTK4 overlay (ui.rs), tokio engine (engine.rs), PipeWire capture,
                       Whisper client, Claude streaming over HTTPS, grim screenshots, Hyprland
                       control, Superwhisper voice, `doctor`
omarchy/omarchly.lua   Hyprland window rules and keybindings
```

One process runs the overlay. Each later `omarchly <command>` forwards to it over D-Bus (GApplication) and exits, which is what the keybindings use. The engine runs on tokio and talks to the GTK thread over channels. Claude answers stream into an incremental Markdown view with copyable code blocks.

Development: `cargo test -p omarchly-core` runs anywhere. On Omarchy, `cargo run -p omarchly` runs the app.
