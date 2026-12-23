# Changelog

All notable changes to ChimpChat are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/); versions follow
[Semantic Versioning](https://semver.org/).

## [1.0.0] - 2025-12-22

First stable release.

### Added

- Terminal UI (ratatui + crossterm) with streaming Markdown responses,
  syntax-highlighted code blocks, scrollback, and responsive resize.
- Provider system supporting OpenAI, Anthropic, Google Gemini, and arbitrary
  OpenAI-compatible endpoints (Groq, OpenRouter, vLLM, llama.cpp, etc.).
- Agent tools: file read/write/edit/delete/list/search, directory creation,
  and structured command execution with timeouts and output limits.
- Permission engine with operation classification (read/write/destructive/
  dangerous/privileged/network), path policy with traversal and symlink
  detection, and ask/auto/bypass approval modes.
- Slash-command framework with 37 registered commands including `/help`,
  `/modelnow`, `/reference`, `/auto`, `/bypass`, `/compact`, `/undo`, `/redo`,
  `/export`, and `/doctor`.
- Firecrawl v2 integration for web search and page scraping (optional).
- Persistent conversations with list/search/rename/export and auto-titles.
- OS credential-store integration (Keychain, Credential Manager, Secret
  Service) with consented fallback file.
- `.chimpconfig` TOML configuration with versioning, validation, and backup.
- CLI: `--model`, `--config`, `--ignorecfg`, `--no-color`, `--debug`,
  `--doctor`, `--print-config`, `--prompt`, plus `credentials`, `models`,
  `conversations`, and `export` subcommands.
- `chimpchat --doctor` diagnostics covering config, credentials, providers,
  Firecrawl, storage, and terminal compatibility.
- Automated test suite: config, permissions, tools, providers (mock servers),
  Firecrawl, commands, and conversations.

### Security

- No credentials in config files; resolution order env -> keyring.
- Destructive and privileged operations always require approval.
- Structured argv execution for simple commands; explicit-shell path only for
  compound commands.
- Atomic file writes; binary-file and size guards.

[1.0.0]: https://github.com/live-by-unix/chimpchat/releases/tag/v1.0.0
