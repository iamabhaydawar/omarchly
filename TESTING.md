# Testing Omarchly on Omarchy

The code was written and checked on Windows: the core logic is unit-tested, and the GTK app was type-checked for Linux. It hasn't run on a real Hyprland desktop yet. This walk-through tests every feature. Note anything that misbehaves, along with the output of `omarchly doctor` and the terminal log.

## 0. Get the project onto Omarchy

Pick one:
- **GitHub:** push this folder to a private repository from Windows, then `git clone` it on Omarchy.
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
| switch theme from the Omarchy menu | colors change within about 2 s; the accent frame, buttons and switches follow |
| `omarchy display text size` | the overlay's text grows or shrinks with the bar's (with `[ui] font_size = 0`) |
| a theme with rounded windows | the overlay's corners round to match |
| `SUPER+ALT+\` again, or Esc while focused | it hides |
| `omarchly status` | JSON with `"running":true` |

## 3. Answers and the screen

| Try | Expect |
|---|---|
| open some code or an article, press `SUPER+ALT+A` | the bar collapses for a moment (screenshot), then an answer streams in with formatting |
| click **Copy** on a code block | the code is on the clipboard |
| `SUPER+ALT+Q`, type a question, Enter | the box closes, focus returns to your app, the answer streams |
| 📷 off in the question box | a text-only answer (faster) |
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
| **Say** | first-person words to say next |
| ⋯ → **Follow-up questions** / **Recap** | quick lists from the conversation |
| Settings → Suggest answers by itself, then have the video ask a question | a "What to say" answer appears by itself (at most every 10 s) |
| `SUPER+ALT+.` | meeting notes: summary, decisions, action items, follow-up message |
| `SUPER+ALT+M` again | listening stops and the session is saved; check `~/.local/share/omarchly/sessions/` |
| `SUPER+ALT+N` | new session; the old one is saved |

If "Them" stays silent, find the right monitor source with `pactl list short sources | grep monitor` and set `[audio] system_device` to it, or try `backend = "pw-record"`.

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
| share your screen in a browser call (or record with OBS) | the overlay is a black rectangle in the shared image |
| Settings → Hide from screen sharing off → Save | it becomes visible in the share |
| Settings → Save sessions off | nothing new is written to the sessions folder |

## 7. Models and your own keys

| Try | Expect |
|---|---|
| open the model menu (second row) | Claude models listed; typing filters the list |
| ⚙ → paste an OpenAI, Gemini or OpenRouter key → Save | a few seconds later that provider's models appear in the menu |
| pick one, ask a question | the answer header shows e.g. `OpenAI · <model>` |
| install Ollama, `ollama pull gemma3:4b`, `omarchly reload` | `Ollama · gemma3:4b` is in the menu; picking it answers locally, offline |
| pick a model marked *text only*, press Screen | a notice says it answers without the screen |
| click **Reasoning**, pick a different model, click **Fast** | each slot keeps its own model |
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
| ⋯ → New session | chips are cleared |
| attach a .pptx or a 60 MB file | a clear message, nothing attached |
| `omarchly attach ~/test/data.csv` from a terminal | same as dropping it |

## 9. Offline transcription (optional)

- `[transcription] provider = "whisper-cpp"` with `whisper-server -m ggml-large-v3-turbo.bin --port 8080` running: offline transcription.

## What to send back if something breaks

- the output of `omarchly doctor`
- the terminal log from `omarchly show` (step 1)
- `hyprctl clients | grep -A20 Omarchly` for window placement problems
