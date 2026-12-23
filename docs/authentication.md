# Authentication

ChimpChat uses API-key authentication for all providers.

## Credential resolution order

For each provider, ChimpChat resolves a credential in this order:

1. `credential = "env:VAR_NAME"` — read `VAR_NAME` from the environment.
2. Each entry in `env_vars` — first non-empty value wins.
3. `credential = "name"` (bare) — looked up in the OS credential store under
   the service name `chimpchat`.

Example:

```toml
[[providers]]
name = "openai"
kind = "openai"
credential = "openai-main"          # keyring account
env_vars = ["OPENAI_API_KEY"]       # env fallback
```

Resolution tries `env:`, then `env_vars`, then the keyring — so exporting
`OPENAI_API_KEY` works even when `credential` names a keyring entry.

## Storing keys

```sh
# Interactive (hidden prompt), stores in the OS credential store:
chimpchat credentials set openai-main

# Or just export env vars:
export OPENAI_API_KEY=sk-...
export ANTHROPIC_API_KEY=sk-ant-...
export GEMINI_API_KEY=...
export FIRECRAWL_API_KEY=fc-...
```

`chimpchat credentials list` shows stored account names (never values).
`chimpchat credentials delete NAME` removes one.

## OS credential stores

| Platform | Backend |
|---|---|
| macOS | Keychain |
| Windows | Credential Manager |
| Linux | Secret Service (GNOME Keyring / KWallet) |

`chimpchat --doctor` probes the store. On headless Linux without Secret
Service, the probe reports WARN.

## Fallback file (explicit consent only)

If the OS credential store is unavailable, ChimpChat may offer to store
credentials in `<config_dir>/credentials` with `0600` permissions. This
requires explicit interactive consent and is never chosen silently.

## What is never stored

- `.chimpconfig` contains only credential *references*, never key material.
- Keys are not written to logs, conversations, or exports.
- `--doctor` and error messages redact credential values.

## Provider login flows

ChimpChat intentionally does not implement proprietary first-party login
flows (e.g. Claude Pro/Max subscription OAuth used by other tools). API-key
authentication is the supported path for every provider.
