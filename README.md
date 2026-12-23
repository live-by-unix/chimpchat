# ChimpChat

**Your terminal. Your models. Your agent.**

ChimpChat is a cross-platform AI agent and chat application that runs entirely
in your terminal. Chat with multiple AI providers, research the web, create
and edit files, and execute commands through a secure, extensible Rust TUI.

[Website](https://live-by-unix.github.io/chimpchat/) ·
[Documentation](docs/) ·
[Releases](https://github.com/live-by-unix/chimpchat/releases) ·
[Report an issue](https://github.com/live-by-unix/chimpchat/issues)

## Features

- **Multi-provider** — OpenAI, Anthropic Claude, Google Gemini, and any
  OpenAI-compatible endpoint (Groq, OpenRouter, vLLM, llama.cpp, self-hosted).
- **Streaming responses** with Markdown rendering and syntax-highlighted code
  blocks.
- **Agentic tools** — read, create, edit, and delete files; list and search
  directories; execute terminal commands with timeouts and output limits.
- **Real permission system** — operations are classified (read-only, write,
  destructive, privileged, network) and dangerous actions require explicit
  approval. `/auto` and `/bypass` modes with documented safety boundaries.
- **Web research** via the [Firecrawl](https://docs.firecrawl.dev/) v2 API —
  optional, never required.
- **Persistent conversations** — history, search, rename, export to Markdown.
- **Slash commands** — `/help`, `/modelnow`, `/reference`, `/compact`,
  `/doctor`, and more.
- **Secure credentials** — API keys stored in the OS credential store
  (Keychain, Credential Manager, Secret Service), never in plaintext config.
- **Diagnostics** — `chimpchat --doctor` checks config, credentials,
  connectivity, and storage.

## Installation

### Prebuilt binaries

Download the archive for your platform from the
[latest release](https://github.com/live-by-unix/chimpchat/releases/latest):

| Platform | Asset |
|---|---|
| Linux x86_64 | `chimpchat-v*-x86_64-unknown-linux-gnu.tar.gz` |
| Linux ARM64 | `chimpchat-v*-aarch64-unknown-linux-gnu.tar.gz` |
| macOS Intel | `chimpchat-v*-x86_64-apple-darwin.tar.gz` |
| macOS Apple Silicon | `chimpchat-v*-aarch64-apple-darwin.tar.gz` |
| Windows x86_64 | `chimpchat-v*-x86_64-pc-windows-msvc.zip` |
| Windows ARM64 | `chimpchat-v*-aarch64-pc-windows-msvc.zip` |

Verify the SHA-256 checksum, extract, and place `chimpchat` on your `PATH`.
See [INSTALLATION.md](INSTALLATION.md) for details.

### From source

```sh
cargo install --git https://github.com/live-by-unix/chimpchat chimpchat
```

or clone and build:

```sh
git clone https://github.com/live-by-unix/chimpchat
cd chimpchat
cargo build --release
./target/release/chimpchat
```

Rust 1.85 or newer is required.

## Quick start

```sh
chimpchat --doctor      # verify your setup
chimpchat               # launch the TUI
```

On first run, ChimpChat creates a configuration directory for your platform
(`~/.config/chimpchat/` on Linux, `~/Library/Application Support/chimpchat/`
on macOS, `%APPDATA%/chimpchat/` on Windows) containing `.chimpconfig`,
`conversations/`, `logs/`, and `cache/`.

### Configure a provider

Store an API key in the OS credential store:

```sh
chimpchat credentials set OPENAI_API_KEY
```

Then create or edit `.chimpchat` — see
[CONFIGURATION.md](CONFIGURATION.md) for the full schema — or use `/config`
inside the TUI.

Example minimal `.chimpconfig`:

```toml
version = 1
default_model = "gpt-4o"

[[providers]]
name = "openai"
kind = "openai"
credential = "env:OPENAI_API_KEY"

[[models]]
name = "gpt-4o"
provider = "openai"
model_id = "gpt-4o"
context_window = 128000
```

For OpenAI-compatible services (Groq, OpenRouter, local servers):

```toml
[[providers]]
name = "groq"
kind = "openai-compatible"
base_url = "https://api.groq.com/openai/v1"
credential = "env:GROQ_API_KEY"

[[models]]
name = "llama-3.3-70b"
provider = "groq"
model_id = "llama-3.3-70b-versatile"
```

## CLI

```
chimpchat                      Launch the TUI
chimpchat --model NAME         Start with a specific model
chimpchat --config PATH        Use a custom config file
chimpchat --ignorecfg          Ignore .chimpconfig entirely
chimpchat --prompt "..."       One-shot prompt, print and exit
chimpchat --doctor             Run diagnostics
chimpchat --print-config       Print a sample configuration
chimpchat --debug              Enable diagnostic logging
chimpchat --no-color           Disable color output
chimpchat credentials ...      Manage stored credentials
chimpchat models               List configured providers/models
chimpchat conversations        List saved conversations
chimpchat export ID            Export a conversation to Markdown
```

## Slash commands

Type `/help` inside the TUI for the authoritative list. Highlights:

| Command | Purpose |
|---|---|
| `/help` | List all registered commands |
| `/modelnow NAME` | Switch the active model |
| `/modelconfig` | Open the interactive model picker |
| `/reference add PATH` | Attach a file or directory to the conversation |
| `/auto` | Auto-approve permitted operations (never privileged/destructive) |
| `/bypass` | Reduce approval prompts (double-confirm; protections remain) |
| `/compact` | Summarize earlier context to free tokens |
| `/undo`, `/redo` | Revert/reapply the last exchange |
| `/export` | Export the conversation |
| `/doctor` | Run diagnostics from inside the TUI |
| `/quit` | Exit |

Full reference: [docs/slash-commands.md](docs/slash-commands.md).

## Security

ChimpChat is built around explicit permission boundaries:

- Every tool operation is classified: read-only, write, destructive, or
  privileged.
- Filesystem access is confined to allowed roots; path traversal and symlink
  escapes are detected.
- Destructive operations (recursive delete, writes outside the workspace,
  privileged commands) always require approval — even in `/bypass` mode.
- `sudo` and privilege-escalation commands are never auto-approved.
- Commands run via structured argv execution, not uncontrolled shell
  interpolation; timeouts and output limits are enforced.
- Credentials live in the OS credential store, not in `.chimpconfig`.

Read [SECURITY_MODEL.md](SECURITY_MODEL.md) for the full model and
[SECURITY.md](SECURITY.md) for reporting vulnerabilities.

## Firecrawl (optional)

Web research uses the Firecrawl **v2** API. Configure it in `.chimpconfig`:

```toml
[firecrawl]
api_key_credential = "env:FIRECRAWL_API_KEY"
search_limit = 5
```

Without Firecrawl, chat, file tools, and terminal tools work normally.

## Documentation

- [INSTALLATION.md](INSTALLATION.md) — install and verify
- [CONFIGURATION.md](CONFIGURATION.md) — `.chimpconfig` reference
- [ARCHITECTURE.md](ARCHITECTURE.md) — codebase layout
- [SECURITY_MODEL.md](SECURITY_MODEL.md) — permission and safety design
- [TESTING.md](TESTING.md) — test suite and safety tests
- [CHANGELOG.md](CHANGELOG.md) — release history
- [docs/](docs/) — detailed guides (providers, commands, troubleshooting, ...)

## Development

```sh
cargo build            # debug build
cargo test             # full test suite
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

BSD 3-Clause — see [LICENSE](LICENSE).
