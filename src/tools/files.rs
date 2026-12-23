//! File system tools: read, write, edit, list, search, delete.

use super::{arg_opt_str, arg_str, truncate_output, ToolContext, ToolOutput};
use crate::errors::{ChimpError, Result};
use crate::paths::canonicalize_lenient;
use crate::providers::ToolSpec;
use serde_json::{json, Value};
use similar::TextDiff;
use std::path::{Path, PathBuf};

pub fn read_file_spec() -> ToolSpec {
    ToolSpec {
        name: "read_file".into(),
        description: "Read a text file from the workspace. Returns numbered lines. \
                      Use offset/limit for large files."
            .into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "path": {"type": "string", "description": "Path relative to workspace root, or absolute inside allowed roots"},
                "offset": {"type": "integer", "description": "1-based starting line (default 1)"},
                "limit": {"type": "integer", "description": "Max lines to return (default 400)"}
            },
            "required": ["path"]
        }),
    }
}

pub fn write_file_spec() -> ToolSpec {
    ToolSpec {
        name: "write_file".into(),
        description: "Create a new file or overwrite an existing file with the given content. \
                      Parent directories are created automatically."
            .into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "path": {"type": "string"},
                "content": {"type": "string", "description": "Full file content"}
            },
            "required": ["path", "content"]
        }),
    }
}

pub fn edit_file_spec() -> ToolSpec {
    ToolSpec {
        name: "edit_file".into(),
        description: "Replace an exact string in a file. old_string must appear exactly \
                      once unless replace_all is true."
            .into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "path": {"type": "string"},
                "old_string": {"type": "string"},
                "new_string": {"type": "string"},
                "replace_all": {"type": "boolean", "default": false}
            },
            "required": ["path", "old_string", "new_string"]
        }),
    }
}

pub fn list_dir_spec() -> ToolSpec {
    ToolSpec {
        name: "list_dir".into(),
        description: "List files and directories at a path (non-recursive).".into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "path": {"type": "string", "description": "Directory path (default: workspace root)"}
            }
        }),
    }
}

pub fn search_files_spec() -> ToolSpec {
    ToolSpec {
        name: "search_files".into(),
        description: "Search file contents for a regex pattern within the workspace. \
                      Returns file:line matches. Skips binary files."
            .into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "pattern": {"type": "string", "description": "Regular expression"},
                "path": {"type": "string", "description": "Subdirectory to search (default: workspace root)"},
                "max_results": {"type": "integer", "default": 100}
            },
            "required": ["pattern"]
        }),
    }
}

pub fn delete_path_spec() -> ToolSpec {
    ToolSpec {
        name: "delete_path".into(),
        description: "Delete a file or directory. recursive=true deletes directory trees. \
                      Always requires explicit user confirmation."
            .into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "path": {"type": "string"},
                "recursive": {"type": "boolean", "default": false}
            },
            "required": ["path"]
        }),
    }
}

fn is_probably_binary(bytes: &[u8]) -> bool {
    bytes.iter().take(8192).any(|&b| b == 0)
}

pub async fn read_file(ctx: &ToolContext, args: &Value) -> Result<ToolOutput> {
    let path = arg_str(args, "path")?;
    let verdict = ctx.permissions.classify_read(path)?;
    let approved = request_approval(ctx, &verdict).await?;
    if !approved {
        return Ok(ToolOutput::err("operation denied by user"));
    }
    let canon = verdict.path.clone().unwrap();
    let meta = std::fs::metadata(&canon)
        .map_err(|e| ChimpError::Fs(format!("cannot stat {}: {e}", canon.display())))?;
    if meta.is_dir() {
        return Ok(ToolOutput::err(format!(
            "{} is a directory; use list_dir",
            canon.display()
        )));
    }
    if meta.len() > ctx.max_file_bytes {
        return Ok(ToolOutput::err(format!(
            "file too large ({} bytes > {} limit); use offset/limit is unavailable for oversized files",
            meta.len(), ctx.max_file_bytes
        )));
    }
    let bytes = std::fs::read(&canon)
        .map_err(|e| ChimpError::Fs(format!("cannot read {}: {e}", canon.display())))?;
    if is_probably_binary(&bytes) {
        return Ok(ToolOutput::err(format!(
            "{} appears to be a binary file; refusing to load into context",
            canon.display()
        )));
    }
    let text = String::from_utf8_lossy(&bytes).to_string();
    let offset = args
        .get("offset")
        .and_then(|v| v.as_u64())
        .unwrap_or(1)
        .max(1) as usize;
    let limit = args
        .get("limit")
        .and_then(|v| v.as_u64())
        .unwrap_or(400)
        .min(2000) as usize;
    let lines: Vec<&str> = text.lines().collect();
    let start = offset.saturating_sub(1).min(lines.len());
    let end = (start + limit).min(lines.len());
    let mut out = String::new();
    for (i, line) in lines[start..end].iter().enumerate() {
        out.push_str(&format!("{:>6}\t{}\n", start + i + 1, line));
    }
    if end < lines.len() {
        out.push_str(&format!("\n[{} more lines]", lines.len() - end));
    }
    Ok(ToolOutput::ok(out))
}

pub async fn write_file(ctx: &ToolContext, args: &Value) -> Result<ToolOutput> {
    let path = arg_str(args, "path")?;
    let content = arg_str(args, "content")?;
    let overwriting = canonicalize_lenient(Path::new(path))
        .map(|p| p.exists())
        .unwrap_or(false);
    let verdict = ctx.permissions.classify_write(path, overwriting)?;
    let canon = verdict.path.clone().unwrap();

    // Show a diff preview for overwrites in the result.
    let old_content = if overwriting {
        std::fs::read_to_string(&canon).ok()
    } else {
        None
    };

    let approved = request_approval(ctx, &verdict).await?;
    if !approved {
        return Ok(ToolOutput::err("operation denied by user"));
    }

    if let Some(parent) = canon.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| ChimpError::Fs(format!("cannot create {}: {e}", parent.display())))?;
    }

    // Atomic write via temp file + rename.
    let tmp = canon.with_extension("chimpchat-tmp");
    std::fs::write(&tmp, content)
        .map_err(|e| ChimpError::Fs(format!("cannot write {}: {e}", tmp.display())))?;
    std::fs::rename(&tmp, &canon)
        .map_err(|e| ChimpError::Fs(format!("cannot rename to {}: {e}", canon.display())))?;

    let mut msg = format!("wrote {} bytes to {}", content.len(), canon.display());
    if let Some(old) = old_content {
        msg.push('\n');
        msg.push_str(&diff_preview(&old, content, 60));
    }
    Ok(ToolOutput::ok(msg))
}

pub fn diff_preview(old: &str, new: &str, context: usize) -> String {
    let diff = TextDiff::from_lines(old, new);
    let mut out = String::from("--- a/file\n+++ b/file\n");
    for hunk in diff.unified_diff().context_radius(context).iter_hunks() {
        for change in hunk.iter_changes() {
            let (sign, line) = (change.tag(), change.value());
            match sign {
                similar::ChangeTag::Delete => out.push_str(&format!("-{line}")),
                similar::ChangeTag::Insert => out.push_str(&format!("+{line}")),
                similar::ChangeTag::Equal => {
                    if context > 0 {
                        out.push_str(&format!(" {line}"));
                    }
                }
            }
        }
    }
    truncate_output(&out, 4000)
}

pub async fn edit_file(ctx: &ToolContext, args: &Value) -> Result<ToolOutput> {
    let path = arg_str(args, "path")?;
    let old = arg_str(args, "old_string")?;
    let new = arg_str(args, "new_string")?;
    let replace_all = args
        .get("replace_all")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let verdict = ctx.permissions.classify_write(path, true)?;
    let canon = verdict.path.clone().unwrap();
    let orig = std::fs::read_to_string(&canon)
        .map_err(|e| ChimpError::Fs(format!("cannot read {}: {e}", canon.display())))?;

    let count = orig.matches(old).count();
    if count == 0 {
        return Ok(ToolOutput::err(format!(
            "old_string not found in {}",
            canon.display()
        )));
    }
    if count > 1 && !replace_all {
        return Ok(ToolOutput::err(format!(
            "old_string appears {} times in {}; set replace_all=true or provide more context",
            count,
            canon.display()
        )));
    }

    let updated = if replace_all {
        orig.replace(old, new)
    } else {
        orig.replacen(old, new, 1)
    };

    let approved = request_approval(ctx, &verdict).await?;
    if !approved {
        return Ok(ToolOutput::err("operation denied by user"));
    }

    let tmp = canon.with_extension("chimpchat-tmp");
    std::fs::write(&tmp, &updated)
        .map_err(|e| ChimpError::Fs(format!("cannot write {}: {e}", tmp.display())))?;
    std::fs::rename(&tmp, &canon)
        .map_err(|e| ChimpError::Fs(format!("cannot rename to {}: {e}", canon.display())))?;

    Ok(ToolOutput::ok(format!(
        "edited {} ({} replacement{})\n{}",
        canon.display(),
        if replace_all { count } else { 1 },
        if count == 1 { "" } else { "s" },
        diff_preview(&orig, &updated, 3)
    )))
}

pub async fn list_dir(ctx: &ToolContext, args: &Value) -> Result<ToolOutput> {
    let path = arg_opt_str(args, "path").unwrap_or(".");
    let verdict = ctx.permissions.classify_read(path)?;
    let approved = request_approval(ctx, &verdict).await?;
    if !approved {
        return Ok(ToolOutput::err("operation denied by user"));
    }
    let canon = verdict.path.clone().unwrap();
    let mut entries = Vec::new();
    let rd = std::fs::read_dir(&canon)
        .map_err(|e| ChimpError::Fs(format!("cannot read dir {}: {e}", canon.display())))?;
    for e in rd.flatten().take(500) {
        let name = e.file_name().to_string_lossy().to_string();
        let meta = e.metadata().ok();
        let kind = if meta.as_ref().map(|m| m.is_dir()).unwrap_or(false) {
            "dir"
        } else {
            "file"
        };
        entries.push(format!("{kind}\t{name}"));
    }
    entries.sort();
    Ok(ToolOutput::ok(if entries.is_empty() {
        format!("{} (empty)", canon.display())
    } else {
        format!("{}:\n{}", canon.display(), entries.join("\n"))
    }))
}

pub async fn search_files(ctx: &ToolContext, args: &Value) -> Result<ToolOutput> {
    let pattern = arg_str(args, "pattern")?;
    let base = arg_opt_str(args, "path").unwrap_or(".");
    let max_results = args
        .get("max_results")
        .and_then(|v| v.as_u64())
        .unwrap_or(100)
        .min(500) as usize;
    let re = regex::Regex::new(pattern)
        .map_err(|e| ChimpError::InvalidInput(format!("invalid regex: {e}")))?;

    let verdict = ctx.permissions.classify_read(base)?;
    let canon = verdict.path.clone().unwrap();

    let mut results = Vec::new();
    let mut stack = vec![canon.clone()];
    let mut scanned = 0usize;
    'outer: while let Some(dir) = stack.pop() {
        let rd = match std::fs::read_dir(&dir) {
            Ok(r) => r,
            Err(_) => continue,
        };
        for e in rd.flatten() {
            if results.len() >= max_results {
                break 'outer;
            }
            let p = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with('.') && name != ".gitignore" {
                // still descend into dirs but skip hidden files
                if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                    stack.push(p);
                }
                continue;
            }
            if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                if name != ".git" && name != "target" && name != "node_modules" {
                    stack.push(p);
                }
                continue;
            }
            scanned += 1;
            if scanned > 20_000 {
                break 'outer;
            }
            let meta = match e.metadata() {
                Ok(m) => m,
                Err(_) => continue,
            };
            if meta.len() > 2 * 1024 * 1024 {
                continue;
            }
            let bytes = match std::fs::read(&p) {
                Ok(b) => b,
                Err(_) => continue,
            };
            if is_probably_binary(&bytes) {
                continue;
            }
            let text = String::from_utf8_lossy(&bytes);
            for (i, line) in text.lines().enumerate() {
                if re.is_match(line) {
                    results.push(format!("{}:{}: {}", p.display(), i + 1, line.trim()));
                    if results.len() >= max_results {
                        break 'outer;
                    }
                }
            }
        }
    }
    if results.is_empty() {
        Ok(ToolOutput::ok(format!("no matches for /{pattern}/")))
    } else {
        Ok(ToolOutput::ok(format!(
            "{} match(es):\n{}",
            results.len(),
            results.join("\n")
        )))
    }
}

pub async fn delete_path(ctx: &ToolContext, args: &Value) -> Result<ToolOutput> {
    let path = arg_str(args, "path")?;
    let recursive = args
        .get("recursive")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let verdict = ctx.permissions.classify_delete(path, recursive)?;
    let canon = verdict.path.clone().unwrap();

    if canon == *ctx.workspace() || ctx.permissions.policy.roots().contains(&canon) {
        return Ok(ToolOutput::err(
            "refusing to delete an authorized root directory",
        ));
    }
    if canon.is_dir() && !recursive {
        return Ok(ToolOutput::err(
            "path is a directory; pass recursive=true to delete it",
        ));
    }

    let approved = request_approval(ctx, &verdict).await?;
    if !approved {
        return Ok(ToolOutput::err("operation denied by user"));
    }

    let result = if recursive {
        std::fs::remove_dir_all(&canon)
    } else if canon.is_dir() {
        std::fs::remove_dir(&canon)
    } else {
        std::fs::remove_file(&canon)
    };
    result.map_err(|e| ChimpError::Fs(format!("cannot delete {}: {e}", canon.display())))?;
    Ok(ToolOutput::ok(format!("deleted {}", canon.display())))
}

/// Ask for approval through the context callback. Returns true when the
/// operation may proceed.
pub async fn request_approval(
    ctx: &ToolContext,
    verdict: &crate::permissions::PermissionVerdict,
) -> Result<bool> {
    use crate::permissions::ApprovalDecision;
    match ctx.permissions.decide(verdict) {
        ApprovalDecision::Allow => Ok(true),
        ApprovalDecision::Deny => Ok(false),
        ApprovalDecision::Ask => {
            let decision = (ctx.approval)(verdict.clone()).await;
            Ok(matches!(decision, ApprovalDecision::Allow))
        }
    }
}

pub fn canonicalize_for_write(path: &str) -> Result<PathBuf> {
    canonicalize_lenient(Path::new(path))
}
