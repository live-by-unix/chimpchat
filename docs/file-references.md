# File References

`/reference` attaches local files and directories to the conversation so the
model can read their contents as context.

## Commands

```text
/reference add src/main.rs docs/        # attach files/dirs
/reference list                         # show attached references
/reference remove src/main.rs           # detach by display path
/reference clear                        # detach everything
```

## Behavior

- **Files**: content is read up to `max_file_bytes`; larger files are
  truncated with a warning. Binary files are detected and referenced by
  metadata only — their bytes are never sent to the model.
- **Directories**: listed non-recursively (bounded); the model can explore
  further with `list_dir`/`search_files` tools.
- **Context budget**: referenced content is injected into the request as
  context; use `/compact` or remove stale references if the context window
  fills.
- **Access boundaries**: references resolve through the same `PathPolicy` as
  tools — paths outside allowed roots require approval and `deny_paths` are
  refused.

## Typical workflow

```text
/reference add Cargo.toml src/config.rs
> explain how configuration is loaded
```

The model sees the file contents alongside your message and can cite them.
