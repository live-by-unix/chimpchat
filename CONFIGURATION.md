# Configuration

ChimpChat stores configuration in `.chimpconfig` (TOML) inside a
platform-appropriate directory:

| Platform | Location |
|---|---|
| Linux | `$XDG_CONFIG_HOME/chimpchat/` or `~/.config/chimpchat/` |
| macOS | `~/Library/Application Support/chimpchat/` |
| Windows | `%APPDATA%\chimpchat\` |

The directory also contains `conversations/`, `logs/`, `cache/`, `exports/`,
and `references/`.

Use `--config PATH` to point at a different file, or `--ignorecfg` to bypass
configuration entirely.

## Top-level schema

```toml
version = 1               # config schema version
default_model = "gpt-4o" # display name of the default model
approval_mode = "ask"    # "ask" | "auto" | "bypass"
```

`approval_mode` is a top-level key, not a table. Run
`chimpchat --print-config` for a complete annotated example.

## Providers

```toml
[[providers]]
name = "openai"                  # referenced by models
kind = "openai"                  # openai | openai-compatible | gemini | anthropic
base_url = "https://api.openai.com/v1"   # optional; defaults per kind
credential = "openai-main"       # credential reference (see below)
env_vars = ["OPENAI_API_KEY"]    # env vars tried before the keyring entry
headers = [["X-Custom", "value"]]        # optional custom headers
timeout_secs = 120               # request timeout
no_stream = false                # force non-streaming for endpoints that lack SSE
```

Provider `kind` values:

- `openai` — OpenAI chat-completions API.
- `openai-compatible` — any endpoint implementing the OpenAI chat-completions
  schema (Groq, OpenRouter, Together, vLLM, llama.cpp, LM Studio, ...).
- `gemini` — Google Gemini `generateContent` API.
- `anthropic` — Anthropic Messages API.

### Credential references

`credential` and `env_vars` resolution order:

1. `env:VAR_NAME` — read that environment variable directly.
2. Each name in `env_vars` — first non-empty value wins.
3. `credential` as a bare string — looked up in the OS credential store
   (Keychain / Credential Manager / Secret Service) under the service name
   `chimpchat`.

Store keys with:

```sh
chimpchat credentials set openai-main
# or set an env var listed in env_vars, e.g.:
export OPENAI_API_KEY=sk-...
```

Credentials are **never** stored in `.chimpconfig` and are never printed by
`--doctor` or diagnostics.

### Custom endpoints

Any `openai-compatible` provider can point at any base URL, e.g. a local
llama.cpp server:

```toml
[[providers]]
name = "local"
kind = "openai-compatible"
base_url = "http://localhost:8080/v1"
env_vars = ["LOCAL_LLM_KEY"]       # dummy value is fine for unauthenticated servers
no_stream = true                   # if the server lacks SSE
```

Capability differences (tool calling, streaming, usage reporting) are handled
gracefully — features an endpoint lacks degrade instead of failing hard.

## Models

```toml
[[models]]
name = "gpt-4o"                    # display name used by /modelnow and --model
provider = "openai"               # must match a [[providers]] name
model_id = "gpt-4o"               # the actual API model identifier
context_window = 128000           # used for compaction/context accounting
price_input_per_mtok = 2.50       # optional, USD per million tokens
price_output_per_mtok = 10.00

[models.capabilities]
tools = true
vision = true
streaming = true
```

`/modelnow NAME` switches models without restarting. `--model NAME` selects a
model at launch.

## Firecrawl

```toml
[firecrawl]
api_key_credential = "env:FIRECRAWL_API_KEY"
base_url = "https://api.firecrawl.dev"   # optional override
search_limit = 5
max_content_chars = 20000
```

Uses the Firecrawl **v2** API (`POST /v2/search`, `POST /v2/scrape`). Optional;
if unconfigured or failing, everything else keeps working.

## Permissions

```toml
[permissions]
workspace = "/path/to/your/project"   # default writable root
extra_roots = ["/srv/data"]           # additional allowed roots
deny_paths = ["./secrets"]            # never touched, even if inside a root
deny_commands = ["rm -rf /"]          # always blocked
allow_commands = ["cargo", "git status", "ls"]  # pre-approved safe commands
auto_approve_writes = false           # auto-approve file writes inside roots

approval_mode = "ask"   # ask | auto | bypass
```

`approval_mode` controls prompting:

- `ask` — prompt for anything not provably safe (default).
- `auto` — auto-approve permitted operations; dangerous/destructive still ask.
- `bypass` — minimal prompts; filesystem boundaries, deny rules, and
  destructive-operation protections remain enforced. Enable only via
  `/bypass` double-confirm.

`/auto` toggles `auto` mode at runtime; `/bypass` toggles `bypass` mode with a
double confirmation.

## TUI

```toml
[tui]
theme = "claude"        # claude (default) | dark | light
```

## Tools

```toml
[tools]
max_output_chars = 30000        # command output truncation limit
command_timeout_secs = 120      # per-command timeout
max_file_bytes = 524288         # max file size the agent will read/write
```

## Context management

`auto_compact_threshold` is reserved for automatic compaction tuning.
`/compact` performs manual compaction: it asks the model to summarize all but
the last few messages and replaces the older history with that summary plus
the recent tail, preserving key facts, file paths, and pending tasks.

## Logging

```toml
[logging]
level = "info"           # error | warn | info | debug | trace
file = true              # write logs/chimpchat.log
```

`chimpchat --debug` enables debug logging regardless.

## Migration and validation

- Config files carry `version = 1`. Unknown/newer versions produce a clear
  error rather than silent mis-parsing.
- Before migrating or repairing a config, ChimpChat writes a timestamped
  backup next to the file.
- `chimpchat --doctor` reports config validity, schema version, and storage
  health.
