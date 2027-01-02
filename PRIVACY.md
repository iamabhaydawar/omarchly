# Privacy architecture

How Omarchly keeps itself out of screen shares, recordings and window lists on
Omarchy (Arch Linux, Hyprland, Wayland), what it borrowed from
[GhostLayer](https://github.com/yranjan06/GhostLayer_version2), and what Linux
can't do that macOS can.

## Undetectable mode

One switch (the eye button, `omarchly detectable`, Settings, or a key). When
it's on:

| What | How | Documented by |
| --- | --- | --- |
| Not in the dock, workspace indicators, window switcher, or a share picker's window list | the overlay and the dashboard become layer surfaces in the `omarchly-private` namespace, like Omarchy's own bar and menus. The widgets move between window kinds, so a typed question, the answer and the model survive the switch | wlr-layer-shell protocol, gtk4-layer-shell |
| Left out of window, tab and workspace shares | those captures draw only what was asked for; Hyprland skips windows and layers with `no_screen_share` | Hyprland window and layer rules |
| Left out of whole-screen shares, recordings and screenshots, showing what's behind it | the `omarchly-capture` Hyprland plugin (below). Without it, `no_screen_share` makes Hyprland draw a black box there | Hyprland plugin API; layer rule in `omarchly.lua` |
| Reacts to whole-screen shares | Omarchly follows Hyprland's `screencastv2` events and, after a share has lasted 1.5 s (screenshots are shorter), does what `[privacy] whole_screen_share` says: `keep` (and tell you once), shrink to the `bar`, or `hide` until the share ends, then puts back only what is still as the share left it | Hyprland IPC event socket |
| Meeting reminders | name neither the meeting nor Omarchly, and aren't kept in the notification history | freedesktop notification hints (`transient`) |

Off, everything is a normal window again.

Always, in either mode:

- **Click-through** (`omarchly clickthrough`, Settings > Privacy, or a key): the
  overlay's input region is emptied, so the mouse goes to the window under
  it. Omarchly's keys still work.
- **Panic** (`omarchly panic`, or a key): the overlay and the dashboard hide at
  once. Privacy stays as it is; the show key brings the overlay back.
- **The process is not hidden.** `ps`, `top`, system monitors and security
  tools see Omarchly as usual. Nothing touches the kernel, other processes or
  the compositor's code.

## Focus and windows

- The overlay opens without taking keyboard focus (`no_initial_focus`), so you can keep typing in the app you're in, and a screen reader stays where it was. It takes focus only when you type to it, and hands it back afterwards.
- **Avoid stealing focus** (Settings > General, `[ui] avoid_focus`) also leaves the keyboard where it is when you click the overlay, for pressing a button here while you type in a call. It uses the layer-shell protocol's keyboard setting. It's a convenience, not a disguise: Omarchly still shows in `ps`, and in shares while detectable.
- Every shortcut can be changed in Settings > Keybinds, including show/hide, panic, click-through and detectable.

## Experimental privacy controls

Off by default. Turn them on in Settings > Experimental or with `[experimental] privacy_controls = true`; then they're in Settings > Privacy & data.

| Setting | Choices |
| --- | --- |
| `[privacy] notifications` | `auto`: the meeting's name, hidden in undetectable mode (how it works without the flag). `full`: always the name. `private`: never the name, and not kept in the notification history. `off`: no reminders |
| `[privacy] app_log` | keep an application log in `~/.local/state/omarchly/logs/`, one file a day, readable only by you |
| `[privacy] log_keep_days` | delete log files after this many days (14; 0 keeps them all). Checked at start, when settings change, and every six hours |

The log says what Omarchly did (settings loaded, listening started, session saved, answer finished) and what failed. It never holds what was said, asked or answered. Error messages have keys, email addresses, web address paths and quoted text taken out before they're written. Nothing sends it anywhere.

## What stays on this computer, and what doesn't

Sessions, notes, mock interviews, settings, keys and logs are files in your home folder, and Omarchly has no server or telemetry. What you ask, and the context it needs, goes to the AI model you picked; speech goes to the transcription service you picked. Choose a local model (Ollama, LM Studio) and local transcription (whisper.cpp or the [offline helper](docs/offline.md)) to keep those here too, and turn web search off. With the offline helper only as a fallback, speech still goes to the online service whenever that works.

Besides meeting briefs (below), two things are sent without a click:

- **Notes when a session ends** (on by default): the session's transcript goes to your model, the same as clicking Write notes. Turn it off in Settings > General or with `[assistant] auto_notes = false`.
- **Live answers** (off by default): each question someone asks in a session sends the recent conversation, your notes and attached files to your model. No screenshot.

**Looking people up** is off by default. When you click **Look them up**, or turn it on for every next meeting, a person's name and their company's web domain go to [Exa](https://exa.ai) (or [Parallel](https://parallel.ai), or your own search server), and the pages found go to your fast model, which is told to keep to their work and to say nothing unless it's clearly them. Their email address isn't sent for this. Personal addresses, first names alone, rooms and shared mailboxes are skipped. The result is kept in `people.json` next to your config, readable only by you, for 30 days; **Forget them** in Settings > Calendar deletes it. These are other people's details: use them only for the meeting.

Formulas, diagrams, coloured code and the search inside long files are all done on this computer.

Web search is on by default, for local models too. When a model decides to look something up, the words it searches for go to [Exa](https://exa.ai), or to [Parallel](https://parallel.ai) when Exa fails, without an account or anything else from Omarchly; like any website, they see your internet address. The model writes those words. It is told to leave out names of people in the conversation and anything private, but nothing can guarantee that. The transcript, the screenshot and your notes are not sent. Switch it off on Home, in Settings > General or with `omarchly websearch off`, or use a search server of your own (`[assistant] web_search_url`).

Interview practice (experimental) sends your résumé, the job description and your answers to that same model. Speaking an answer records the microphone only, between pressing **Speak** and stopping, leaving the page or closing the window. The résumé and job description are kept in `~/.local/share/omarchly/practice/setup.json` for next time, unless Save sessions is off. **Delete all sessions** removes them and every mock interview.

Omarchly doesn't hide its process, change or suppress the systemd journal or audit logs, or interfere with monitoring, accessibility or security software.

## The capture plugin

Hyprland builds a whole-screen capture by copying the finished frame and then
painting black over every `no_screen_share` surface: by then, what was behind
them is gone. For window, workspace and toplevel captures, Hyprland instead
draws the scene again with those surfaces left out.

`hyprland-plugin/` (about 150 lines of C++) does the same for whole-screen
captures, which covers screen shares, recordings and screenshots, while a
`no_screen_share` surface is on the captured monitor. It begins the capture the way Hyprland
begins a workspace capture (its own blur buffers, the monitor's projection,
the renderer's "capture" flag that skips hidden surfaces). Then it draws the
active workspace with the shell layers: wallpaper, bar, windows, overlays,
plus a special workspace if one is open, and the cursor. With nothing hidden
on screen, or for region captures, rotated monitors or a locked session,
Hyprland's own code runs unchanged.

- **Install:** `install.sh` builds it against the installed Hyprland headers
  into `~/.local/lib/omarchly/omarchly-capture.so`, and `omarchly.lua` loads it
  with `hl.plugin.load`. Set `OMARCHLY_NO_CAPTURE_PLUGIN=1` to skip it.
- **Hyprland updates:** the plugin only loads into the exact Hyprland build it
  was compiled for (Hyprland checks this). After an update it refuses to load,
  shows a notification, and captures fall back to black boxes until you run
  `./install.sh --no-deps` again. `omarchly doctor` says which state you're in.
- **Cost:** one extra scene render per captured frame, only while something
  hidden is on screen (about 13 ms more per screenshot in testing).
- **Scope:** it applies to every `no_screen_share` window and layer, not just
  Omarchly's, so any window you hide with that rule disappears from captures
  too, instead of turning black.
- **Tested:** in a nested Hyprland 0.57.2, with a hidden layer, a hidden
  floating window, a transparent window behind them, blur on, hyprbars
  loaded, and 300 captures in a row while moving windows and switching
  workspaces.

## GhostLayer, compared

GhostLayer (GhostPrompt) is a Flutter teleprompter for macOS. Its privacy rests
on four native calls in `MainFlutterWindow.swift`:

| GhostLayer (macOS) | Omarchly (Hyprland) |
| --- | --- |
| `NSWindow.sharingType = .none`: macOS composites captures without the window, so a share shows what's behind it | `no_screen_share` plus the capture plugin, which composites whole-screen captures without Omarchly the same way. Window, tab and workspace shares leave it out with or without the plugin |
| `ignoresMouseEvents` click-through, with hotkeys to drive it | an empty Wayland input region, toggled by `omarchly clickthrough` or a key |
| `LSUIElement`: no Dock icon | layer surfaces in undetectable mode: no dock entry or window-list entry |
| `.statusBar` window level | the overlay layer, above full-screen windows |
| Panic hide (`Cmd+Shift+H`), which also turns privacy off | `omarchly panic`, which keeps privacy on |
| Services that roll their state back if a native call fails | Omarchly falls back to a normal window when layer surfaces aren't offered, and saves the setting only after applying it |

Reference only: no GhostLayer code is used, and its macOS-only calls have no
Linux equivalent to copy. GhostLayer's source is public, so its behavior could
be read there directly.

## Limitations on Linux

- **Stock Hyprland shows a black box in whole-screen captures.** It copies
  the finished screen image and paints black over hidden windows
  (`ScreenshareFrame.cpp`). No setting or rule changes that, which is why the
  capture plugin exists. Without the plugin (not built, or built for a
  different Hyprland version), share a window, a tab, or a workspace instead,
  or set `whole_screen_share = "hide"`.
- **The plugin depends on Hyprland internals.** It is rebuilt for each
  Hyprland version, and a future Hyprland may change the functions it builds
  on. Then the build fails or the plugin won't load, and captures go back to
  black boxes. It never fails open: Omarchly stays hidden either way.
- **Direct framebuffer capture bypasses all of this.** Recorders that read the
  display through KMS/DRM (for example gpu-screen-recorder's KMS mode, which
  needs extra privileges) never ask Hyprland, so `no_screen_share` doesn't
  apply. Portal-based sharing (browsers, OBS's PipeWire source, Zoom, Meet) goes
  through Hyprland and is covered.
- **Other compositors.** Layer surfaces work on most wlroots compositors and
  KDE; `no_screen_share` and the `screencastv2` events are Hyprland's. On
  GNOME and X11, Omarchly runs as a normal window and can't hide from capture.
- **Things drawn by other programs** (the system file picker, notifications
  shown by the shell) follow their own rules. A meeting reminder that pops up
  during a whole-screen share is visible in it, so use `private` or `off` if
  that matters.
- **Notification history** depends on the notification program. Hidden
  reminders ask not to be kept (`transient`), and mako honours that; others
  may not.
- **The tray icon stays in the bar in undetectable mode**, so sharing a whole
  screen that shows the bar shows the icon (and its menu, if you open it). The
  bar draws it, so Omarchly can't leave it out. Turn it off in Settings >
  General > Advanced, or with `[ui] tray = false`.
- **Send with Gmail puts the draft in the page's address**, which is how Gmail
  takes one. It goes to Google and stays in your browser's history. Use
  **Copy** to avoid that.

## Google sign-in

Signing in with Google (Settings > Calendar) uses your own OAuth client, so no one else's server is involved: the browser talks to Google, Google hands the result back to a one-time address on 127.0.0.1, and Omarchly talks to Google's Calendar API directly. It asks only to read your calendars (`calendar.readonly`) and for your email address, to show who's signed in. The client and the sign-in are kept in `secrets.toml` (readable only by you). Sign out removes them and tells Google to revoke the access.

Meeting briefs, and answers during a meeting's session, send that meeting's title, time, invite text and the attendees' names and email addresses to the AI model you chose (your fast model for briefs), like everything else Omarchly asks it. Briefs are kept in `briefs.json` next to your config. Turn automatic briefs off with `[calendar] briefs = false`; a meeting page still lets you write one when you want it.
