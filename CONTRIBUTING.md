# Contributing

Thanks for your interest in ChimpChat.

## Getting started

```sh
git clone https://github.com/live-by-unix/chimpchat
cd chimpchat
cargo build
```

Rust 1.85+ is required.

## Before submitting

All of these must pass:

```sh
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
```

CI runs the same checks on every pull request.

## Guidelines

- **No emojis** anywhere — code, comments, docs, UI, or commit messages.
- Match the existing module structure; keep provider-specific logic inside
  `src/providers/`, tool logic inside `src/tools/`, etc.
- New slash commands go through the centralized registry in
  `src/commands.rs` — never ad-hoc parsing in the TUI.
- New providers implement the `Provider` trait in `src/providers/mod.rs` and
  get a `build_provider` arm. Do not fork the engine.
- Any new operation that touches the filesystem or spawns processes must go
  through `PermissionEngine` classification.
- Credentials are never stored in config or logged. Use `credentials.rs`.
- Add tests for new behavior — see `TESTING.md`.
- Update docs when user-facing behavior changes.

## Reporting bugs

Use the issue templates. Include `chimpchat --version`, OS/arch, and
`chimpchat --doctor` output (it never prints secrets).

## Security issues

Do **not** open public issues for vulnerabilities — see
[SECURITY.md](SECURITY.md).
