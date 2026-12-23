# Architecture

ChimpChat is a single Rust crate (`chimpchat`) producing a library and a
`chimpchat` binary.

```
src/
  main.rs            Binary entry: CLI parsing, config load, subcommand dispatch, TUI launch
  lib.rs             Library root; public module exports
  cli.rs             Clap definitions: flags, subcommands
  config.rs          .chimpconfig schema, load/save, validation, migration
  credentials.rs     Credential resolution: env vars, OS keyring, consented fallback file
  errors.rs          ChimpError taxonomy (thiserror)
  paths.rs           PathPolicy / PathClass: workspace roots, traversal & symlink checks
  permissions.rs     PermissionEngine: operation classes, command risk, verdicts
  providers/
    mod.rs           Provider trait, ChatRequest/Message types, registry, SSE helpers
    openai_compat.rs OpenAI chat-completions streaming (also covers Groq/OpenRouter/vLLM)
    anthropic.rs     Anthropic Messages API streaming (SSE events)
    gemini.rs        Gemini generateContent streaming
  tools/
    mod.rs           ToolContext, dispatch, approval bridge, output limits
    files.rs         read/write/edit/delete/list/search file tools
    exec.rs          structured command execution (argv, no shell), timeouts, limits
  firecrawl.rs       Firecrawl v2 client (search, scrape) + web tools
  engine.rs          Agent loop: model <-> tool calls, approval requests, events
  commands.rs        Slash-command registry and handlers
  conversations.rs   Conversation persistence (JSON per conversation), export
  markdown.rs        Markdown -> styled terminal lines, syntect highlighting
  doctor.rs          --doctor diagnostics (PASS/WARN/FAIL)
  tui/
    mod.rs           Terminal setup/teardown, event loop
    app.rs           App state: entries, input, approvals, completion
    ui.rs            Ratatui rendering
```

## Request flow

1. `main.rs` parses CLI args, loads config (or ephemeral defaults under
   `--ignorecfg`), resolves the active model.
2. `tui::run` enters the alternate screen and drives `App`.
3. User input goes through `commands::dispatch`; `/`-prefixed input hits the
   slash-command registry, everything else is sent to `engine::run_turn`.
4. `engine` builds a `ChatRequest` (system prompt, history, tool specs,
   referenced-file context) and calls `provider.chat_stream`.
5. Streamed `ChatEvent`s (text deltas, tool calls, usage) are forwarded to
   the TUI via a channel and appended to the conversation.
6. Tool calls are dispatched through `tools::dispatch`, which consults
   `PermissionEngine`; restricted operations go through the approval bridge
   (a oneshot channel to the TUI's approval modal) before executing.
7. Results are fed back as tool-result messages; the loop continues until
   the model stops calling tools or limits are hit.

## Provider abstraction

`providers::Provider` is a trait (`chat_stream` returning a stream of
`ChatEvent`). `providers::build_provider` maps `(ProviderConfig,
ModelConfig)` to a concrete implementation:

- `openai` / `openai-compatible` → `OpenAiCompatProvider`
- `anthropic` → `AnthropicProvider`
- `gemini` → `GeminiProvider`

All three share the same `ChatRequest`/`ChatEvent`/`Message` model, so the
engine and TUI are provider-agnostic. Adding a provider means implementing the
trait and a `build_provider` arm.

## Safety architecture

- `PathPolicy` canonicalizes paths (resolving `..` and symlinks via
  `canonicalize_lenient`) and classifies them `Allowed` / `Outside` /
  `Denied` relative to configured roots.
- `PermissionEngine` maps `(PathClass, operation)` to `OperationClass`:
  `Read`, `Write`, `Destructive`, `Privileged`, `Network`.
- `ApprovalMode` (`ask`/`auto`/`bypass`) decides which classes prompt.
  Destructive and privileged operations prompt in every mode.
- `tools::exec` never invokes a shell implicitly; commands are parsed into
  argv and spawned directly. A shell is used only when the model explicitly
  requests `shell` execution, and even then through a fixed shell binary.
- Dangerous-command patterns (`rm -rf`, `mkfs`, `dd`, fork bombs, privilege
  escalation) are classified `Dangerous`/`Privileged` and always gated.

## Concurrency

- Tokio drives all I/O: HTTP (reqwest), SSE parsing, subprocesses.
- The TUI event loop polls crossterm events plus an mpsc channel of engine
  events; approvals are a oneshot-channel round trip between engine and UI.
- Conversation state is behind a `Mutex` inside the engine; the TUI holds the
  only writer.

## Storage layout

```
<config_dir>/
  .chimpconfig          TOML configuration (versioned)
  conversations/*.json  one file per conversation
  logs/chimpchat.log    when [logging] file = true
  cache/                reserved
  exports/              /export output when not stdout
  credentials           consented fallback store (0600), only if keyring absent
```
