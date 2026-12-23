# Approval Modes: /auto and /bypass

## /auto

Toggles `approval_mode` between `ask` and `auto`.

In `auto` mode, operations classified as permitted — reads inside roots,
writes inside roots (unless `auto_approve_writes` semantics apply), and
allow-listed/safe commands — run without prompting. Operations classified as
destructive, dangerous, or privileged **still prompt**.

`/auto` never authorizes:

- Privileged or privilege-escalation commands.
- Recursive or out-of-root deletion.
- Dangerous-pattern commands.
- Writes outside allowed roots.

## /bypass

Toggles `approval_mode` to `bypass`, which minimizes prompts further.

`/bypass` requires issuing the command **twice** — the first run prints a
warning and arms the mode; the second confirms. It is never enabled silently.

Even in `bypass` mode, the following remain enforced:

- Filesystem boundary checks (path policy, traversal/symlink detection).
- `deny_paths` and `deny_commands`.
- Destructive and privileged operation gating — these still require
  approval.
- Command timeouts, output limits, and process cleanup.

`/bypass` does **not** disable the safety system; it only reduces prompts for
operations that would otherwise ask. Treat it as "trust me for routine work,"
not "disable safety."

## When to use what

- `ask` — default; best for unfamiliar projects or sensitive directories.
- `auto` — routine development where you trust file edits and safe commands.
- `bypass` — scripted/long sessions where prompts are disruptive; keep
  `deny_paths` tight.
