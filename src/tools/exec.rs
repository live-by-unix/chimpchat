//! Secure-ish terminal command execution: structured argv parsing,
//! explicit shell fallback for compound commands, timeouts, output caps.

use super::{arg_opt_str, arg_str, ToolContext, ToolOutput};
use crate::errors::{ChimpError, Result};
use crate::permissions::{self, ApprovalDecision};
use crate::providers::ToolSpec;
use serde_json::json;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::time::timeout;

pub fn run_command_spec() -> ToolSpec {
    ToolSpec {
        name: "run_command".into(),
        description: "Execute a terminal command in the workspace and return stdout, \
                      stderr, and the exit code. Supports pipes and shell syntax \
                      (executed via the system shell). Subject to permission checks."
            .into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "command": {"type": "string", "description": "The command line to execute"},
                "cwd": {"type": "string", "description": "Working directory (default: workspace root)"},
                "timeout_secs": {"type": "integer", "description": "Timeout in seconds (default 120, max 600)"}
            },
            "required": ["command"]
        }),
    }
}

const MAX_OUTPUT: usize = 64 * 1024;
const MAX_TIMEOUT: u64 = 600;

pub async fn run_command(ctx: &ToolContext, args: &serde_json::Value) -> Result<ToolOutput> {
    let command = arg_str(args, "command")?;
    let cwd = arg_opt_str(args, "cwd");
    let timeout_secs = args
        .get("timeout_secs")
        .and_then(|v| v.as_u64())
        .unwrap_or(ctx.command_timeout_secs)
        .clamp(1, MAX_TIMEOUT);

    let verdict = ctx.permissions.classify_command(command);
    let cwd_path = permissions::classify_cwd(&ctx.permissions.policy, cwd)?;

    // Approval happens before anything executes.
    match ctx.permissions.decide(&verdict) {
        ApprovalDecision::Allow => {}
        ApprovalDecision::Deny => {
            return Ok(ToolOutput::err(format!(
                "command denied by permission policy: {}",
                verdict.description
            )))
        }
        ApprovalDecision::Ask => {
            let allowed = matches!(
                (ctx.approval)(verdict.clone()).await,
                ApprovalDecision::Allow
            );
            if !allowed {
                return Ok(ToolOutput::err(format!(
                    "command denied by user: {}",
                    verdict.description
                )));
            }
        }
    }

    let mut cmd = build_command(command, &cwd_path)?;
    cmd.stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::null())
        .kill_on_drop(true);

    let mut child = cmd
        .spawn()
        .map_err(|e| ChimpError::Tool(format!("failed to spawn command: {e}")))?;

    let mut stdout = child.stdout.take().expect("stdout piped");
    let mut stderr = child.stderr.take().expect("stderr piped");
    let mut out_buf = Vec::new();
    let mut err_buf = Vec::new();

    let read_out = async {
        let mut buf = vec![0u8; 8192];
        loop {
            match stdout.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if out_buf.len() < MAX_OUTPUT {
                        let remain = MAX_OUTPUT - out_buf.len();
                        out_buf.extend_from_slice(&buf[..n.min(remain)]);
                    }
                }
            }
        }
    };
    let read_err = async {
        let mut buf = vec![0u8; 8192];
        loop {
            match stderr.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if err_buf.len() < MAX_OUTPUT {
                        let remain = MAX_OUTPUT - err_buf.len();
                        err_buf.extend_from_slice(&buf[..n.min(remain)]);
                    }
                }
            }
        }
    };

    let wait = child.wait();
    let result = timeout(Duration::from_secs(timeout_secs), async {
        tokio::join!(read_out, read_err, wait)
    })
    .await;

    match result {
        Ok((_, _, status)) => {
            let code = status.map(|s| s.code().unwrap_or(-1)).unwrap_or(-1);
            let mut out = format!("$ {}\n(exit code: {})\n", command, code);
            if !out_buf.is_empty() {
                out.push_str("--- stdout ---\n");
                out.push_str(&String::from_utf8_lossy(&out_buf));
            }
            if !err_buf.is_empty() {
                out.push_str("\n--- stderr ---\n");
                out.push_str(&String::from_utf8_lossy(&err_buf));
            }
            Ok(ToolOutput {
                content: super::truncate_output(&out, ctx.max_output_chars),
                is_error: code != 0,
            })
        }
        Err(_) => {
            // Timeout: kill_on_drop ensures cleanup when child is dropped.
            drop(child);
            Ok(ToolOutput::err(format!(
                "command timed out after {}s and was killed",
                timeout_secs
            )))
        }
    }
}

/// Build a Command. Simple commands run directly (no shell); commands with
/// shell metacharacters run via the user's shell explicitly.
fn build_command(command: &str, cwd: &std::path::Path) -> Result<Command> {
    const SHELL_METACHARS: &[char] = &['|', '&', ';', '>', '<', '`', '$', '(', ')', '{', '}', '\n'];
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return Err(ChimpError::InvalidInput("empty command".into()));
    }

    if trimmed.chars().any(|c| SHELL_METACHARS.contains(&c)) {
        // Explicit shell invocation for compound commands.
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string());
        let mut cmd = Command::new(shell);
        cmd.arg("-c").arg(trimmed);
        cmd.current_dir(cwd);
        Ok(cmd)
    } else {
        // Structured argv execution — no shell involved.
        let words = shell_words::split(trimmed)
            .map_err(|e| ChimpError::InvalidInput(format!("cannot parse command: {e}")))?;
        if words.is_empty() {
            return Err(ChimpError::InvalidInput("empty command".into()));
        }
        let mut cmd = Command::new(&words[0]);
        cmd.args(&words[1..]);
        cmd.current_dir(cwd);
        Ok(cmd)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simple_command_no_shell() {
        let tmp = tempfile::tempdir().unwrap();
        let c = build_command("echo hello", tmp.path()).unwrap();
        // Can't easily inspect argv; just ensure it builds.
        drop(c);
    }

    #[test]
    fn compound_uses_shell() {
        let tmp = tempfile::tempdir().unwrap();
        let c = build_command("echo a | tr a-z A-Z", tmp.path()).unwrap();
        drop(c);
    }
}
