# Security Model

ChimpChat is an agentic tool: the model can read files, write files, and run
commands. The security model exists to make that safe by default.

## Trust boundaries

- **Untrusted input**: model output, tool arguments, referenced file
  contents, web content from Firecrawl, and slash-command arguments are all
  treated as untrusted.
- **Trusted boundary**: the configured workspace roots, the OS credential
  store, and the user's explicit approvals.

## Operation classification

Every tool operation is classified before execution:

| Class | Examples | Default handling |
|---|---|---|
| Read | `read_file`, `list_dir`, `search_files` inside roots | Allowed silently |
| Write | `write_file`, `edit_file`, `mkdir` inside roots | Ask / Auto / per config |
| Destructive | delete, writes outside roots, recursive ops | Always requires approval |
| Dangerous | pattern-matched commands (`rm -rf`, `mkfs`, `dd`, fork bombs) | Always requires approval |
| Privileged | `sudo`, `su`, package installs, boot/security config | Never auto-approved |
| Network | `web_search`, `scrape_url` | Governed by Firecrawl config |

## Filesystem protections

- `PathPolicy` canonicalizes every path (resolving `.`/`..` and symlinks as
  far as the filesystem allows) and compares it against allowed roots.
- Paths outside all roots classify as `Outside` → destructive-tier approval.
- Paths matching `deny_paths` are rejected outright.
- Deleting a directory requires `recursive = true` explicitly.
- The workspace root itself cannot be deleted.
- Binary files are refused for text reads; oversized files are rejected
  (`max_file_bytes`).
- Writes are atomic (temp file + rename) where possible.

## Command execution

- Simple commands are parsed with `shell-words` and spawned directly as argv —
  no shell interpolation, so model output cannot inject shell syntax.
- Commands containing shell metacharacters run through the user's `$SHELL`
  (or `/bin/sh`) explicitly; this is surfaced in the approval prompt.
- Every command gets a timeout (`command_timeout_secs`) and output is capped
  (`max_output_chars`); the child process is killed on timeout/cancel.
- Working directory is validated against the path policy.
- `deny_commands` patterns and the dangerous-command classifier run before
  any execution.

## Approval modes

- `ask` (default): prompt for anything beyond provably-safe reads and
  allow-listed commands.
- `auto` (`/auto`): auto-approve permitted operations; destructive,
  dangerous, and privileged operations still prompt.
- `bypass` (`/bypass`): fewer prompts, but **not** fewer protections.
  Filesystem boundaries, deny rules, and destructive/privileged gating are
  identical in all three modes. `/bypass` requires typing the command twice.

## Credentials

- API keys are resolved from environment variables or the OS credential store
  (macOS Keychain, Windows Credential Manager, Linux Secret Service via the
  `keyring` crate).
- `.chimpconfig` contains only *references* (`env:VAR`, keyring account
  names) — never secrets.
- If no credential store is available, ChimpChat offers an explicitly
  consented fallback file (`credentials`, mode 0600). It never falls back to
  plaintext silently.
- Credentials are never logged, never shown by `--doctor`, and redacted from
  error messages.

## Network

- All provider traffic is HTTPS to configured endpoints (plain HTTP allowed
  only for explicitly configured `base_url`s such as localhost).
- Firecrawl traffic goes only to the configured base URL (default
  `https://api.firecrawl.dev`) using the v2 API.
- No telemetry. No analytics. No data leaves your machine except the API
  calls you configure.

## What ChimpChat does NOT do

- No proprietary first-party login flows or subscription bypass.
- No silent credential storage.
- No automatic privilege escalation.
- No destructive operations without approval.
- No fake "safe" claims for unimplemented features.

## Reporting

See [SECURITY.md](SECURITY.md).
