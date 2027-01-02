# Models and your own keys

The second row of the overlay picks the model:

- **Smart** switches between two models you choose: a quick one for live help and, when Smart is on, a deeper one for hard questions (`omarchly reasoning`). Pick each model in **⋯** with Smart off or on. Each has its own effort (below).
- **Answer styles** (personalities) set how answers sound in any mode: Default, Concise, Detailed, Friendly, Professional, Technical or Confident, from the menu next to Smart or `omarchly personality concise`. Add your own in Settings > Profile > Answer styles; they're kept in `~/.config/omarchly/personalities.toml`.
- **Web search** (on by default) lets every model look things up while it answers. The model decides when it needs to, Omarchly runs the search and asks again with what it found, and the answer ends with the sites used. It works for Assist, What should I say? and questions, with any model that can use tools; one that can't just answers from what it knows. The switch is on Home and in Settings > General, or `omarchly websearch off`. A search server of your own can go in `[assistant] web_search_url`. What is sent is in [PRIVACY.md](../PRIVACY.md).
- **Humanize** makes every model's answers sound like a person talking, on top of any answer style. The model is asked for plain, spoken wording, and what it still gets wrong is tidied on your computer as the answer streams: em dashes, "Great question!", "It's important to note that", "utilize". Code, links and quoted words stay exact. The model is also told not to make anything up to sound natural: a line that needs a detail it doesn't have gets a gap like [main reason] for you to fill. It adds no extra request, and the tidying holds back only a few characters at a time. It covers answers, meeting notes, briefs and follow-up emails, but not session titles or interview practice. On by default; turn it off in Settings > General, from the palette, or with `omarchly humanize off`. It's about how answers read: it makes no promise about AI detectors.
- **The model menu** sets the model for the current slot. Click it and type: the search ignores case, punctuation and word order and matches names, model ids, providers and their other names (`grok`, `google`, `gpt`, `local`), so `opus 5.5`, `claude-opus-5-5` and `5.5 opus` all find Claude Opus 5.5. The provider row lists every provider, set up or not: ● connected (with its model count), ○ not set up, ! not reachable; hover for why. Tab steps through it, Up and Down move, Enter picks, Escape keeps the current model. A provider that isn't set up shows as a row of its own; picking it opens Settings > Models & keys. Switching keeps the conversation. Each provider's models are listed live from its own API once its key is saved, and Ollama and LM Studio list whatever they're serving right now; nothing is a fixed catalog except Claude's. Models marked *text only* can't see screenshots or images; Omarchly answers without them.
- **Effort and fast mode** (Settings > Models & keys) follow the models you chose: the rows carry their provider's name ("OpenAI effort: quick answers", "Groq effort: reasoning") and offer only the levels that model takes. *Automatic* leaves it to the model, and is where every provider but Claude starts. A model with nothing to adjust says so. Each provider keeps its own settings, so going back to one brings them back. Fast mode shows for Claude, OpenAI, Grok, Gemini and OpenRouter, where they sell a faster service at a higher price. If a service refuses a level or its fast mode, Omarchly asks again with one it takes, or without. LM Studio has its own switch for thinking.
- From a terminal: `omarchly models` lists the menu, `omarchly model ollama:llama3.2` picks one.
- **Ollama on a laptop:** models that can think first answer straight away while Smart is off, and think while it's on (effort *on* or *off* changes that; thinking can take a minute on a laptop). Ollama gives small graphics cards a 4,096-token window, which a question with a screenshot can overflow. Make a roomier copy with a file holding `FROM qwen3.5:4b` and `PARAMETER num_ctx 8192`, then `ollama create qwen3.5:4b-8k -f <file>`.

Keys stay on your machine in `~/.config/omarchly/secrets.toml` (mode 600) and go only to the provider they belong to. Claude can also use your `ant auth login` sign-in. The other cloud providers don't offer a sign-in for apps like this, so those need an API key. Groq's key does both chat and transcription.

| Provider | Reference | Key |
|---|---|---|
| Claude | `anthropic:claude-opus-5-5` | `ant auth login`, Settings, or `ANTHROPIC_API_KEY` |
| OpenAI | `openai:<model>` | Settings or `OPENAI_API_KEY` |
| Gemini | `gemini:<model>` | Settings or `GEMINI_API_KEY` |
| xAI (Grok) | `xai:<model>` | Settings or `XAI_API_KEY` |
| DeepSeek | `deepseek:<model>` | Settings or `DEEPSEEK_API_KEY` |
| Mistral | `mistral:<model>` | Settings or `MISTRAL_API_KEY` |
| OpenRouter | `openrouter:<vendor/model>` | Settings or `OPENROUTER_API_KEY` |
| Groq | `groq:<model>` | Settings or `GROQ_API_KEY` |
| Ollama | `ollama:<model>` | none (`[providers] ollama_url`) |
| LM Studio | `lmstudio:<model>` | none (`[providers] lmstudio_url`) |
| Any OpenAI-style server | `custom:<model>` | Settings → Custom server, URL in Settings |

You can also name models yourself with `[[models]]` in config.toml (for example a GPU box on your network); they come first in the menu.

---

[← Back to the README](../README.md)
