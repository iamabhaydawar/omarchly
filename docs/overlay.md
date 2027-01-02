# The overlay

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
- Under it: **Smart**, **Live** (see below), the **answer style** menu, **⋯**, then the detectable eye, the screenshot toggle, dictation and the round send button.
- **⋯** opens a tools row with the model, the mode, attach files, Screen (right-click for a region), meeting notes, a new session and settings.

**In the bar:** Omarchly's icon sits in the tray. Click it for the dashboard; right-click to show or hide the overlay, switch detectable, or start, pause and stop a session.

## Live answers

With **Live** on (the button, `omarchly live`, or Settings > General), a reply you can say appears by itself when someone in the meeting asks something. It uses your notes, your attached files, the calendar invite and what was said earlier. When none of those has the answer, it gives you an honest line for now instead of a guess.

- It listens for questions from the call ("Them") while a session is running. Small checks like "Right?" or "Can you hear me?" don't count.
- A question asked while another answer is being written waits its turn. If you've started answering, or 25 seconds have passed, it's left alone. There are at least 10 seconds between two (`auto_assist_cooldown_secs`).
- Each one sends the recent conversation to your model, like **What should I say?**, but never a screenshot.
- It doesn't bring back an overlay you've hidden; the answer is there when you open it.
- It's for meetings. The model is told not to answer when you're the one being assessed, such as a job interview you're the candidate in, or an exam. To prepare for those there's [interview practice](experimental.md).

## Avoid stealing focus

Settings > General > **Avoid stealing focus**, or the command palette. Clicking Omarchly then leaves the keyboard with the window you're in, so you can press a button here and keep typing in your call. It takes the keyboard only while you type in it: in the question box, the command palette or the model menu. Sending, Esc, or 8 seconds without typing with the mouse elsewhere gives it back; what you typed stays in the box.

It works detectable and undetectable. While it's on, the overlay is a layer surface, like Omarchy's bar, so it isn't in the window switcher even when it's detectable, and Ctrl+C doesn't copy text you selected in it (use **Copy**). Dashboard windows take the keyboard as usual.

## Detectable and undetectable

It follows your Omarchy theme, never takes focus unless you're typing, and has a **detectable / undetectable** switch: undetectable (the default), the overlay and the dashboard become private surfaces, like Omarchy's own bar and menus: they're not in the dock, the workspace indicators, the window switcher or a share picker's window list, window, tab and workspace shares leave them out completely, and meeting reminders don't name the meeting or Omarchly. Whole-screen shares, recordings and screenshots show what's behind them too, thanks to a small Hyprland plugin the installer builds (without it, stock Hyprland draws a black box there; then share a window, a tab or a workspace, or let Omarchly shrink to its bar or hide while a whole-screen share runs, in Settings > Privacy). Click-through (`omarchly clickthrough`) lets the mouse go to the window under the overlay, and `omarchly panic` hides everything at once. [PRIVACY.md](../PRIVACY.md) explains how it works and what Linux can't do. The process stays visible to `ps` and system monitors. Detectable, they're normal windows again. While undetectable, the pill says **Undetectable** and the pill and panel get a second, glowing accent lining inside their frame, so you can tell at a glance; hover the badge or the eye for what it covers ("Omarchly is undetectable for screen shares, recordings and screenshots…", or what's still visible if the capture plugin isn't loaded). Flip it with the eye button on the overlay (crossed out means undetectable), on the dashboard's home page, with `omarchly detectable`, or with a shortcut you choose. See [FEATURES.md](../FEATURES.md) for how each feature maps to Cluely's, and [TESTING.md](../TESTING.md) for a step-by-step test on Omarchy.

---

[← Back to the README](../README.md)
