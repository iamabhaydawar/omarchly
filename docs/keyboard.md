# Keyboard and commands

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

Live answers, detectable / undetectable, click-through, panic, the command palette and pause have no default key; give it one in the dashboard (Settings > Keybinds), where you change the others too. They're saved in `~/.config/omarchly/keybinds.conf`.

With the mouse, drag the overlay by its bar: the logo, the buttons or the space between them. A click still does what it did. The dashboard drags by any empty space in it.

Scroll up past the top of an answer (wheel, touchpad, or **↑ earlier answers**) to read the session's earlier questions and answers. **↓ Latest** goes back to the newest; so does asking something new. If you closed the answer with ✕, scrolling up over the panel opens it again.

**Questions**, after Recap, lists what the others have asked so far, with times; click it again or ✕ to go back to the answer.

Inside the overlay: Esc closes or hides it, Ctrl+Enter assists, Ctrl+R starts a new session, Ctrl+K opens the command palette, Ctrl+P pauses or resumes, Ctrl+T shows the whole transcript, Ctrl+Shift+\ toggles listening, Ctrl+arrows move it (also while you type, and on to the next monitor), Ctrl+Shift+Up/Down scroll the answer, and up past its top the earlier ones. Right-click **Screen** (in **⋯**) to pick a region. Drop files on the overlay to attach them. **⋯** shows the model, mode, files, Screen, notes, new session and settings.

Everything is also a command, so you can bind your own keys or script it:

```
omarchly [toggle|show|hide|assist|ask [text]|screen [--region] [text]|say|followups|recap|notes|
          listen [on|off]|pause [on|off]|resume [id]|transcript [on|off]|questions [on|off]|live [on|off]|palette|retry|voice [start|stop]|reasoning [on|off]|humanize [on|off]|websearch [on|off]|personality <name>|model <ref>|models|attach <file>...|
          detach [name]|mode <name>|move <dir>|scroll <dir>|clear|stop|dashboard [page]|detectable [on|off]|clickthrough [on|off]|panic|settings|reload|status|quit|
          doctor|config-path]
```

---

[← Back to the README](../README.md)
