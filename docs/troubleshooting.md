# Troubleshooting

## `chimpchat --doctor` reports FAIL

Run `chimpchat --doctor` first — it pinpoints the problem. Common causes:

- **No config / invalid config** — run `chimpchat --print-config > ~/.config/chimpchat/.chimpconfig` and edit, or use `/config`.
- **Credential store unavailable** — on headless Linux, install `gnome-keyring` or `kwallet`; or consent to the fallback file when prompted.
- **Provider unreachable** — check `base_url`, VPN/proxy, and that the endpoint supports the API kind you configured.
- **Model references unknown provider** — `[[models]].provider` must match a `[[providers]].name`.

## TUI won't start

- Must run in a real terminal (TTY). Over plain pipes use
  `chimpchat --prompt "..."`.
- Very small terminals get a minimal fallback layout; resize larger for the
  full UI.
- `--no-color` helps on limited terminals.

## "no credential found for provider"

The provider's `credential`/`env_vars` resolved to nothing. Either export the
env var, run `chimpchat credentials set NAME`, or fix the reference in
`.chimpconfig`.

## Streaming looks broken / hangs

- Some OpenAI-compatible endpoints lack SSE. Set `no_stream = true` on the
  provider.
- Check `timeout_secs`; raise it for slow local models.
- `--debug` writes detailed logs to `logs/chimpchat.log`.

## Tool calls fail with permission errors

- The path may be outside `permissions.workspace`/`extra_roots` — adjust
  config or `/reference` the right directory.
- `deny_paths` may match; check `[permissions]`.
- In `ask` mode, denying an approval produces a tool error, not a crash.

## Context window errors

- `/tokens` shows usage; `/compact` summarizes older messages.
- Reduce `max_content_chars` for Firecrawl or reference fewer/smaller files.

## Weird terminal state after exit

ChimpChat restores the terminal on exit, error, and panic. If the terminal is
still odd, run `reset` or `stty sane` in your shell, then `chimpchat --debug`
to capture what happened.

## Getting help

- `chimpchat --doctor`
- `/doctor` inside the TUI
- [GitHub issues](https://github.com/live-by-unix/chimpchat/issues)
