# Cluely feature map → Omarchly

This map comes from analyzing the Cluely desktop app installed on the Windows side (version 2.0.214) with [REA](https://github.com/morluto/rea) (`rea analyze-javascript-application`), plus reading which Electron and OS facilities its main process uses. Only behavior was taken from it: what the app does, its settings and its default shortcuts. Omarchly's code, prompts and design are written from scratch. No Cluely code, prompts, assets, endpoints or credentials are used.

## What the analysis found

- **Structure:** an Electron app. The main process is `dist-electron/main.js` (2.3 MB, bundled), with a tiny preload and a Vite/React renderer of about 2,000 chunks. Most chunks are syntax-highlighter grammars, diagram renderers, KaTeX fonts, and account and billing UI.
- **IPC:** REA saw 2 main-process handlers whose channel names are dynamic. That fits a single typed RPC bridge, not many literal channels, so the feature list below comes from the settings schema and the APIs used.
- **Windows:** 7 BrowserWindow constructions (overlay, control bar, onboarding, settings and so on). Content protection (`setContentProtection`) is used, along with skip-taskbar and non-focusable windows.
- **Audio:** microphone recording through `node-record-lpcm16`/`sox`, plus system-audio capture (an `audiotee` helper on macOS, loopback on Windows).
- **Screen:** `desktopCapturer` for screenshots.
- **Other:** tray icon, auto-updater, a custom URL scheme for sign-in, and a hosted account.
- **Dashboard (2.0.216):** the home window and its settings were mapped from the user interface itself (screenshots) and the labels in the renderer: Home with upcoming meetings and sessions by day; Settings with General, Calendar, Keybinds, Profile, Security, Language, Billing and help pages; Manage Modes with a real-time prompt, notes template and reference files. Profile, Security and Billing are the hosted account (name, email, password, passkeys, devices, subscription).

### Settings schema (from the main process)

| Cluely setting | Meaning |
|---|---|
| `shortcuts.toggleVisibility` = Ctrl+\ | show/hide the overlay |
| `shortcuts.ask` = Ctrl+Enter | "help me now" with screen and conversation |
| `shortcuts.clear` = Ctrl+R | clear the conversation |
| `shortcuts.toggleSession` = Ctrl+Shift+\ | start/stop the listening session |
| `shortcuts.move*` = Ctrl+arrows | move the overlay |
| `shortcuts.scroll*` = Ctrl+Shift+Up/Down | scroll the answer |
| `isInvisible`, `noFocusWhenInvisible` | hide the overlay from screen capture; don't take focus |
| `isAmbientEnabled` | suggest answers by itself while listening |
| `screenUse`: off / required | attach screenshots or not |
| `smartMode` | a slower, more thorough model |
| `theme`, `uiLanguage` | appearance and language |
| `permissions.*` | macOS mic/screen/accessibility state |

Cluely has no model picker and no way to use your own keys: the app sends each request to Cluely's server with a few switches (screen on/off, smart mode, meeting mode, transcript) and the server chooses the model. Its chat accepts attachments of images and plain text (`image/*`, txt, html, md, csv, xml, json, css), sent with the message.

Renderer screens include quick actions ("What should I say", "Follow-up", "Recap"), the live transcript with pause, meeting notes (summary, action items), a session history, file uploads for context, and calendar/email integrations.

## Feature by feature

| Cluely | Omarchly | How |
|---|---|---|
| Floating always-on-top overlay | ✅ | GTK4 window with Hyprland rules: float, pin to all workspaces, top-centre, no focus on open |
| Toggle visibility, Ctrl+\ | ✅ | `SUPER+ALT+\` (global), Ctrl+\ or Esc inside the overlay |
| Ask / assist, Ctrl+Enter | ✅ | `SUPER+ALT+A` assist (screen + recent conversation), `SUPER+ALT+Q` typed question, Ctrl+Enter inside |
| Clear, Ctrl+R | ✅ | Ctrl+R inside, `SUPER+ALT+N` or ⋯ → ＋ (new session); the old session is saved first |
| Start/stop session, Ctrl+Shift+\ | ✅ | `SUPER+ALT+M`, the session button on the pill above the panel (mic to start, ■ to stop), Ctrl+Shift+\ inside |
| Control bar above the panel | ✅ | a pill like Cluely's: the logo opens the dashboard, Hide folds the panel away leaving the pill (then Show), and the session button starts or stops a session |
| Move overlay, Ctrl+arrows | ✅ | Ctrl+arrows inside, `omarchly move up/down/left/right`, or drag with SUPER+mouse |
| Scroll answer, Ctrl+Shift+Up/Down | ✅ | the same keys inside, `omarchly scroll up/down` |
| Mic + system-audio transcript | ✅ | PipeWire: mic as "You", default output monitor as "Them"; speech detection, Whisper (Groq, OpenAI, any compatible server, or local whisper.cpp) |
| Live transcript in the overlay | ✅ | the last three lines, with mic/call level meters; the transcript button or Ctrl+T shows all of it with times |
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
| Meeting page, People in this call | ✅ | names (from the calendar, or made from the address), organizer, replies, email and organization domain, and Previous meetings per person: Omarchly sessions with them and calendar meetings from the last 90 days. Cluely also shows job titles and locations from a people-data service; Omarchly shows only what the invite and your history hold |
| Sessions named after the calendar meeting | ✅ | a session started during a meeting (or up to 10 minutes before) takes its name and its people; answers get the meeting, the attendees, the invite and the brief as context |
| Connected accounts | ✅ | Settings > Calendar: "Account connected: you@…" with Disconnect; Profile > Connected accounts |
| Personalities | ✅ | answer styles: Default, Concise, Detailed, Friendly, Professional, Technical, Confident, plus your own (Settings > Profile); the menu next to Smart, `omarchly personality <name>` |
| Meeting notes / summary / action items | ✅ | `SUPER+ALT+.`: summary, decisions, action items, open questions, a follow-up message draft |
| Home dashboard and session history | ✅ | dashboard window: sessions grouped by day with AI titles and duration badges, search, and a session page with notes, transcript, answers, your own notes, copy, follow-up email, "ask about this meeting", rename and delete |
| Viewed screen | ✅ | an answer that used a screenshot shows it as a thumbnail; click to enlarge. It's kept in memory until the next answer, not saved with the session |
| Speech detection model | ✅ | a small neural network ([earshot](https://github.com/pykeio/earshot), pure Rust, 19 KB of weights) on this computer tells voices from typing, fans and hum; Cluely uses Silero VAD. The loudness check it replaces is still there (`[audio] detector = "loudness"`) |
| Screen understanding | ✅ | grim screenshot of the focused monitor, or a region with slurp (`SUPER+ALT+R`) |
| Screen use off/required | ✅ | Settings > General > Advanced > Use the screen (`[assistant] include_screen`), plus a 📷 toggle per question |
| Ambient mode | ✅ | Settings > General > Advanced > Suggest answers by itself (`auto_assist`): suggests what to say when the other side asks a question |
| Ambient AI chat (outside meetings) | ✅ | Settings > General > Chat outside sessions |
| Detectable toggle | ✅ | the eye button on the overlay bar (crossed out: undetectable), the Detectable switch on the home page and in General and Privacy, `omarchly detectable [on|off]`, and an optional shortcut. Undetectable moves the overlay and the dashboard onto private layer surfaces (gtk4-layer-shell, namespace `omarchly-private`): no dock entry, no workspace indicator, not in the window switcher or a share picker's window list, and left out of every capture: window, tab and workspace shares by Hyprland, and whole-screen shares, recordings and screenshots by the `omarchly-capture` Hyprland plugin, which draws what's behind instead of a black box. During a whole-screen share it can keep, shrink to the bar, or hide until the share ends (Hyprland `screencastv2` events). While undetectable, an **Undetectable** badge sits on the pill and the pill and panel get a glowing inner accent lining; the badge, the eye and the notice say "Omarchly is undetectable for …" with what this machine covers (with or without the capture plugin). Detectable moves the same widgets back into normal windows, so nothing in progress is lost. Cluely is one app with this toggle, not two builds |
| Click-through, panic hide | ➕ new | `omarchly clickthrough` empties the overlay's input region so the mouse reaches the window under it; `omarchly panic` hides the overlay and the dashboard at once and keeps privacy on. Both can have keys. Ideas from GhostLayer, see [PRIVACY.md](PRIVACY.md) |
| Microphone source, Test microphone | ✅ | Settings > General > Audio: PipeWire devices from `pactl`, a live level meter for up to 30 s |
| Hide widget when hiding | ✅ | Settings > General > Advanced > Hide everything when hiding (off: the overlay collapses to its bar) |
| Open when you log in | ✅ | Settings > General > Advanced; Hyprland's `launch_on_start` is skipped while `~/.config/omarchly/no-autostart` exists |
| Restart to update | ✅ | Settings > General > Check for updates: `git fetch` on the checkout you installed from, then Update now runs `git pull && ./install.sh` in a terminal |
| Inactivity auto-end | ✅ | "Are you still there?" counts down 60 seconds after 5 minutes with no speech and no questions, then the session ends (Settings > General > Advanced) |
| Google Calendar, upcoming meetings, Join meeting | ✅ | Settings > Calendar: **Sign in with Google** (OAuth for desktop apps with PKCE and a loopback redirect, through your own "Desktop app" client, which the page walks you through once; `calendar.readonly` plus your email; every ticked calendar, without holidays, birthdays or declined meetings), or a private iCal address (Google, Outlook, Proton, Fastmail, Apple), or both; recurring events, exceptions and time zones handled; Join opens Meet/Zoom/Teams links; a reminder notification with **Start Omarchly** |
| Keybinds tab | ✅ | Settings > Keybinds: every global shortcut, type or record it, reset; written to `keybinds.conf`, which `omarchly.lua` reads, then `hyprctl reload` |
| Language (app, transcription, output) | ✅ | Settings > Language: transcription and answer language (the app's menus are English only) |
| Profile, Security, Billing | ↔ local | no hosted account: Profile (name and "about you" for prompts), Privacy & data (retention, delete all, forget keys), Models & keys (your own keys instead of billing) |
| Manage Modes: real-time prompt, notes template, reference files, Set active, templates | ✅ | dashboard > Manage modes: all of these; templates for sales, recruiting (interviewer side), team meetings, 1:1s, lectures and support. The notes template matches Cluely's: section cards (title over instructions), the default Action Items, Summary, Background, Questions and Overview, and Remove template (notes without fixed sections) |
| Smart mode | ✅ | the Smart chip under the question box, `omarchly reasoning`: a second, deeper model (and higher Claude effort) |
| Invisible to screen capture | 🟡 | window, tab and workspace shares leave Omarchly out entirely, like Cluely. Whole-screen shares, screenshots and recordings copy the screen as displayed, and Hyprland's `no_screen_share` layer rule covers Omarchly there with a black box: the compositor has no way to show what's underneath (it's hard-coded in Hyprland 0.57). Meeting reminders say only "Your next meeting starts in N min." and don't stay in the notification history |
| No focus when shown | ✅ | `no_initial_focus`; focus is taken only for typing and handed back afterwards |
| Context notes | ✅ | Markdown or text files in `~/.config/omarchly/context/` are added to every prompt |
| Theme | ✅ | follows the current Omarchy theme live: colors (`colors.toml`), text size and control styling (`shell.toml`), Hyprland's window rounding, monospace type and Nerd Font icons like the bar; or always dark or light (Settings > General). The app icon in the dock and launcher is redrawn in the theme's colors on every theme switch, through Omarchy's icon sets (black and white elsewhere) |
| Voice questions | ➕ new | Superwhisper through `omarchy-dictation`: `SUPER+ALT+V`, speak, press again, and it sends itself |
| Modes on the overlay | ✅ | mode dropdown; custom modes from the dashboard or `[[modes]]` in config.toml |
| Choice of model | ➕ new | searchable model menu: Claude, OpenAI, Gemini, xAI (Grok), DeepSeek, Mistral, OpenRouter, Groq, Ollama, LM Studio, any OpenAI-style server; models listed live from each provider. A provider row showing every provider with its status (connected, not set up, not reachable) and Tab to step through it; a search that forgives case, punctuation and word order across names, ids, providers and their other names (grok, google, local); a provider not set up is a row that opens its key field; switching keeps the conversation |
| Bring your own keys | ➕ new | keys per provider in Settings > Models & keys (saved privately) or environment variables; Claude also via `ant auth login` |
| Fast vs reasoning models | ➕ new | two slots, each with its own model, one click apart |
| Files in the chat | ➕ extended | Cluely accepts images and plain text (txt, md, csv, json, html, xml, css). Omarchly adds Excel, PDF, Word, SQL, Python and other code, drag and drop onto the overlay, many files per session that survive mode changes, and full-dataset analysis through Claude's code execution |
| CLI control | ➕ new | `omarchly <command>` for scripts and keybindings, `omarchly status` as JSON |
| Tray icon and menu | ✅ | an icon in the tray of Omarchy 4's bar. Click for the dashboard; the menu shows or hides the overlay, switches detectable, starts, pauses or stops a session, and opens sessions, settings or Quit. Off in Settings > General > Advanced (`[ui] tray`) |
| Accounts and billing | ➖ skipped | local app: your own Claude sign-in or API key |
| Email integration | ↔ local | the follow-up email opens as a filled-in draft in Gmail (**Send with Gmail**) or your own mail app (`mailto:`); you add the recipient and send. No mailbox access |
| Candidate-side interview templates (Looking for work, Behavioral, Coding, System Design, Case, Recruiter Screen) | ↔ practice only | experimental, off by default: mock interviews in the dashboard. Omarchly asks the questions, then coaches and scores your answers. It doesn't give live answers during a real interview: practice has no call audio, no screen and no way to enter someone else's question, and it can't run during a live session. The recruiting template for live sessions is for the interviewer |
| Hiding from the running-apps list, event logs and focus monitors | ➖ skipped | that's evading monitoring software, not screen-share privacy. Omarchly is always visible to `ps`, system monitors and audit logs |
| Notification privacy, application log | ➕ new | experimental, off by default: choose what meeting reminders show, and keep a local log without any conversation content, for as many days as you like |
| macOS permission flows | ➖ n/a | Linux needs none; PipeWire and grim work directly |

## Still missing, compared with Cluely 2.0.217

Checked on 25 December 2026 against the installed Windows app. Text that exists only in Cluely's translation tables, with nothing in the app that uses it, isn't counted.

- **Missing:** menus in other languages (Cluely has 27), a first-run tutorial, and a release notes page.
- **Partly there:** updates (Omarchly updates from its git checkout, not inside the app), and attendees in meeting reminders.
