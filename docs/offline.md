# Offline transcription

Speech normally goes to the online service you picked. The optional offline helper turns it into text on your computer instead, with [tinyasr](https://github.com/dkaraush/tinyasr). Use it:

- **When the service fails.** No internet, or a used-up limit: after two more tries, speech is written down on this computer, and Omarchly tells you. It asks the service again after a minute, or after as long as the service asked for. Groq's free plan allows 100 transcription requests a day (10 a minute, December 2026), and each stretch of speech is one, so a long meeting can use them up.
- **All the time.** Speech never leaves your computer.

## Install

```bash
offline-helper/install.sh
```

It downloads 35 MB, builds the helper and installs it for you alone, in `~/.local/lib/omarchly` and `~/.local/share/omarchly/offline`. `./install.sh` never does this. Take it away with `offline-helper/install.sh --remove`.

Then open **Settings > Models & keys** and turn on **Transcribe offline when the service fails**, or choose **tinyasr** under Transcription. In `config.toml`:

```toml
[transcription]
offline_fallback = true    # or provider = "tinyasr"
```

Omarchly starts the helper when it's first needed, and it ends when Omarchly does. `omarchly doctor` says whether it's found.

## How good it is

Measured on an AMD Ryzen 7 6800H with public recordings: read-aloud books (LibriSpeech) and people talking in meetings, each on a headset (AMI).

The same 30 clips, 458 words:

| | tinyasr, on this computer | Groq `whisper-large-v3-turbo` |
|---|---|---|
| Words wrong, books (10 clips) | 4.5% | 3.4% |
| Words wrong, meetings (20 clips) | 12.1% | 10.4% |
| Words wrong, all | 9.2% | 7.6% |
| Time per clip, typical | 0.16 s | 0.33 s |
| Time per clip, longest | 0.54 s | 0.83 s |

With 30 clips the difference between the two is only a rough guide. On a larger set tinyasr alone got 7.7% of words wrong in 50 book clips and 16.4% in 80 meeting clips. "Um", "uh" and the like don't count; a number written in digits does, for both.

It uses about 100 MB of memory while it runs and half a second to start. It wrote nothing for silence, noise or a steady tone.

## Limits

- **English, Russian and Ukrainian.** With the transcription language on automatic it takes everything as English, so other languages come out as nonsense. If the language is set to one it doesn't have, it says so and that speech is missing from the transcript.
- Names and unusual words suffer most, and some mistakes read naturally ("half past six" became "1:30"). Check anything that matters.
- The vocabulary hint isn't used.
- Not measured: strong accents, noisy rooms, and call audio squeezed by a bad connection.

## Licence

tinyasr and its models are GPL-3.0, and Omarchly is MIT. So the helper is a separate program under the [GPL-3.0](../offline-helper/LICENSE), with its source in [`offline-helper/`](../offline-helper). Omarchly contains none of it and only talks to it over localhost. If you pass the built helper or its models on, the GPL's terms apply to them.

---

[← Back to the README](../README.md)
