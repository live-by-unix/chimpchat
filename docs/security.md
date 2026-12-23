# Security

ChimpChat is an agentic tool — it can read files, write files, and run
commands. This page summarizes the practical security posture; the full
design is in [SECURITY_MODEL.md](../SECURITY_MODEL.md).

## Defaults are safe

- `approval_mode = "ask"` prompts for anything beyond provably-safe reads.
- Filesystem access is confined to the workspace and `extra_roots`.
- Dangerous and privileged operations always require approval.

## Credentials

- API keys live in the OS credential store or environment variables — never
  in `.chimpconfig`, logs, or exports.
- `--doctor` and errors never print secret values.

## Command execution

- Simple commands run as structured argv (no shell injection).
- Compound commands go through your shell explicitly and show the full
  command in the approval prompt.
- Timeouts and output caps are enforced; children are killed on cancel.

## Reporting vulnerabilities

See [SECURITY.md](../SECURITY.md) — please report privately via GitHub
private vulnerability reporting.

## Hardening checklist

1. Keep `approval_mode = "ask"` for sensitive directories.
2. Set `deny_paths` for secrets (`~/.ssh`, `./.env`, credential dirs).
3. Set `deny_commands` for commands you never want run.
4. Prefer HTTPS provider endpoints; HTTP only for localhost.
5. Run `chimpchat --doctor` after config changes.
6. Review `/permissions` and `/status` periodically.
