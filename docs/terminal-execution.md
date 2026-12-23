# Terminal Execution

The `run_command` tool lets the model execute terminal commands on your
machine. It is gated by the permission system described in
[permissions.md](permissions.md).

## How commands run

- **Simple commands** (no shell metacharacters) are parsed into argv with
  `shell-words` and spawned directly — no shell is involved, so model output
  cannot inject shell syntax.
- **Compound commands** (pipes, `&&`, redirects, globs) run through your
  `$SHELL` (or `/bin/sh`) explicitly. The approval prompt shows the full
  command so you can see exactly what will run.

## Limits

| Limit | Config key | Default |
|---|---|---|
| Command timeout | `tools.command_timeout_secs` | 120s |
| Output cap | `tools.max_output_chars` | 30000 chars |
| Working directory | validated against path policy | workspace |

On timeout the child process is killed; on cancellation the same cleanup runs.
Stdout and stderr are captured separately and the exit code is reported to
the model.

## Safety

- Commands are classified by `classify_command_risk`: safe allow-list,
  normal, dangerous (pattern-matched), or privileged.
- Dangerous patterns include recursive deletes of system paths, disk
  formatting, partition tools, privilege escalation (`sudo`, `su`, `doas`),
  and security-config mutation.
- Privileged commands are **never** auto-approved, in any mode.
- `deny_commands` in `[permissions]` blocks matches outright.
- The working directory must resolve inside an allowed root.

## Approval flow

In `ask` mode you see a prompt with the command, its risk class, and the
working directory — approve once, approve for the session, or deny. In `auto`
mode, safe commands run silently while risky ones still prompt. In `bypass`,
prompts are minimized but dangerous/privileged classification still applies.
