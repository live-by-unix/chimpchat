# Slash Commands

Type `/` in the input box for completions. All commands are registered in a
central registry; `/help` always reflects what is actually available.

## Essential

| Command | Usage | Description |
|---|---|---|
| `/help` | `/help` | List all commands and descriptions |
| `/config` | `/config` | Show/edit configuration guidance |
| `/modelnow` | `/modelnow NAME` | Switch the active model |
| `/modelconfig` | `/modelconfig` | Open the interactive model picker |
| `/models` | `/models` | List configured models |
| `/providers` | `/providers` | List configured providers |
| `/reference` | `/reference add PATH...`, `/reference list`, `/reference remove NAME`, `/reference clear` | Manage file references |
| `/auto` | `/auto` | Toggle auto-approval of permitted operations |
| `/bypass` | `/bypass` | Reduce prompts (requires double confirmation) |
| `/permissions` | `/permissions` | Show the permission configuration |
| `/doctor` | `/doctor` | Run diagnostics |
| `/version` | `/version` | Show version info |
| `/status` | `/status` | Show session status |
| `/quit`, `/exit` | | Exit ChimpChat |

## Conversation

| Command | Usage | Description |
|---|---|---|
| `/new` | `/new` | Start a new conversation |
| `/clear` | `/clear` | Clear the visible history |
| `/history` | `/history` | Show conversation history |
| `/resume` | `/resume [ID]` | Resume a stored conversation |
| `/rename` | `/rename TITLE` | Rename the current conversation |
| `/search` | `/search QUERY` | Search stored conversations |
| `/export` | `/export [FILE]` | Export to Markdown |
| `/copy` | `/copy` | Copy the last response |
| `/undo` | `/undo` | Revert the last exchange |
| `/redo` | `/redo` | Reapply it |
| `/compact` | `/compact` | Summarize older context |
| `/reset` | `/reset` | Reset session state |

## Inspection

| Command | Usage | Description |
|---|---|---|
| `/tokens` | `/tokens` | Show token usage |
| `/cost` | `/cost` | Estimate cost from configured prices |
| `/tools` | `/tools` | List available tools |
| `/web` | `/web` | Show Firecrawl/web status |
| `/files` | `/files` | List referenced files |
| `/terminal` | `/terminal` | Show execution settings |
| `/theme` | `/theme [dark\|light\|claude]` | Show or set the theme |
| `/settings` | `/settings` | Show effective settings |
| `/shortcuts` | `/shortcuts` | List keyboard shortcuts |
| `/feedback` | `/feedback TEXT` | Record feedback locally |

## Approval modes

- `/auto` toggles between `ask` and `auto`. In `auto`, permitted operations
  run without prompting; destructive, dangerous, and privileged operations
  still ask.
- `/bypass` toggles `bypass` mode. It requires issuing the command twice.
  Even in bypass, filesystem boundaries and destructive/privileged gating
  remain enforced.

## Keyboard shortcuts

| Key | Action |
|---|---|
| `Enter` | Send input / accept highlighted completion |
| `Shift+Enter` / `Alt+Enter` | Newline in input |
| `Ctrl+C` | Cancel streaming / clear input |
| `Ctrl+D` | Exit (when input empty) |
| `PageUp`/`PageDown`, `Ctrl+U`/`Ctrl+D` | Scroll history |
| `Tab` | Accept highlighted slash-command completion |
| `↑`/`↓` | Navigate completion popup or input history |
| `Esc` | Close completion popup / dialogs / cancel approval |
| `Ctrl+L` | Redraw |
