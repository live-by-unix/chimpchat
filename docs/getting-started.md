# Getting Started

## 1. Install

Grab a binary from the
[latest release](https://github.com/live-by-unix/chimpchat/releases/latest) or
build from source — see [INSTALLATION.md](../INSTALLATION.md).

## 2. Diagnose

```sh
chimpchat --doctor
```

Fix any FAIL lines before continuing.

## 3. Add a provider

Store a key:

```sh
chimpchat credentials set openai-main
# paste your key when prompted
```

Or export an env var your config references.

## 4. Configure a model

Create `.chimpconfig` in the config directory (see
[CONFIGURATION.md](../CONFIGURATION.md)):

```toml
version = 1
default_model = "gpt-4o"

[[providers]]
name = "openai"
kind = "openai"
env_vars = ["OPENAI_API_KEY"]

[[models]]
name = "gpt-4o"
provider = "openai"
model_id = "gpt-4o"
context_window = 128000
```

`chimpchat --print-config` prints a full annotated example.

## 5. Launch

```sh
chimpchat
```

Type a message, or `/help` for commands. Try:

```text
/reference add README.md
> summarize this file
```

## Next steps

- [Providers](providers.md) — OpenAI, Anthropic, Gemini, compatible endpoints
- [Slash commands](slash-commands.md) — the full command reference
- [Permissions](permissions.md) — how approvals and safety work
- [Firecrawl](firecrawl.md) — optional web research
