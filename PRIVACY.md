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
| Covered in whole-screen shares, recordings and screenshots | `no_screen_share` makes Hyprland draw a black box over Omarchly | Hyprland layer rule in `omarchly.lua` |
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

## GhostLayer, compared

GhostLayer (GhostPrompt) is a Flutter teleprompter for macOS. Its privacy rests
on four native calls in `MainFlutterWindow.swift`:

| GhostLayer (macOS) | Omarchly (Hyprland) |
| --- | --- |
| `NSWindow.sharingType = .none`: macOS composites captures without the window, so a share shows what's behind it | `no_screen_share`. Window, tab and workspace shares leave Omarchly out the same way. A whole-screen share copies the screen as displayed, so Hyprland can only cover Omarchly (see below) |
| `ignoresMouseEvents` click-through, with hotkeys to drive it | an empty Wayland input region, toggled by `omarchly clickthrough` or a key |
| `LSUIElement`: no Dock icon | layer surfaces in undetectable mode: no dock entry or window-list entry |
| `.statusBar` window level | the overlay layer, above full-screen windows |
| Panic hide (`Cmd+Shift+H`), which also turns privacy off | `omarchly panic`, which keeps privacy on |
| Services that roll their state back if a native call fails | Omarchly falls back to a normal window when layer surfaces aren't offered, and saves the setting only after applying it |

Reference only: no GhostLayer code is used, and its macOS-only calls have no
Linux equivalent to copy. GhostLayer's source is public, so reading it needed no
reverse engineering (REA wasn't used).

## Limitations on Linux

- **Whole-screen shares and screenshots show a black box.** They copy the
  finished screen image. Hyprland 0.57 hard-codes black for hidden windows
  there (`ScreenshareFrame.cpp`), and no setting or rule leaves the area
  transparent. macOS can do it because its window server composites captures
  separately. To leave no trace, share a window, a tab, or a workspace (the
  Workspaces tab in Hyprland's share picker), or set
  `whole_screen_share = "hide"`.
- **Direct framebuffer capture bypasses all of this.** Recorders that read the
  display through KMS/DRM (for example gpu-screen-recorder's KMS mode, which
  needs extra privileges) never ask Hyprland, so `no_screen_share` doesn't
  apply. Portal-based sharing (browsers, OBS's PipeWire source, Zoom, Meet) goes
  through Hyprland and is covered.
- **Other compositors.** Layer surfaces work on most wlroots compositors and
  KDE; `no_screen_share` and the `screencastv2` events are Hyprland's. On
  GNOME and X11, Omarchly runs as a normal window and can't hide from capture.
- **Things drawn by other programs** (the system file picker, notifications
  shown by the shell) follow their own rules.
- **A private dashboard can't be dragged.** It opens in the middle of the
  screen, and Escape closes it.
