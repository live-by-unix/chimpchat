# Conversation Management

ChimpChat persists conversations as JSON files under
`<config_dir>/conversations/`.

## Commands

| Command | Description |
|---|---|
| `/new` | Start a fresh conversation |
| `/resume [ID]` | List or resume a saved conversation |
| `/rename TITLE` | Rename the current conversation |
| `/search QUERY` | Search conversation titles/content |
| `/history` | Show message history |
| `/export [FILE]` | Export to Markdown (default: `exports/<id>.md`) |
| `/clear` | Clear visible history |
| `/undo`, `/redo` | Revert/reapply the last exchange |
| `/compact` | Summarize older context |
| `/copy` | Copy the last assistant message |

## CLI equivalents

```sh
chimpchat conversations          # list saved conversations
chimpchat export <ID> [-o FILE]  # export one to Markdown
```

## What's preserved

- Full message history, including assistant tool calls and tool results.
- File references attached during the session.
- Auto-generated titles from the first user message (overridable via
  `/rename`).
- Timestamps for sorting in `/resume` and `chimpchat conversations`.

## Compaction

`/compact` asks the model to summarize all but the last few messages, then
replaces the older history with `[compact summary] ...` plus the recent
tail. The original messages are not silently discarded — the summary is
explicitly labeled, and the recent tail is preserved verbatim.

Use it when `/tokens` shows the context window filling up.

## Interrupted conversations

If ChimpChat exits mid-stream, the partial assistant message is still saved;
on `/resume` the conversation continues from the last complete state.
