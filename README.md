# Omarchly

An AI meeting copilot overlay for [Omarchy](https://omarchy.org) and Hyprland, written in Rust and GTK4. It sits at the top of your screen and:

- listens to your microphone and the call (PipeWire) and shows a live two-speaker transcript;
- reads your screen (grim/slurp);
- answers in real time with the model you pick: Claude by default, or OpenAI, Gemini, xAI (Grok), DeepSeek, Mistral, OpenRouter, Groq, Ollama, LM Studio or any OpenAI-style server, with your own keys;
- reads files you drop on it (CSV, Excel, PDF, Word, JSON, SQL, Python and other code) and, with Claude, runs real analysis over every row;
- takes dictated questions through Superwhisper;
- writes meeting notes and saves every session, titled and searchable;
- has a dashboard with your next meeting and an AI brief for it, a page per meeting with the people in it and earlier meetings with them, session history, a modes manager and every setting.

It follows your Omarchy theme, never takes focus unless you're typing, and has a **detectable / undetectable** switch: undetectable (the default), the overlay and the dashboard become private surfaces, like Omarchy's own bar and menus: they're not in the dock, the workspace indicators, the window switcher or a share picker's window list, window, tab and workspace shares leave them out completely, and meeting reminders don't name the meeting or Omarchly. Whole-screen shares, recordings and screenshots show what's behind them too, thanks to a small Hyprland plugin the installer builds (without it, stock Hyprland draws a black box there; then share a window, a tab or a workspace, or let Omarchly shrink to its bar or hide while a whole-screen share runs, in Settings > Privacy). Click-through (`omarchly clickthrough`) lets the mouse go to the window under the overlay, and `omarchly panic` hides everything at once. [PRIVACY.md](PRIVACY.md) explains how it works and what Linux can't do. The process stays visible to `ps` and system monitors. Detectable, they're normal windows again. While undetectable, the pill says **Undetectable** and the pill and panel get a second, glowing accent lining inside their frame, so you can tell at a glance; hover the badge or the eye for what it covers ("Omarchly is undetectable for screen shares, recordings and screenshots…", or what's still visible if the capture plugin isn't loaded). Flip it with the eye button on the overlay (crossed out means undetectable), on the dashboard's home page, with `omarchly detectable`, or with a shortcut you choose. See [FEATURES.md](FEATURES.md) for how each feature maps to Cluely's, and [TESTING.md](TESTING.md) for a step-by-step test on Omarchy.

> **Recording consent.** Omarchly transcribes other people's voices. Many places require everyone's consent before a conversation is recorded or transcribed. Tell the people you're talking to, and follow your workplace's and school's rules.

## Install (Omarchy 4)

```sh
git clone <your copy of this repo> ~/omarchly   # or copy the folder over
cd ~/omarchly
./install.sh
```

The installer:
- installs missing packages (`gtk4 pkgconf base-devel openssl grim slurp libpulse xdg-utils poppler libnotify git`, and `rust` if there's no `cargo`);
- builds a release binary into `~/.local/bin/omarchly` and adds a desktop entry;
- copies [omarchy/omarchly.lua](omarchy/omarchly.lua) to `~/.config/hypr/`, loads it from `hyprland.lua` and reloads Hyprland;
- remembers the checkout's path so the dashboard can check for updates;
- starts Omarchly hidden and runs `omarchly doctor`.

`./uninstall.sh` removes it again (`--purge` also deletes settings and sessions).

### Sign in

- **Claude:** run `ant auth login` (the Claude CLI, see the [quickstart](https://platform.claude.com/docs/en/cli-sdks-libraries/cli/quickstart)) and Omarchly uses that sign-in. Or paste an API key in the dashboard (Settings > Models & keys), or set `ANTHROPIC_API_KEY`.
- **Other models:** paste an OpenAI, Gemini, xAI, DeepSeek, Mistral, OpenRouter or Groq key in Settings (or set `OPENAI_API_KEY`, `GEMINI_API_KEY`, `XAI_API_KEY`, `DEEPSEEK_API_KEY`, `MISTRAL_API_KEY`, `OPENROUTER_API_KEY`, `GROQ_API_KEY`). Ollama and LM Studio need no key: start them and their models show up. See [Models and your own keys](#models-and-your-own-keys).
- **Transcription** (for listening): a [Groq](https://console.groq.com) key is the default: free tier, fast `whisper-large-v3-turbo`. Paste it in Settings or set `GROQ_API_KEY`. OpenAI, any OpenAI-compatible server, or a local [whisper.cpp server](https://github.com/ggml-org/whisper.cpp/tree/master/examples/server) (fully offline) work too.

## The overlay

A small pill sits above the panel, as on Cluely: the **logo** opens the dashboard, **Hide** folds the panel away and leaves just the pill (it turns into **Show**), and the **session button** starts a session (mic) or, during one, stops it (■). `SUPER+ALT+\` still hides or shows the whole overlay. The pill also shows the session clock or what Omarchly is doing.

More on the pill:

- **Search** (or Ctrl+K) opens the **command palette**: type a few letters to find any action, mode, answer style, model, settings page or saved session, then press Enter. Whatever you type can also be asked as a question, about now or about your past sessions.
- **Pause** (or Ctrl+P), during a session, stops recording and keeps the session open. Press it again to carry on. A paused session never ends by itself.
- **Transcript** (or Ctrl+T) shows the whole conversation so far with times, in place of the last three lines. It follows along unless you scroll up. **Copy** takes all of it.

When nobody has spoken or asked anything for a while (5 minutes unless you change it), **Are you still there?** counts down 60 seconds before the session ends. **Keep going**, a question or any speech cancels it.

If a question can't be answered, it goes back in the question box and **Try again** asks it once more. A connection that drops before the answer starts is retried twice by itself.

The panel is laid out like Cluely's:

- A row of quick actions: **Assist · What should I say? · Follow-up questions · Recap**.
- The question box, always there: "Ask about your screen or conversation, or Ctrl ↵ for Assist". Enter sends; Ctrl+Enter runs Assist instead.
- **Viewed screen:** an answer that used a screenshot shows it above the text. Click it to see it larger. It isn't saved.
- Under it: **Smart**, the **answer style** menu, **⋯**, then the detectable eye, the screenshot toggle, dictation and the round send button.
- **⋯** opens a tools row with the model, the mode, attach files, Screen (right-click for a region), meeting notes, a new session and settings.

**In the bar:** Omarchly's icon sits in the tray. Click it for the dashboard; right-click to show or hide the overlay, switch detectable, or start, pause and stop a session.

## Models and your own keys

The second row of the overlay picks the model:

- **Smart** switches between two models you choose: a quick one for live help and, when Smart is on, a deeper one for hard questions (`omarchly reasoning`). Pick each model in **⋯** with Smart off or on. With Claude, Smart also raises the thinking effort.
- **Answer styles** (personalities) set how answers sound in any mode: Default, Concise, Detailed, Friendly, Professional, Technical or Confident, from the menu next to Smart or `omarchly personality concise`. Add your own in Settings > Profile > Answer styles; they're kept in `~/.config/omarchly/personalities.toml`.
- **The model menu** sets the model for the current slot. Click it and type: the search ignores case, punctuation and word order and matches names, model ids, providers and their other names (`grok`, `google`, `gpt`, `local`), so `opus 5.5`, `claude-opus-5-5` and `5.5 opus` all find Claude Opus 5.5. The provider row lists every provider, set up or not: ● connected (with its model count), ○ not set up, ! not reachable; hover for why. Tab steps through it, Up and Down move, Enter picks, Escape keeps the current model. A provider that isn't set up shows as a row of its own; picking it opens Settings > Models & keys. Switching keeps the conversation. Each provider's models are listed live from its own API once its key is saved, and Ollama and LM Studio list whatever they're serving right now; nothing is a fixed catalog except Claude's. Models marked *text only* can't see screenshots or images; Omarchly answers without them.
- From a terminal: `omarchly models` lists the menu, `omarchly model ollama:llama3.2` picks one.

Keys stay on your machine in `~/.config/omarchly/secrets.toml` (mode 600) and go only to the provider they belong to. Claude can also use your `ant auth login` sign-in. The other cloud providers don't offer a sign-in for apps like this, so those need an API key. Groq's key does both chat and transcription.

| Provider | Reference | Key |
|---|---|---|
| Claude | `anthropic:claude-opus-5-5` | `ant auth login`, Settings, or `ANTHROPIC_API_KEY` |
| OpenAI | `openai:<model>` | Settings or `OPENAI_API_KEY` |
| Gemini | `gemini:<model>` | Settings or `GEMINI_API_KEY` |
| xAI (Grok) | `xai:<model>` | Settings or `XAI_API_KEY` |
| DeepSeek | `deepseek:<model>` | Settings or `DEEPSEEK_API_KEY` |
| Mistral | `mistral:<model>` | Settings or `MISTRAL_API_KEY` |
| OpenRouter | `openrouter:<vendor/model>` | Settings or `OPENROUTER_API_KEY` |
| Groq | `groq:<model>` | Settings or `GROQ_API_KEY` |
| Ollama | `ollama:<model>` | none (`[providers] ollama_url`) |
| LM Studio | `lmstudio:<model>` | none (`[providers] lmstudio_url`) |
| Any OpenAI-style server | `custom:<model>` | Settings → Custom server, URL in Settings |

You can also name models yourself with `[[models]]` in config.toml (for example a GPU box on your network); they come first in the menu.

## Dashboard

`SUPER + ALT + D`, ⚙ on the overlay, the app launcher, or `omarchly dashboard [page]` opens it. It's a normal window; closing it doesn't quit Omarchly.

- **Home:** Start/Stop session, the Detectable switch, your next meetings with a **Join** button for Meet, Zoom and Teams links, and every saved session grouped by day with its duration. Search covers titles, transcripts, answers, notes and the people in each meeting; click a person to see only the sessions with them. **Ask** (or Enter on a longer question) answers from all your saved sessions and lists the ones it read in full. The transcripts it uses go to the model you've picked, as with any question.
- **A session:** **Resume session** picks it up where it stopped and adds to it. An AI-written title and one-line overview, then tabs for Notes (written on demand with the mode's notes template), Transcript, Answers and My notes. Copy the notes or transcript, draft a **follow-up email** (**Send with Gmail** opens it as a draft in your browser, **Open in mail app** in your mail program; you send it), **ask about the meeting**, rename, open the Markdown, delete.
- **Manage modes:** each mode has a real-time prompt, a notes template and reference files. The template is a list of section cards, each a title with what to put in it, edited in place; every mode starts with Action Items, Summary, Background, Questions and Overview, as on Cluely. **＋ Add section** adds one, ✕ removes one, and **Remove template** clears them all so that mode's notes are written without fixed sections (**Use the standard template** brings them back). Reference files (PDF, Word, Excel, CSV, text, up to 20 MB each) used as context whenever it's active. Start from a template (sales call, recruiting, team meeting, 1:1, lecture, customer support) or from scratch. Built-in modes can be edited and reset.
- **Settings:**
  - *General:* updates, detectable, chat outside sessions, colour theme (Omarchy, dark, light), microphone and call-audio devices with a microphone test, and Advanced (use the screen, hide everything or collapse to the bar, open at login, auto-suggest, end idle sessions).
  - *Calendar:* **Sign in with Google** reads every calendar you have ticked in Google Calendar (not holidays or birthdays, and not meetings you declined). Google only allows sign-in through an OAuth client someone registers, so the first time you register your own: a free Google Cloud project with the Calendar API on, published "In production", and a "Desktop app" client. The Calendar page walks you through it with an Open button per step, and reads the client file Google lets you download. That takes about five minutes, once; afterwards it's one click. Omarchly asks only to read calendars and your email address. Or paste a private iCal address instead (Google: Settings > your calendar > Integrate calendar > "Secret address in iCal format"; Outlook, Proton, Fastmail and Apple have one too). You can use both. Once connected, Settings > Calendar and Profile > Connected accounts show the account, with Disconnect.
  - *Meetings:* Home shows your next meeting as a card: when, the title, a short AI brief (written with your fast model from the invite, the people and earlier meetings with them; `[calendar] briefs = false` turns that off) and **Join meeting**. Click it, or **Details**, for the meeting page: the brief (rewrite it any time), **People in this call** (names, organizer, who's coming, email and organization domain) and, for each person, **Previous meetings**: Omarchly sessions with them and calendar meetings from the last 90 days. Omarchly has no people-search service, so it doesn't show job titles or locations it can't see in the invite. A session started during a meeting (or up to ten minutes before) is named after it, and answers in it know the meeting, who's there and the brief.
  - A notification with a **Start Omarchly** button comes a few minutes before each meeting.
  - *Keybinds:* change any global shortcut (type it or record it); Hyprland reloads with it at once.
  - *Profile:* your name and a few lines about you, added to every prompt, plus context notes.
  - *Privacy & data:* how long to keep sessions, delete them all, forget saved keys.
  - *Language:* the language spoken in meetings and the language for answers and notes.
  - *Models & keys:* the fast and reasoning models, Claude effort and fast mode, your keys, a custom server and the transcription provider.
  - *Experimental:* switches for the two features below. Both are off until you turn them on.

Cluely's Profile, Security and Billing pages belong to its hosted account. Omarchly has no account, so those became Profile (what the AI should know about you), Privacy & data, and Models & keys.

## Experimental features

Turn these on in Settings > Experimental, or in config.toml under `[experimental]`. Turning one off puts everything back as it was.

### Interview practice (`interview_practice`)

Mock interviews to prepare with. It adds **Interview practice** to the dashboard's sidebar (`omarchly dashboard practice`).

1. Pick one of six interviews: Looking for Work, Behavioral, Coding, System Design, Case, or Recruiter Screen. Each has its own interviewer instructions, scoring criteria and answer structure. You can rewrite the interviewer's instructions per template, and put the original back.
2. Add the role, the company, the job description and your résumé. Paste them, or load a PDF, Word or text file.
3. Choose the number of questions (1 to 20), the length and tone of answers and feedback, and a style. **Coach** gives feedback after each answer and shows a suggested answer when you ask. **Mock interview** only asks questions, and keeps the feedback, scores and suggested answers for the end.
4. Answer by typing (Ctrl+Enter submits) or with **Speak**, then get a report with a score per criterion, strengths, what to work on and exercises.

Suggested answers use the shape the interview calls for: Situation, Task, Action, Result for behavioral questions; approach, code, time and space complexity and edge cases for coding; requirements, estimates, components and trade-offs for system design. They leave a gap like `[your result]` where your résumé doesn't say, instead of making something up.

Interviews are saved in `~/.local/share/omarchly/practice/` and listed with their scores and your progress per interview type. You can continue one you didn't finish.

It's for rehearsing, not for live interviews: Omarchly writes every question itself, only your microphone is recorded, and it can't run during a live session.

### Privacy controls (`privacy_controls`)

Adds to Settings > Privacy & data: what meeting reminders show (automatic, always the meeting, never the meeting, or no reminders), and an application log with its own retention. See [PRIVACY.md](PRIVACY.md).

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
| `SUPER + ALT + D` | dashboard |

Detectable / undetectable, click-through, panic, the command palette and pause have no default key; give it one in the dashboard (Settings > Keybinds), where you change the others too. They're saved in `~/.config/omarchly/keybinds.conf`.

Inside the overlay: Esc closes or hides it, Ctrl+Enter assists, Ctrl+R starts a new session, Ctrl+K opens the command palette, Ctrl+P pauses or resumes, Ctrl+T shows the whole transcript, Ctrl+Shift+\ toggles listening, Ctrl+arrows move it, Ctrl+Shift+Up/Down scroll the answer. Right-click **Screen** (in **⋯**) to pick a region. Drop files on the overlay to attach them. **⋯** shows the model, mode, files, Screen, notes, new session and settings.

Everything is also a command, so you can bind your own keys or script it:

```
omarchly [toggle|show|hide|assist|ask [text]|screen [--region] [text]|say|followups|recap|notes|
          listen [on|off]|pause [on|off]|resume [id]|transcript [on|off]|palette|retry|voice [start|stop]|reasoning [on|off]|model <ref>|models|attach <file>...|
          detach [name]|mode <name>|move <dir>|scroll <dir>|clear|stop|dashboard [page]|detectable [on|off]|clickthrough [on|off]|panic|settings|reload|status|quit|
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
- `[audio]`: devices (`@DEFAULT_SOURCE@` and `@DEFAULT_MONITOR@`), what counts as speech (`detector`: `ai`, a small model on this computer, or `loudness`), timing and sensitivity (raise it if quiet voices are missed).
- `[assistant]`: mode, auto-assist, whether to include the screen, how much transcript to send, answer language, chat outside sessions, end idle sessions.
- `[profile]`: your name and a note about you for every prompt.
- `[calendar]`: reminder minutes, days ahead, refresh interval (the iCal address and the Google client and sign-in are secrets, kept in secrets.toml).
- `[screen]`: monitor or all monitors, size and quality, and what the overlay does during a screenshot.
- `[privacy]`: hide from screen share, click-through, what to do during a whole-screen share (`keep`, `bar`, `hide`), save sessions, how many days to keep them. With the experimental privacy controls: `notifications` (`auto`, `full`, `private`, `off`), `app_log` and `log_keep_days` (14; 0 keeps everything).
- `[experimental]`: `interview_practice` and `privacy_controls`, both `false` to start.
- `[voice]`: the dictation start and stop commands.
- `[ui]`: theme, the tray icon (`tray`), hide everything or collapse to the bar, width, maximum answer height, opacity, font size (0 follows Omarchy's text size). The overlay also follows the theme's `shell.toml` and Hyprland's window rounding, so it looks like the rest of the shell.
- `[[modes]]`: your own modes, each with its own prompt. Modes made in the dashboard live in `~/.config/omarchly/modes/<name>/` (`mode.toml` plus a `files/` folder).
- `[[models]]`: your own named models.

Notes in `~/.config/omarchly/context/*.md` (your role, a product sheet, an agenda) are added to every prompt. Sessions are saved in `~/.local/share/omarchly/sessions/` as Markdown plus a JSON copy the dashboard reads. Keys saved from Settings go in `~/.config/omarchly/secrets.toml` (mode 600).

## How it's built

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
