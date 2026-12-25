# Voice with Superwhisper

Superwhisper's Linux app types what you say into the focused text field, and Omarchy runs it through `omarchy-dictation`, its dictation launcher (choose Superwhisper as the dictation backend in the Omarchy menu; the choice is stored in `~/.config/omarchy/defaults/dictation`). `SUPER+ALT+V` focuses Omarchly's question box and starts dictation. Press it again to stop: Superwhisper types the text, and Omarchly sends the question once the text stops changing. Omarchy's own dictation keys (Alt+Space, Right Alt) also type into the box when it's focused.

Superwhisper isn't used for meeting listening. It's built for dictating into the focused app, and its CLI doesn't offer continuous transcription of another app's audio. Omarchly records the call itself through PipeWire and sends speech segments to Whisper. Sources: [Superwhisper CLI](https://superwhisper.com/cli), [CLI and MCP announcement](https://superwhisper.com/blog/cli-mcp), [Linux launch](https://alternativeto.net/news/2026/11/superwhisper-launches-on-linux-for-seamless-voice-input-across-major-distributions/), [file transcription docs](https://superwhisper.com/docs/get-started/transcribe-files).

---

[← Back to the README](../README.md)
