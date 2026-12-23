# Diagnostics (`--doctor`)

`chimpchat --doctor` runs a read-only diagnostic pass and prints PASS / WARN /
FAIL for each check. It works without a TTY and never prints secrets.

## Checks

- Application version, OS, and architecture.
- `.chimpconfig` existence, parse validity, and schema version.
- Credential-store availability (keyring probe).
- Provider configuration sanity (models reference real providers).
- API connectivity where configured (auth failures surface as WARN/FAIL
  without exposing keys).
- Firecrawl v2 connectivity when configured.
- Filesystem permissions for config dir, conversations, logs, cache.
- Terminal compatibility.
- Network reachability.

## Usage

```sh
chimpchat --doctor
chimpchat --ignorecfg --doctor   # diagnose with clean defaults
chimpchat --config ./x.toml --doctor
```

Inside the TUI, `/doctor` runs the same report.

## Repairs

Doctor does not modify anything. If a check suggests a fix (e.g. "config
invalid — restore backup?"), apply it manually or via `/config`. Backups are
created automatically before config migrations.

## Exit behavior

`--doctor` exits 0 when there are no FAILs, non-zero otherwise — scriptable
in CI or setup checks.
