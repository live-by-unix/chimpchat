# Testing

ChimpChat's test suite runs entirely offline — no paid API credentials are
required.

## Layout

```
tests/
  config.rs        Config parse/serialize/validate/migrate, endpoint checks
  permissions.rs   Operation classification, path policy, approval modes
  tools.rs         File tools, command exec, timeouts, output limits, safety
  providers.rs     Mock-server tests for OpenAI-compat, Anthropic, Gemini SSE
  firecrawl.rs     Mock-server tests for Firecrawl v2 search/scrape
  commands.rs      Slash-command registry, dispatch, undo/redo, references
  conversations.rs Conversation persistence, export, titles
src/**/tests      Unit tests inside modules (paths, permissions, exec, ...)
```

## Running

```sh
cargo test                        # everything
cargo test --test tools           # one integration file
cargo test safety                 # filter by name
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
```

## What's covered

- **Config**: TOML round-trips, schema validation, unknown-provider model
  rejection, `--ignorecfg` ephemeral behavior, endpoint URL validation.
- **Permissions**: traversal blocked, symlink escape classified `Outside`,
  deny rules win, dangerous commands gated, `auto`/`bypass` mode semantics.
- **Tools**: write/read/edit round-trips, directory delete requires
  `recursive`, binary files refused, output truncation, command timeout kills
  the child, exit codes propagate.
- **Providers**: SSE streaming for all three API families, tool-call argument
  accumulation, usage extraction, error mapping (401→Auth, 429→RateLimited),
  non-streaming fallback, credential resolution failures.
- **Firecrawl**: v2 `/search` and `/scrape` request/response handling against
  wiremock servers, error surfacing, missing-key behavior.
- **Commands**: registry completeness (every advertised command exists),
  `/help` output, unknown-command suggestions, `/undo`+`/redo`, `/reference`
  file loading, `/bypass` double-confirm, `/auto` toggle.
- **Conversations**: save/load round-trip including tool-call blocks, list,
  delete, Markdown export, auto-titling.

## Safety tests

The `tests/tools.rs` and `tests/permissions.rs` suites run against temporary
directories only. They verify:

- `../` traversal cannot write outside the workspace.
- Symlink escapes are detected and classified outside roots.
- Recursive deletion requires explicit `recursive = true`.
- Dangerous commands are denied unless approved, and privileged commands are
  never auto-approved.
- Timeouts terminate child processes.
- Output is truncated at `max_output_chars`.
- Existing files aren't overwritten without approval.
- Binary content is never sent to text tools.

No test performs real disk formatting, partitioning, or system deletion —
those are covered by classification tests only.

## Live provider tests

Optional tests that hit real APIs are gated behind environment variables and
are not part of the default suite.

## TUI testing

The TUI is exercised manually and via `--doctor`; automated pseudo-terminal
tests are a planned addition. The event loop is structured so engine and UI
failures are isolated — a provider or tool error renders as a message, not a
crash.
