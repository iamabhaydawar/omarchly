# Omarchly vs Cluely

**Staying out of screen shares costs $959.88 a year with Cluely. With Omarchly it's free, and so is everything else.**

Omarchly is free, open-source software for Linux that does most of what Cluely does, and some things it doesn't. You bring your own AI key, or run a model on your own computer and pay nothing at all.

| | Cluely | Omarchly |
|---|---|---|
| **Price** | Free plan with limited answers and notes. Pro: $299.88 a year. Pro + Undetectability: **$959.88 a year** | **$0**, every feature |
| **AI usage** | Unlimited on paid plans | You pay your AI provider for what you use, or nothing with a local model |
| **Left out of screen shares** | Only on the most expensive plan | Included, using a small Hyprland plugin for whole-screen shares ([how it works, and its limits](PRIVACY.md)) |
| **AI models** | Chosen for you, included in the plan | Your choice: Claude, OpenAI, Gemini, Grok, DeepSeek, Mistral, OpenRouter, Groq, or any OpenAI-style server |
| **Works fully offline** | Not advertised; it's a hosted service | Yes, with Ollama or LM Studio and local Whisper |
| **Files** | Up to 3 on the free plan, unlimited on paid plans | No limit on how many, up to 50 MB each |
| **Account** | Needed | None |
| **Your meetings** | Kept by Cluely while you have an account | Saved on your computer. Only what a question needs goes to the AI and transcription services you picked |
| **Source code** | Closed | Open, MIT license |
| **Scripting** | Not advertised | Commands for the main actions, with JSON status |
| **Runs on** | macOS, Windows, iPhone | Linux: Omarchy with Hyprland |

<sub>Cluely's prices and plans are from its [pricing](https://cluely.com/pricing), [download](https://cluely.com/download) and [privacy](https://cluely.com/privacy-policy) pages on 25 December 2026, during a sale. Yearly prices are shown; paying monthly costs more. Check there for current ones.</sub>

## Where Cluely is ahead

- **It works on Mac, Windows and iPhone.** Omarchly is only for Omarchy and Hyprland.
- **It's quicker to set up.** Sign in and go. Omarchly is built from source and needs an AI key or a local model, and Google Calendar needs a one-time setup.
- **It's more proven.** Omarchly is early, and leaving it out of a real Google Meet or Teams share hasn't been tested yet. Whole-screen shares also need its Hyprland plugin; without it, people see a black box.
- **It has more polish:** menus in other languages, a first-run tutorial, release notes, and updates inside the app.

Omarchly is an independent project and isn't affiliated with Cluely. It contains no Cluely code, prompts or artwork. The Cluely name belongs to its owner.

## Feature by feature

✅ there · 🟡 partly · ↔ done differently · ➕ only in Omarchly · ➖ left out

| Cluely | Omarchly | How |
|---|---|---|
| Floating always-on-top overlay | ✅ | GTK4 window with Hyprland rules: float, pin to all workspaces, top-centre, no focus on open |
| Toggle visibility, Ctrl+\ | ✅ | `SUPER+ALT+\` (global), Ctrl+\ or Esc inside the overlay |
| Ask / assist, Ctrl+Enter | ✅ | `SUPER+ALT+A` assist (screen + recent conversation), `SUPER+ALT+Q` typed question, Ctrl+Enter inside |
| Clear, Ctrl+R | ✅ | Ctrl+R inside, `SUPER+ALT+N` or ⋯ → ＋ (new session); the old session is saved first |
| Start/stop session, Ctrl+Shift+\ | ✅ | `SUPER+ALT+M`, the session button on the pill above the panel (mic to start, ■ to stop), Ctrl+Shift+\ inside |
| Control bar above the panel | ✅ | a pill like Cluely's: the logo opens the dashboard, Hide folds the panel away leaving the pill (then Show), and the session button starts or stops a session |
| Move overlay, Ctrl+arrows | ✅ | Ctrl+arrows inside, `omarchly move up/down/left/right`, or drag it by its bar with the mouse (SUPER+mouse anywhere on it when detectable). The dashboard drags by any empty space |
| Scroll answer, Ctrl+Shift+Up/Down | ✅ | the same keys inside, `omarchly scroll up/down` |
| Scroll back to earlier answers | ✅ | scroll up past the top of an answer: every earlier question and answer of the session, each with its own Copy; **↓ Latest** goes back. A resumed session brings its answers along |
| Mic + system-audio transcript | ✅ | PipeWire: mic as "You", default output monitor as "Them"; speech detection, Whisper (Groq, OpenAI, any compatible server, or local whisper.cpp), or the optional [offline helper](docs/offline.md), which can also take over when the online service fails |
| Live transcript in the overlay | ✅ | the last three lines, with mic/call level meters; the transcript button or Ctrl+T shows all of it with times |
| Questions asked so far | ✅ | the **Questions** button after Recap, or `omarchly questions`: only what the others asked, with times. In person, where only the microphone hears, every question it heard |
| Pause and resume audio | ✅ | the pause button on the pill, Ctrl+P, `omarchly pause`; the session stays open and never idles out |
| Resume a finished session | ✅ | Resume session on its page, or `omarchly resume [id]`: transcript, answers, clock and meeting come back, and new lines are added to the same file |
| Command palette | ✅ | the search button on the pill, Ctrl+K, `omarchly palette`: actions, modes, styles, models, settings and sessions, or ask what you typed |
| Ask across all sessions, people search | ✅ | the search box on Home: Ask answers from every saved session and links the ones it read in full; people from calendar meetings show as results |
| Keep the draft when a question fails | ✅ | the question goes back in the box with Try again (`omarchly retry`); dropped connections are retried twice before that |
| Quick actions row | ✅ | Assist · What should I say? · Follow-up questions · Recap across the top of the panel, as on Cluely |
| Question box with Ctrl ↵ for Assist | ✅ | always visible under the answer; Enter asks, Ctrl+Enter assists |
| "What should I say" | ✅ | the What should I say? button, `omarchly say` |
| Follow-up questions, recap | ✅ | the quick actions row, `omarchly followups`, `omarchly recap` |
| Next meeting with a brief on Home | ✅ | the next meeting as a card: when, title, an AI brief written with your fast model from the invite, the people and earlier meetings with them (cached per version of the meeting; `[calendar] briefs`), Join meeting, Details |
| Meeting page, People in this call | ✅ | names (from the calendar, or made from the address), organizer, replies, email and organization domain, and Previous meetings per person: Omarchly sessions with them and calendar meetings from the last 90 days. **Look them up** (or Settings > Calendar, for every next meeting) adds each person's role, city and a line about their work from public web pages, with links to check; off to start |
| Sessions named after the calendar meeting | ✅ | a session started during a meeting (or up to 10 minutes before) takes its name and its people; answers get the meeting, the attendees, the invite and the brief as context |
| Connected accounts | ✅ | Settings > Calendar: "Account connected: you@…" with Disconnect; Profile > Connected accounts |
| Personalities | ✅ | answer styles: Default, Concise, Detailed, Friendly, Professional, Technical, Confident, plus your own (Settings > Profile); the menu next to Smart, `omarchly personality <name>` |
| Web search | ➕ new | every model, local ones included, looks things up on the internet when a question needs it, and the answer links the sites it used. No account or key. Switch on Home and in Settings > General, `omarchly websearch [on\|off]` |
| Humanize | ➕ new | makes any model's answers sound like a person: plain, spoken wording, without em dashes or stock AI phrases. Code, links and quotes stay exact, and it adds no extra request. Settings > General > Humanize answers, `omarchly humanize [on\|off]` |
| Meeting notes / summary / action items | ✅ | written by themselves when a session ends, with the mode's template (Settings > General, `auto_notes`), or any time with `SUPER+ALT+.`. **Edit** changes them in place and saves as you type; edited notes are never written over without asking |
| Formulas, diagrams, coloured code | ✅ | LaTeX math and Mermaid diagrams are drawn in your theme's colours, and code is coloured by language, in the overlay and the dashboard. All of it happens on this computer |
| Home dashboard and session history | ✅ | dashboard window: sessions grouped by day with AI titles and duration badges, search, and a session page with notes, transcript, answers, your own notes, copy, follow-up email, "ask about this meeting", rename and delete |
| Viewed screen | ✅ | an answer that used a screenshot shows it as a thumbnail; click to enlarge. It's kept in memory until the next answer, not saved with the session |
| Speech detection model | ✅ | a small neural network ([earshot](https://github.com/pykeio/earshot), pure Rust, 19 KB of weights) on this computer tells voices from typing, fans and hum. The loudness check it replaces is still there (`[audio] detector = "loudness"`) |
| Screen understanding | ✅ | grim screenshot of the focused monitor, or a region with slurp (`SUPER+ALT+R`) |
| Screen use off/required | ✅ | Settings > General > Advanced > Use the screen (`[assistant] include_screen`), plus a 📷 toggle per question |
| Ambient mode | ✅ | **Live answers**: the **Live** button under the question box, Settings > General, `omarchly live [on\|off]` or a key. When someone in the meeting asks something, a reply appears by itself from your notes, files and the conversation, and says so when none of them has the answer. A question asked while another is being answered waits its turn, and one you've started answering is left alone. Off to start; never sends your screen |
| Ambient AI chat (outside meetings) | ✅ | Settings > General > Chat outside sessions |
| Detectable toggle | ✅ | the eye button on the overlay bar (crossed out: undetectable), the Detectable switch on the home page and in General and Privacy, `omarchly detectable [on|off]`, and an optional shortcut. Undetectable moves the overlay and the dashboard onto private layer surfaces (gtk4-layer-shell, namespace `omarchly-private`): no dock entry, no workspace indicator, not in the window switcher or a share picker's window list, and left out of every capture: window, tab and workspace shares by Hyprland, and whole-screen shares, recordings and screenshots by the `omarchly-capture` Hyprland plugin, which draws what's behind instead of a black box. During a whole-screen share it can keep, shrink to the bar, or hide until the share ends (Hyprland `screencastv2` events). While undetectable, an **Undetectable** badge sits on the pill and the pill and panel get a glowing inner accent lining; the badge, the eye and the notice say "Omarchly is undetectable for …" with what this machine covers (with or without the capture plugin). Detectable moves the same widgets back into normal windows, so nothing in progress is lost. |
| Click-through, panic hide | ➕ new | `omarchly clickthrough` empties the overlay's input region so the mouse reaches the window under it; `omarchly panic` hides the overlay and the dashboard at once and keeps privacy on. Both can have keys. Ideas from GhostLayer, see [PRIVACY.md](PRIVACY.md) |
| Microphone source, Test microphone | ✅ | Settings > General > Audio: PipeWire devices from `pactl`, a live level meter for up to 30 s |
| Hide widget when hiding | ✅ | Settings > General > Advanced > Hide everything when hiding (off: the overlay collapses to its bar) |
| Open when you log in | ✅ | Settings > General > Advanced; Hyprland's `launch_on_start` is skipped while `~/.config/omarchly/no-autostart` exists |
| Restart to update | ✅ | Settings > General > Check for updates: compares the running build with the project's main version on GitHub, then Update now builds and installs it in a terminal. Works whatever branch your folder is on; a folder with work of your own is left alone and a temporary copy is built |
| Inactivity auto-end | ✅ | "Are you still there?" counts down 60 seconds after 5 minutes with no speech and no questions, then the session ends (Settings > General > Advanced) |
| Google Calendar, upcoming meetings, Join meeting | ✅ | Settings > Calendar: **Sign in with Google** (OAuth for desktop apps with PKCE and a loopback redirect, through your own "Desktop app" client, which the page walks you through once; `calendar.readonly` plus your email; every ticked calendar, without holidays, birthdays or declined meetings), or a private iCal address (Google, Outlook, Proton, Fastmail, Apple), or both; recurring events, exceptions and time zones handled; Join opens Meet/Zoom/Teams links; a reminder notification with **Start Omarchly** |
| Keybinds tab | ✅ | Settings > Keybinds: every global shortcut, type or record it, reset; written to `keybinds.conf`, which `omarchly.lua` reads, then `hyprctl reload` |
| Language (app, transcription, output) | ✅ | Settings > Language: transcription and answer language (the app's menus are English only) |
| Profile, Security, Billing | ↔ local | no hosted account: Profile (name and "about you" for prompts), Privacy & data (retention, delete all, forget keys), Models & keys (your own keys instead of billing) |
| Manage Modes: real-time prompt, notes template, reference files, Set active, templates | ✅ | dashboard > Manage modes: all of these; templates for sales, recruiting (interviewer side), team meetings, 1:1s, lectures and support. The notes template matches Cluely's: section cards (title over instructions), the default Action Items, Summary, Background, Questions and Overview, and Remove template (notes without fixed sections) |
| Smart mode | ✅ | the Smart chip under the question box, `omarchly reasoning`: a second, deeper model with its own effort |
| Effort and fast mode for every provider | ✅ | Settings > Models & keys: the rows follow the chosen models, with the levels each one takes; `[tuning.<provider>]` in config.toml |
| Invisible to screen capture | ✅ with the plugin | window, tab and workspace shares leave Omarchly out entirely. Whole-screen shares, screenshots and recordings show what's behind it when the `omarchly-capture` Hyprland plugin is loaded; without it, Hyprland draws a black box there. Not yet tested in a real Google Meet or Teams share; recorders that read the display directly bypass it. Meeting reminders say only "Your next meeting starts in N min." and don't stay in the notification history. See [PRIVACY.md](PRIVACY.md) |
| No focus when shown | ✅ | `no_initial_focus`; focus is taken only for typing and handed back afterwards |
| Avoid stealing focus | ✅ | Settings > General or the command palette (`[ui] avoid_focus`): clicking the overlay leaves the keyboard with the window you're in, such as your call. Needs layer surfaces (Hyprland has them) |
| Large reference files | ✅ | text, PDFs and spreadsheets too long to send whole are searched on this computer, and the parts that fit the question go to the model, marked with their page or row |
| Context notes | ✅ | Markdown or text files in `~/.config/omarchly/context/` are added to every prompt |
| Theme | ✅ | follows the current Omarchy theme live: colors (`colors.toml`), text size and control styling (`shell.toml`), Hyprland's window rounding, monospace type and Nerd Font icons like the bar; or always dark or light (Settings > General). The app icon in the dock and launcher is redrawn in the theme's colors on every theme switch, through Omarchy's icon sets (black and white elsewhere) |
| Voice questions | ➕ new | Superwhisper through `omarchy-dictation`: `SUPER+ALT+V`, speak, press again, and it sends itself |
| Modes on the overlay | ✅ | mode dropdown; custom modes from the dashboard or `[[modes]]` in config.toml |
| Choice of model | ➕ new | searchable model menu: Claude, OpenAI, Gemini, xAI (Grok), DeepSeek, Mistral, OpenRouter, Groq, Ollama, LM Studio, any OpenAI-style server; models listed live from each provider. A provider row showing every provider with its status (connected, not set up, not reachable) and Tab to step through it; a search that forgives case, punctuation and word order across names, ids, providers and their other names (grok, google, local); a provider not set up is a row that opens its key field; switching keeps the conversation |
| Bring your own keys | ➕ new | keys per provider in Settings > Models & keys (saved privately) or environment variables; Claude also via `ant auth login` |
| Fast vs reasoning models | ➕ new | two slots, each with its own model, one click apart |
| Files in the chat | ➕ extended | Images, text, CSV and JSON, plus Excel, PDF, Word, SQL, Python and other code, drag and drop onto the overlay, many files per session that survive mode changes, and full-dataset analysis through Claude's code execution |
| CLI control | ➕ new | `omarchly <command>` for scripts and keybindings, `omarchly status` as JSON |
| Tray icon and menu | ✅ | an icon in the tray of Omarchy 4's bar. Click for the dashboard; the menu shows or hides the overlay, switches detectable, starts, pauses or stops a session, and opens sessions, settings or Quit. Off in Settings > General > Advanced (`[ui] tray`) |
| Accounts and billing | ➖ skipped | local app: your own Claude sign-in or API key |
| Email integration | ↔ local | the follow-up email opens as a filled-in draft in Gmail (**Send with Gmail**) or your own mail app (`mailto:`); you add the recipient and send. No mailbox access |
| Candidate-side interview templates (Looking for work, Behavioral, Coding, System Design, Case, Recruiter Screen) | ↔ practice only | experimental, off by default: mock interviews in the dashboard. Omarchly asks the questions, then coaches and scores your answers. It doesn't give live answers during a real interview: practice has no call audio, no screen and no way to enter someone else's question, and it can't run during a live session. Live answers are for meetings: the model is told not to answer when you're the one being assessed. The recruiting template for live sessions is for the interviewer |
| Hiding from the running-apps list, event logs and focus monitors | ➖ skipped | that's evading monitoring software, not screen-share privacy. Omarchly is always visible to `ps`, system monitors and audit logs |
| Notification privacy, application log | ➕ new | experimental, off by default: choose what meeting reminders show, and keep a local log without any conversation content, for as many days as you like |
| macOS permission flows | ➖ n/a | Linux needs none; PipeWire and grim work directly |
