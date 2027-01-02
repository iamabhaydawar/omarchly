# Testing Omarchly on Omarchy

It runs on a real Omarchy desktop and the core logic is covered by automated tests. Some parts still need real-world testing, including Google sign-in and undetectable mode in an actual Google Meet or Teams share. This walk-through tests every feature. Note anything that misbehaves, along with the output of `omarchly doctor` and the terminal log.

## Automated tests

```sh
cargo test --locked --workspace                  # the logic
cargo test --locked --manifest-path offline-helper/Cargo.toml   # the optional offline helper
cargo build --release --locked -p omarchly
tests/e2e/run.py                                 # the real app, end to end
```

The end-to-end tests run the real app on a screen nobody sees, each with its own desktop, home folder, stand-in microphone and stand-in AI service, so they never touch your settings, keys or meetings. They need `sway`, `python-gobject` and `at-spi2-core`; `--keep DIR` keeps each test's logs, sessions and pictures. They check that:

- quitting, logging out, crashing and starting a new session don't lose what was said, even when the transcription service is failing
- with the offline fallback on, speech is still saved when the service is down, including the last words before quitting (a stand-in plays the helper)
- a full disk or a damaged keys file never destroys anything
- the assistant is told to leave gaps instead of making reasons up
- an account without credit is reported plainly
- live answers stay off until turned on, then come by themselves, one at a time
- notes are written when a session ends
- "Avoid stealing focus" and detectable switch the kind of window without losing the answer
- every dashboard page opens without errors

GitHub runs all of this on every push (`.github/workflows/tests.yml`).

## 0. Get the project onto Omarchy

Pick one:
- **GitHub:** `git clone https://github.com/iamabhaydawar/omarchly.git ~/omarchly`
- **Shared disk:** copy the folder to a USB stick or to the Windows partition, and copy it from there into your home folder on Omarchy (for example `~/omarchly`). Windows partitions show up in Omarchy's file manager.

The scripts must keep Unix line endings. `.gitattributes` takes care of that through git; if you copy files another way and `./install.sh` fails with `$'\r'` errors, run `sed -i 's/\r$//' install.sh uninstall.sh`.

## 1. Install and check

```sh
cd ~/omarchly
./install.sh
ant auth login          # Claude sign-in (or paste an API key in Settings later)
omarchly doctor
```

Expect `ok` for Hyprland, the rules, grim, parec, the config and Claude credentials. A missing transcription key is expected until step 4.

**To see logs**, run it in a terminal instead of in the background:
```sh
omarchly quit; RUST_BACKTRACE=1 omarchly show
```

## 2. The overlay

| Try | Expect |
|---|---|
| `SUPER+ALT+\` | the bar appears top-centre in your theme's colors, and focus stays in your current app |
| switch workspace | the bar follows (pinned) |
| click **Hide** on the pill above the panel | the panel folds away, the pill stays and says **Show**; Show brings the panel back (so does `SUPER+ALT+\` twice) |
| click the logo on the pill | the dashboard opens on Home |
| click the mic on the pill, talk, then click ■ | the session starts (the button turns into a red ■), then stops; the session is saved as usual |
| switch theme from the Omarchy menu | colors change within about 2 s; the accent frame, buttons and switches follow |
| `omarchy display text size` | the overlay's text grows or shrinks with the bar's (with `[ui] font_size = 0`) |
| a theme with rounded windows | the overlay's corners round to match |
| click search on the pill (or Ctrl+K), type "conc", Enter | the palette finds the Concise answer style and switches to it; focus returns to your app; Esc closes the palette without doing anything |
| in the palette, type a question and pick **Ask: …** | it's answered like any question |
| the same with undetectable mode on | the palette takes typing there too, and gives the keyboard back when it closes |
| `SUPER+ALT+\` again, or Esc while focused | it hides |
| `omarchly status` | JSON with `"running":true` |

## 3. Answers and the screen

| Try | Expect |
|---|---|
| open some code or an article, press `SUPER+ALT+A` | the bar collapses for a moment (screenshot), then an answer streams in with formatting |
| click **Copy** on a code block | the code is on the clipboard |
| `SUPER+ALT+Q`, type a question, Enter | the box closes, focus returns to your app, the answer streams |
| look above that answer, then click **Viewed screen** | a small picture of your screen, without Omarchly in it; the click makes it larger, another folds it away |
| 📷 off in the question box | a text-only answer (faster), with no picture |
| `SUPER+ALT+R`, drag a region | the answer is about that region; Esc during selection cancels |
| click **Reasoning**, then ask | the button highlights and answers take longer and go deeper |
| switch mode to **Coding** and ask about code | the answer style changes |
| **Stop** while streaming | it stops |

## 4. Listening

Paste a Groq key in Settings (⚙ → Keys → Groq → Save), or `export GROQ_API_KEY=...` before starting Omarchly.

| Try | Expect |
|---|---|
| `SUPER+ALT+M` | the status shows `● 00:03  mic ▃  call ▁`; the mic meter moves when you talk |
| speak a sentence and pause | a "You:" line appears after about 1-2 s |
| play a YouTube talk or join a test call | "Them:" lines appear; the call meter moves |
| without headphones | your mic hears the speakers, and Omarchly drops lines that repeat a recent "Them" line |
| drag the overlay by its logo, in detectable and in undetectable mode, also to a second monitor | it follows the mouse across the screens, shown in part on each, and stays on the one the mouse or most of it went to. Clicking the logo still opens the dashboard |
| drag the dashboard by an empty space, in both modes | the same; selecting text, sliders and scroll bars still work, and it opens in the middle again next time |
| **What should I say?** | first-person words to say next |
| **Follow-up questions** / **Recap** | quick lists from the conversation |
| type in the question box, press Ctrl+Enter | Assist runs (the typed text stays); Enter sends it as a question |
| pick **Concise** in the style menu, ask something | a much shorter answer; `omarchly personality default` puts it back |
| ask "what is the latest stable version of Apache Airflow?", then `omarchly websearch off` and ask again | on: "searching the web" shows, and the answer ends with the sites it used; off: an answer from what the model knows, with no sites |
| ask something with Settings > General > Humanize answers on, then `omarchly humanize off` and ask again | on: plain, spoken wording with no em dashes or "Great question!"; off: the answer as the model wrote it. Code is the same either way |
| Settings > Profile > ＋ Add style, name it, describe it, Save styles | it appears in the style menu and in `omarchly personality <name>` |
| click **Live** under the question box, then have the video ask a question | a "Live answer" appears by itself (at most every 10 s), without a screenshot; "Right?" alone doesn't start one |
| with Live on, answer a question yourself right away, in a sentence or two | no live answer for it, if you began before it did |
| ask for "the quadratic formula in LaTeX", "a Mermaid flowchart of a login" and "a Python hello world" | the formula and the diagram are drawn, the code is coloured; change the Omarchy theme and they change colour |
| talk for a minute, stop the session, open it in the dashboard | the notes are written by themselves; **Edit**, change a line, close the window and open it again: the change is there; Rewrite asks first |
| `SUPER+ALT+.` | meeting notes: summary, decisions, action items, follow-up message |
| `SUPER+ALT+M` again | listening stops and the session is saved; check `~/.local/share/omarchly/sessions/` |
| `SUPER+ALT+N` | new session; the old one is saved |
| during a session, click pause on the pill (or Ctrl+P in the overlay), talk, then click it again | the status says paused and nothing is transcribed; afterwards new lines carry on in the same session and the clock doesn't start over |
| click the transcript button (or Ctrl+T) after ten or more lines | every line with its time, scrolled to the end; new lines keep it at the end unless you scroll up; ✕ goes back to the last three and to the answer that was open |
| set Settings > General > Advanced > end idle sessions to 1 minute, start a session in silence | after a minute "Are you still there?" counts down from 1:00; **Keep going** cancels it; left alone, the session ends and is saved |
| ask three questions, then scroll up over the answer | the earlier questions and answers appear above it, without a jump; **↓ Latest** goes back, a new question shows only its answer, and it works while an answer is being written |
| Settings > Models & keys, change the fast or reasoning model | the effort rows take the new provider's name and levels at once; a model without the setting says so; fast mode shows only where it's sold |
| after the other side asked a few things, click **Questions** (after Recap) | only their questions, with times, the newest at the end; new ones join by themselves; click again or ✕ and the answer is back |
| close the answer with ✕, then scroll up over the panel | the answer is back |
| disconnect from the network, ask a question | the status says it's trying again (2 s, then 6 s), then an error with **Try again** and the question back in the box; reconnect and Try again answers it |
| press **Stop** while it says it's trying again | the status clears |

If "Them" stays silent, find the right monitor source with `pactl list short sources | grep monitor` and set `[audio] system_device` to it, or try `backend = "pw-record"`.

### Avoid stealing focus

Turn on Settings > General > **Avoid stealing focus**. Try it with the eye open and crossed out.

| Try | Expect |
|---|---|
| type in a browser or editor, click **Recap** on the overlay, keep typing | the recap appears and what you type still goes to the browser or editor |
| click the question box and type, then Enter | the text goes in the box; after Enter you type in the other window again |
| click the question box, type half a question, move the mouse away and wait 10 s | the keyboard is back with the other window; the half question is still in the box |
| `SUPER+ALT+Q`, `SUPER+ALT+V` and the palette | they take the keyboard as before, and give it back |
| ⋯ → click the model menu and type a model name | the search takes what you type; closing it gives the keyboard back |
| drag the overlay by its bar, also to another monitor | it moves, and the other window keeps the keyboard |

## 5. Voice with Superwhisper

Install Superwhisper for Linux and choose it as the dictation backend in the Omarchy menu (stored in `~/.config/omarchy/defaults/dictation`), so `omarchy-dictation start` runs it.

| Try | Expect |
|---|---|
| `SUPER+ALT+V` | the question box opens with focus; the status shows 🎙 dictating |
| say "what is the difference between TCP and UDP", then `SUPER+ALT+V` | Superwhisper types the text, and about 1.2 s after it stops changing the question sends itself |
| Alt+Space (Omarchy's dictation key) while the box is focused | the text appears; press Enter to send |

If nothing starts, run `omarchy-dictation start` in a terminal to check the backend, or set `[voice] start_command = "superwhisper start"` and `stop_command = "superwhisper stop"`.

## 6. Privacy

| Try | Expect |
|---|---|
| with the eye crossed out, look at the dock, the workspace indicators and `hyprctl clients` | no Omarchly entry anywhere; `hyprctl layers` lists `omarchly-private` |
| share a window, a tab, or a workspace (the share picker's Workspaces tab) in a browser call | Omarchly isn't in the share at all, no box |
| `omarchly doctor` | "capture plugin: loaded" |
| share your entire screen in a browser call (or record with OBS), with the overlay and the dashboard open | the share shows the desktop and windows behind them, with no box; on your screen they're still there |
| `grim /tmp/t.png` with the eye crossed out | the image shows what's behind Omarchly, no box |
| `hyprctl plugin unload ~/.local/lib/omarchly/omarchly-capture.so`, share your entire screen again | Hyprland's black box; `hyprctl reload` loads the plugin again |
| with the eye crossed out, wait for a meeting reminder | it says "Your next meeting starts in N min.", without the title or Omarchly's name, and isn't kept in the notification list |
| `omarchly detectable off`, look at the overlay | the pill shows **Undetectable**, the pill and panel get a glowing inner lining, and the notice and the eye's tooltip say "Omarchly is undetectable for screen shares, recordings and screenshots…" |
| click the crossed-out eye on the overlay bar (it turns into an open eye) | a notice says it's detectable; the badge and the lining go away; the overlay now shows in the share |
| press Omarchy's screenshot key with the eye crossed out, then open | crossed out: the image shows what's behind the overlay; open: the overlay is in the image |
| open the dashboard (SUPER+ALT+D) and take a screenshot with the eye crossed out, then open | crossed out: the dashboard isn't in the image either, even right after it opens; open: it's in the image |
| `omarchly detectable off`, `omarchly detectable on`, `omarchly detectable` | hidden, shown, toggled; the overlay button and the dashboard switch follow. A half-typed question, the answer and the model survive the switch; an open dashboard reopens on the same page |
| click the model menu and type `opus 5.5`, then `5.5 opus`, then `claude-opus-4-5` | each finds just that model |
| Settings > Privacy & data → During a whole-screen share → Hide until it ends; eye crossed out; share your entire screen | after a second and a half the overlay and the dashboard go away; stop sharing and they come back as they were. "Shrink to the bar" leaves only the bar; "Keep as it is" shows a notice once |
| take a screenshot with "Hide until it ends" set | nothing changes: a screenshot is over before the 1.5 s wait |
| `omarchly clickthrough on`, then click on the overlay | the click goes to the window underneath; Omarchly's keys still work; `omarchly clickthrough off` takes clicks again (also Settings > Privacy & data) |
| open the overlay and the dashboard, `omarchly panic` | both disappear at once; the eye stays as it was; the show key brings the overlay back |
| Settings > Keybinds → give "Detectable / undetectable", "Click-through" or "Panic" a key, press it | it does the same as the command |
| Settings > Privacy & data → Save sessions off | nothing new is written to the sessions folder |
| Keep sessions for → 7 days, restart Omarchly | older sessions are deleted, with a notice |

## 7. Models and your own keys

| Try | Expect |
|---|---|
| open the model menu (second row) | Claude models listed; typing filters the list. The provider row shows all eleven providers: ● with a count for connected ones, ○ for ones not set up, ! for local servers that aren't running; hovering says why |
| type `grok`, `deepseek`, `google` or `local` | a row for xAI, DeepSeek, Gemini, or Ollama and LM Studio, saying what's missing; Enter on it opens Settings > Models & keys |
| in the model menu press Tab, Down, Enter | Tab steps through every provider, Down moves the highlight, Enter switches to it; Escape closes without switching |
| ⚙ → Models & keys → paste a key for any provider → Save keys | a few seconds later that provider's models appear in the menu, and the status beside the key says "connected · N models" |
| with a Groq key saved for transcription | Groq's chat models are in the menu too (no speech or voice models) |
| pick one, ask a question | the answer header shows e.g. `OpenAI · <model>` |
| install Ollama, `ollama pull gemma3:4b`, `omarchly reload` | `Ollama · gemma3:4b` is in the menu; picking it answers locally, offline |
| pick a model marked *text only*, press Screen | a notice says it answers without the screen |
| open **⋯**, click **Smart**, pick a different model, click **Smart** again | each setting keeps its own model |
| `omarchly models` and `omarchly model anthropic:claude-sonnet-5-5` | the list prints; the slot switches |
| a wrong key | a clear error naming the provider, no crash |
| `omarchly doctor` | lists both chosen models and which provider keys were found |

## 8. Files

Make a test folder with a CSV of a few thousand rows, an .xlsx with two sheets, a PDF, a .docx, a .sql and a .py file.

| Try | Expect |
|---|---|
| drag the CSV onto the overlay | the border highlights while dragging; a chip appears (`📄 name`), the question box opens |
| with a Claude model, wait a few seconds | the chip turns into 🧮 (uploaded for code execution) |
| ask "what's the total of column X, by region?" | status shows *running code on your data…*, then an exact answer |
| hover the chip | rows × columns summary |
| 📎 → pick the xlsx, PDF and docx together | three more chips; ask something that needs two of them |
| switch mode to Coding, attach the .py and .sql, ask for a review | files stay attached across the mode change |
| switch to an Ollama model, ask about the PDF | it answers from the PDF's text (needs `poppler`) |
| Assist with nothing else going on | a brief on what the files contain |
| ✕ on a chip, or `omarchly detach` | the file(s) go away |
| ⋯ → ＋ (new session) | chips are cleared |
| attach a .pptx or a 60 MB file | a clear message, nothing attached |
| attach a text file or PDF of several hundred pages and ask about one detail deep inside it | the answer has the detail, and can name its page |
| `omarchly attach ~/test/data.csv` from a terminal | same as dropping it |

## 9. Offline transcription (optional)

- `[transcription] provider = "whisper-cpp"` with `whisper-server -m ggml-large-v3-turbo.bin --port 8080` running: offline transcription.
- `offline-helper/install.sh`, then Settings > Models & keys > **Transcribe offline when the service fails**. Start a session, turn off Wi-Fi and talk: a message says speech is being written down on this computer, and the lines keep coming. Turn Wi-Fi back on: within about a minute the online service is used again.
- Choose **tinyasr** under Transcription with Wi-Fi off from the start: lines appear within a second of each pause.

## 10. Dashboard

| Try | Expect |
|---|---|
| `SUPER+ALT+D` (or ⚙ on the overlay) | the dashboard opens centred, floating; the overlay stays where it is and stays pinned |
| close the dashboard with SUPER+W | it hides; `omarchly status` still answers |
| Start session on the home page | the overlay appears and starts listening; the button turns into ● Stop session |
| talk for a minute, Stop session | within a few seconds the session appears under Today with a title and a duration badge |
| open it → Notes → Write notes | notes stream in with the mode's template sections (by default Action Items, Summary, Background, Questions, Overview) |
| Follow-up email → **Send with Gmail** | Gmail opens in the browser with the subject and body filled in and no recipient; nothing is sent |
| Follow-up email → Open in mail app | your mail app opens with the subject and body filled in |
| Ask about this meeting: "what did they say about pricing?" | an answer from that session's transcript |
| open an older session → **Resume session** | the overlay shows its last lines and starts listening, the clock carries on, and new lines land in the same session |
| on Home, type "what did we agree on pricing?" and click **Ask** | an answer that names the sessions it came from, with buttons that open the ones it read in full |
| on Home, type part of the name of someone from a calendar meeting | they show under People; clicking them lists only the sessions with them, and the chip above goes back |
| Ctrl+K in the dashboard | the palette opens on the overlay |
| Rename, then search for the new title on the home page | it's found; searching a word from the transcript finds it too |
| Manage modes → Templates → Sales call → Add files (a PDF) → Set active | the overlay's mode menu shows it selected; Assist uses the PDF |
| Manage modes → Meeting | the notes template shows five cards: Action Items, Summary, Background, Questions, Overview, each with its instructions under the title |
| click into a card and write a longer instruction | the card grows to fit |
| **Remove template**, Save mode, then write notes for a session in that mode | the cards go away ("No template…"); the notes come without fixed sections |
| **Use the standard template**, Save mode | the five cards are back, and notes use them again |
| Settings > General → microphone → Test microphone, speak | the level bar moves; it stops by itself after 30 s |
| Theme → Light, then Dark, then Omarchy theme | the overlay and dashboard switch colours |
| Advanced → Hide everything off, then `SUPER+ALT+\` | the overlay shrinks to its bar; pressing it again brings everything back |
| Advanced → Open at login off, log out and in | Omarchly isn't running until you press a shortcut |
| Settings > Keybinds → Record next to "Open the dashboard", press SUPER+ALT+H | the field shows `SUPER + ALT + H`; SUPER+ALT+H opens the dashboard right away |
| Settings > Calendar → paste the Google "Secret address in iCal format" → Save and connect | "Connected. N meeting(s)…", and the home page lists them with Join buttons |
| Settings > Calendar → Sign in with Google before the setup | it says to do the one-time setup first and opens it; no browser |
| do setup steps 1–5 (each Open button goes to the right Google Cloud page), then Choose the JSON file… | "Client saved. Now click Sign in with Google." |
| Sign in with Google → pick your account → Advanced > Go to Omarchly → Continue | the browser tab says "Signed in"; the page says "Signed in as you@…", and meetings from all your ticked calendars appear (no holidays, no declined ones) |
| `omarchly doctor` | "calendar: signed in to Google as you@…" |
| Home, with a meeting coming up | the card shows when, the title, a brief (after a few seconds), Join meeting and "N other people"; Details opens the meeting page |
| the meeting page | the brief with Rewrite the brief; People in this call with initials, Organizer, Going/Maybe, email • domain; Previous meetings with earlier sessions (click to open) and calendar meetings; the invite at the bottom; "Start Omarchly for this meeting" within 15 minutes of the start |
| on the meeting page, click **Look them up** (someone with a full name and a work address) | after a few seconds their role, city and a line about their work, with links, or "nothing certain"; the brief is rewritten with it. Settings > Calendar > Look up who you're meeting does it for every next meeting |
| start a session within 10 minutes of a meeting, ask "who's on this call?" | a notice names the meeting; the answer lists the invitees; afterwards the session is titled after the meeting and shows under each person's Previous meetings |
| Settings > Calendar and Profile when signed in | "Account connected: you@…" with Disconnect (the setup is hidden); Profile > Connected accounts lists "Google • you@…" |
| Sign out | the account goes away, and Omarchly no longer appears at myaccount.google.com/permissions |
| create a test event 3 minutes from now with a Meet link, wait | a "Meeting soon" notification with **Start Omarchly**; clicking it opens the overlay and starts listening |
| Settings > General → Check for updates | "You're up to date", or the number of new changes on GitHub and Update now, which installs them in a terminal and restarts Omarchly |

## 11. Experimental: privacy controls

| Try | Expect |
|---|---|
| Settings > Privacy & data before turning anything on | no Meeting reminders or Application log rows; reminders work as before |
| Settings > Experimental → Privacy controls on | those rows appear in Privacy & data |
| Meeting reminders → Hide the meeting, with the eye open and a meeting 3 minutes away | the reminder doesn't name the meeting or Omarchly |
| Show the meeting, with the eye crossed out | the reminder names the meeting |
| No reminders | none comes |
| start and stop a session, then Log files → Open folder | today's file lists the events with times and no words from the conversation; `ls -l` shows `-rw-------` |
| save a wrong key for the current model and ask something | an `error` line, without the key |
| Keep logs for → 7 days, with `touch ~/.local/state/omarchly/logs/2026-01-01.log` first | that file is deleted; today's stays |
| `omarchly doctor` | an "application log" line with the folder and how long it's kept |
| turn Privacy controls off | the rows go away and nothing more is logged |

## 12. Experimental: interview practice

| Try | Expect |
|---|---|
| `omarchly dashboard practice` before turning it on | the Experimental page |
| Settings > Experimental → Interview practice on | **Interview practice** appears in the sidebar, and in the palette (Ctrl+K) |
| pick each of the six interviews and open Interviewer instructions | the text changes with each one; an edit stays with its interview; "Use the template's" puts it back |
| Load a file… for the résumé (a PDF) and paste a job description | the text appears in the boxes |
| go to Settings and back, then toggle the eye | what you filled in is still there |
| Coach, 3 questions, Start practicing | a question about your résumé or the job |
| type an answer, Ctrl+Enter | a score and feedback with What worked and What to improve; then **Next question** |
| Show a suggested answer (Behavioral, then Coding) | Situation, Task, Action, Result; then approach, code and complexity, each followed by Why this works |
| **Speak**, talk, **Stop recording** | your words appear in the answer box, ready to edit; Submit waits until they're all there |
| **Speak**, then go to another page or close the window | recording stops (check with `pactl list source-outputs`) |
| play a video while speaking | with headphones on, none of its sound is in the answer |
| finish the questions, **See your report** | a score per criterion, strengths, what to work on, exercises |
| Mock interview | only questions, with no feedback or suggested answers until the report |
| turn the network off, answer | the answer is kept, with **Try again** |
| ← Practice in the middle, then open it from Earlier interviews | it carries on at the same question |
| start a live session while practicing | practice closes with a notice (it's saved); starting practice during a session says to end the session first |
| practice again with the same interview type | "How you're doing" shows the change and what to work on |
| Settings > Privacy & data → Delete all… | the interviews are gone, and the résumé box is empty |

## 13. Tray icon and speech detection

| Try | Expect |
|---|---|
| `omarchly doctor` | "tray for the icon: the bar has one" |
| hover the bar's tray | Omarchly's icon, tinted like the others. If it's blank, restart the shell or log in again so it finds the new icon |
| click the icon | the dashboard opens |
| right-click it → Hide Omarchly, then open the menu again | the overlay hides, and the entry now says Show Omarchly |
| Start session, then open the menu again | Pause session and Stop session are there, and both work |
| Make detectable / Make undetectable | the eye on the overlay changes too, and the entry flips |
| Settings > General > Advanced → Icon in the bar's tray off, then on | the icon goes and comes back without a restart |
| restart the bar while Omarchly runs | the icon comes back |
| start a session and type, with a fan on, without talking | no lines appear |
| talk normally, then quietly | both are transcribed, first words included. If quiet speech is missed, raise `[audio] sensitivity` |
| turn **AI speech detection** off, start a new session | it still transcribes, using loudness |

## What to send back if something breaks

- the output of `omarchly doctor`
- the terminal log from `omarchly show` (step 1)
- `hyprctl clients | grep -A20 Omarchly` for window placement problems
