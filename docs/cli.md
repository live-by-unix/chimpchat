# CLI Reference

```
chimpchat [OPTIONS] [COMMAND]
```

## Options

| Flag | Description |
|---|---|
| `--model MODEL` | Start with the named model (from config) |
| `--config PATH` | Use a custom `.chimpconfig` file |
| `--ignorecfg` | Ignore config entirely: no stored providers, models, or credentials; clean ephemeral defaults |
| `--no-color` | Disable color output |
| `--debug` | Enable diagnostic logging (stderr + log file) |
| `--doctor` | Run diagnostics and exit (works without a TTY) |
| `--print-config` | Print a sample configuration and exit |
| `--prompt PROMPT` | One-shot: send PROMPT, print response, exit |
| `-h`, `--help` | Show help |
| `-V`, `--version` | Show version |

## Subcommands

### `chimpchat credentials`

Manage OS-credential-store entries.

```sh
chimpchat credentials set NAME     # store a secret (hidden prompt)
chimpchat credentials list         # list account names (never values)
chimpchat credentials delete NAME  # remove an entry
```

### `chimpchat models`

List configured providers and models.

### `chimpchat conversations`

List saved conversations (ID, title, updated time).

### `chimpchat export ID [-o FILE]`

Export a conversation to Markdown. Defaults to stdout.

## Flag combinations

All flags compose. Useful combos:

```sh
chimpchat --ignorecfg --doctor        # diagnose with zero stored state
chimpchat --ignorecfg --model foo     # clean-room run with explicit model
chimpchat --config ./test.toml        # try an alternate config
chimpchat --prompt "hi" --model gpt-4o  # scripted one-shot
```

`--ignorecfg` never reads or writes the normal config or credentials — use it
to verify a clean install or test untrusted configs safely.
