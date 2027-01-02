<p align="center">
  <img src="assets/banner.svg" alt="Omarchly" width="100%">
</p>

<h1 align="center">Omarchly</h1>

<p align="center">
  <strong>The AI meeting copilot for <a href="https://omarchy.org">Omarchy</a> and Hyprland</strong>
</p>

<p align="center">
  <a href="#quick-install">Install</a> ·
  <a href="#documentation">Docs</a> ·
  <a href="FEATURES.md">Features</a> ·
  <a href="PRIVACY.md">Privacy</a> ·
  <a href="TESTING.md">Testing</a> ·
  <a href="#license">MIT</a>
</p>

Omarchly floats above your work, listens to the call, reads your screen, and answers while the conversation is still going. It's native Rust and GTK4, it follows your Omarchy theme, and it runs on your own keys, with no Omarchly account.

Use any model you want: Claude, OpenAI, Gemini, Grok, DeepSeek, Mistral, OpenRouter, Groq, Ollama, LM Studio, or [your own endpoint](docs/models.md). Switch with `omarchly model`, mid-conversation if you like.

<table>
<tr><td><b>Hears both sides</b></td><td>A live two-speaker transcript from your mic and the call, through PipeWire. A small model on your computer tells voices from typing, fans and hum.</td></tr>
<tr><td><b>Sees your screen</b></td><td>Answers can use a screenshot of the monitor or a region you drag, and show you exactly what they looked at.</td></tr>
<tr><td><b>Knows what to say next</b></td><td>Assist, What should I say?, Follow-up questions and Recap, one click or one key away. Turn on <b>Live</b> and a reply appears by itself when someone in the meeting asks something. Two model slots: a quick one for live help, a deeper one for hard questions.</td></tr>
<tr><td><b>Looks things up</b></td><td>Any model, even a local one, can search the web when a question needs it, and the answer links the sites it used. One switch on Home turns it off.</td></tr>
<tr><td><b>Reads your files</b></td><td>Drop in CSV, Excel, PDF, Word, JSON, SQL or code. Long ones are searched for the parts your question needs. With Claude, data files are analyzed over every row, not estimated from a sample.</td></tr>
<tr><td><b>Remembers every meeting</b></td><td>Notes are written when a session ends, and you can edit them. Sessions are saved on your computer. Search them, resume them, or ask one question across all of them.</td></tr>
<tr><td><b>Prepares you</b></td><td>Google Calendar or any iCal feed, a brief before each meeting, the people in it, what the web says about their work if you want that, and your history with them.</td></tr>
<tr><td><b>Stays out of the way</b></td><td>Never takes focus unless you're typing; with <b>Avoid stealing focus</b>, not even when you click it. Undetectable mode leaves it out of screen shares; the process always stays visible to your system. <a href="PRIVACY.md">How it works, and its limits</a>.</td></tr>
<tr><td><b>Scriptable</b></td><td>Everything is a command, so you can bind any key or call it from a script. <code>omarchly status</code> prints JSON.</td></tr>
</table>

> **Status:** early. It runs on a real Omarchy desktop and the core logic is covered by automated tests. Some parts still need real-world testing, including Google sign-in and undetectable mode in an actual Google Meet or Teams share. [TESTING.md](TESTING.md) is the walk-through.

> **Recording consent:** Omarchly transcribes other people's voices. Many places require everyone's consent before a conversation is recorded or transcribed. Tell the people you're talking to, and follow your workplace's and school's rules.

---

## Quick Install

For Omarchy 4. Building needs Rust 1.95 or later.

```bash
git clone https://github.com/iamabhaydawar/omarchly.git ~/omarchly
cd ~/omarchly
./install.sh
```

The installer adds missing packages, builds Omarchly, sets up the window rules and shortcuts in Hyprland, and starts it hidden.

Then connect a model and a transcription service:

```bash
ant auth login       # Claude, or paste any provider's key in Settings
omarchly doctor      # checks packages, keys and setup
omarchly             # show the overlay
```

Listening uses a [Groq](https://console.groq.com) key by default. For fully offline use, run Ollama or LM Studio with a local whisper.cpp server or the optional [offline helper](docs/offline.md). Details in [Install and sign in](docs/install.md).

---

## Getting Started

```bash
omarchly                      # show or hide the overlay
omarchly listen               # start or stop a session
omarchly assist               # help now, from the screen and the conversation
omarchly ask "what's ACV?"    # ask anything
omarchly attach sales.xlsx    # add files to the session
omarchly notes                # write the meeting notes
omarchly models               # list the models you can use
omarchly dashboard            # sessions, calendar, modes and settings
omarchly doctor               # diagnose any issues
```

**[All commands →](docs/keyboard.md)**

---

## Keyboard vs Terminal Quick Reference

| Action | Keys | Terminal |
|---|---|---|
| Show or hide | `SUPER+ALT+\` | `omarchly` |
| Assist now | `SUPER+ALT+A` | `omarchly assist` |
| Type a question | `SUPER+ALT+Q` | `omarchly ask [question]` |
| Dictate a question | `SUPER+ALT+V` | `omarchly voice` |
| Start or stop listening | `SUPER+ALT+M` | `omarchly listen` |
| Ask about a region | `SUPER+ALT+R` | `omarchly screen --region` |
| Live answers on or off | **Live** under the question box | `omarchly live` |
| Meeting notes | `SUPER+ALT+.` | `omarchly notes` |
| New session | `SUPER+ALT+N` | `omarchly clear` |
| Dashboard | `SUPER+ALT+D` | `omarchly dashboard` |
| Command palette | `Ctrl+K` in the overlay | `omarchly palette` |
| Pause or resume | `Ctrl+P` in the overlay | `omarchly pause` |
| Change model | the model menu under **⋯** | `omarchly model <provider:model>` |
| Detectable or undetectable | the eye button | `omarchly detectable` |
| Hide everything at once | your own key | `omarchly panic` |

Change any global shortcut in the dashboard under Settings > Keybinds.

---

## Documentation

| Section | What's covered |
|---|---|
| [Install and sign in](docs/install.md) | What the installer does, Claude and other providers, transcription |
| [The overlay](docs/overlay.md) | The pill, the panel, the palette, pausing, undetectable mode |
| [Dashboard](docs/dashboard.md) | Sessions, calendar and meeting pages, modes, every settings page |
| [Models and keys](docs/models.md) | Every provider, Smart, answer styles, where keys are kept |
| [Offline transcription](docs/offline.md) | The optional helper, how accurate it is, its licence |
| [Files](docs/files.md) | Supported types, full-data analysis, limits |
| [Keyboard and commands](docs/keyboard.md) | Global shortcuts, keys in the overlay, the full command list |
| [Voice](docs/voice.md) | Dictating questions with Superwhisper |
| [Configuration](docs/configuration.md) | The settings in `config.toml` and where your data is kept |
| [Experimental features](docs/experimental.md) | Mock interviews to practice with, extra privacy controls |
| [Architecture](docs/architecture.md) | The two crates, the engine, how commands reach the overlay |
| [Privacy](PRIVACY.md) | What stays on your computer, how undetectable mode works, its limits |
| [Omarchly vs Cluely](FEATURES.md) | Price, privacy and features side by side, and where Cluely is ahead |
| [Testing](TESTING.md) | Step-by-step checks on Omarchy |

---

## Development

```bash
cargo test -p omarchly-core    # core logic, runs on any system
cargo run -p omarchly          # the app, on Omarchy
```

The logic lives in `crates/omarchly-core`, with no GTK, so it can be tested anywhere. The app is in `crates/omarchly`. When something breaks, include the output of `omarchly doctor` in your report.

---

## License

[MIT](LICENSE). The optional offline helper in [`offline-helper/`](offline-helper) is a separate program under the [GPL-3.0](offline-helper/LICENSE), because it contains [tinyasr](https://github.com/dkaraush/tinyasr).

Omarchly is an independent project, not affiliated with Omarchy or Cluely. Its features were mapped from how Cluely behaves; its code, prompts and design are its own.
