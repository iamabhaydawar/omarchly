# Install and sign in

```sh
git clone https://github.com/iamabhaydawar/omarchly.git ~/omarchly
cd ~/omarchly
./install.sh
```

The installer:
- installs missing packages (`gtk4 gtk4-layer-shell pkgconf base-devel openssl grim slurp libpulse xdg-utils poppler libnotify git`, and `rust` if there's no `cargo`; building needs Rust 1.95 or later);
- builds a release binary into `~/.local/bin/omarchly` and adds a desktop entry;
- copies [omarchy/omarchly.lua](../omarchy/omarchly.lua) to `~/.config/hypr/`, loads it from `hyprland.lua` and reloads Hyprland;
- remembers the checkout's path so the dashboard can update Omarchly;
- starts Omarchly hidden and runs `omarchly doctor`.

To update, use Settings > General > Check for updates in the dashboard, or run `git pull && ./install.sh` in this folder.

`./uninstall.sh` removes it again (`--purge` also deletes settings and sessions).

## Sign in

- **Claude:** run `ant auth login` (the Claude CLI, see the [quickstart](https://platform.claude.com/docs/en/cli-sdks-libraries/cli/quickstart)) and Omarchly uses that sign-in. Or paste an API key in the dashboard (Settings > Models & keys), or set `ANTHROPIC_API_KEY`.
- **Other models:** paste an OpenAI, Gemini, xAI, DeepSeek, Mistral, OpenRouter or Groq key in Settings (or set `OPENAI_API_KEY`, `GEMINI_API_KEY`, `XAI_API_KEY`, `DEEPSEEK_API_KEY`, `MISTRAL_API_KEY`, `OPENROUTER_API_KEY`, `GROQ_API_KEY`). Ollama and LM Studio need no key: start them and their models show up. See [Models and your own keys](models.md).
- **Transcription** (for listening): a [Groq](https://console.groq.com) key is the default: free tier, fast `whisper-large-v3-turbo`. Paste it in Settings or set `GROQ_API_KEY`. OpenAI, any OpenAI-compatible server, or a local [whisper.cpp server](https://github.com/ggml-org/whisper.cpp/tree/master/examples/server) (fully offline) work too. To keep going without internet, or past Groq's free limit, add the [offline helper](offline.md).

---

[← Back to the README](../README.md)
