# Security Policy

## Supported versions

| Version | Supported |
|---|---|
| 1.0.x   | Yes      |
| < 1.0   | No       |

## Reporting a vulnerability

Please report security vulnerabilities privately via GitHub's
[private vulnerability reporting](https://github.com/live-by-unix/chimpchat/security/advisories/new)
for this repository, or by contacting the maintainer through the repository's
security tab.

Do not open public issues for unpatched vulnerabilities.

Please include:

- A description of the issue and its impact.
- Steps to reproduce (a minimal config/script if possible).
- The affected version and platform.

You can expect an acknowledgement within a few days. We will coordinate a
fix and disclosure timeline with you.

## Scope

In scope: credential leakage, sandbox/permission bypasses, path traversal,
command-injection vectors, unsafe deserialization, and vulnerabilities in
ChimpChat's own code.

Out of scope: issues in third-party provider APIs, vulnerabilities in the
models themselves, and misuse of intentionally dangerous features
(`/bypass`, shell metacharacter execution) when used as documented.

## Hardening notes

- Run `chimpchat --doctor` to audit your local setup.
- Keep `approval_mode = "ask"` unless you understand the trade-offs.
- Review `deny_paths`/`deny_commands` in `.chimpconfig` for sensitive areas.
- See [SECURITY_MODEL.md](SECURITY_MODEL.md) for the full design.
