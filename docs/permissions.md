# Permissions and Safety

Every operation the agent performs — file or command — is classified before
it runs. Classification, not a blacklist, drives the decision.

## Operation classes

| Class | Meaning | Examples |
|---|---|---|
| Read | No mutation | `read_file`, `list_dir`, `search_files` inside roots |
| Write | Creates/modifies inside roots | `write_file`, `edit_file`, `mkdir` |
| Destructive | Irreversible or boundary-crossing | deletes, writes outside roots |
| Dangerous | Pattern-matched risky commands | `rm -rf`, `mkfs`, `dd`, fork bombs |
| Privileged | Escalation/system-level | `sudo`, `su`, package installs, boot config |
| Network | Outbound requests | `web_search`, `scrape_url` |

## Path policy

`PathPolicy` resolves each path (handling `..` and symlinks) and classifies it:

- `Allowed` — inside the workspace or `extra_roots`.
- `Outside` — resolvable but outside all roots → destructive-tier approval.
- `Denied` — matches `deny_paths` → refused outright.

## Approval modes

| Mode | Behavior |
|---|---|
| `ask` (default) | Prompt for anything beyond safe reads/allow-listed commands |
| `auto` | Auto-approve permitted ops; dangerous/destructive/privileged still prompt |
| `bypass` | Minimal prompts; **all** protections remain |

`/auto` and `/bypass` toggle modes at runtime. `/bypass` requires running the
command twice. Neither mode disables path validation, deny rules, or the
destructive/privileged gates.

## What always requires approval

- Recursive deletion.
- Any write/delete outside allowed roots.
- Dangerous-pattern commands.
- Privileged commands — in **every** mode, including bypass.
- Overwriting existing files (shows a diff preview in the approval prompt).

## Configuration

```toml
[permissions]
workspace = "/path/to/project"
extra_roots = ["/srv/shared"]
deny_paths = ["./.ssh", "./secrets"]
deny_commands = ["shutdown", "reboot"]
allow_commands = ["cargo", "git status", "ls -la"]
auto_approve_writes = false

approval_mode = "ask"
```

See [SECURITY_MODEL.md](../SECURITY_MODEL.md) for the full design.
