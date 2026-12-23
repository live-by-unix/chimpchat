//! Tool definitions exposed to models and their implementations.

pub mod exec;
pub mod files;

use crate::errors::Result;
use crate::permissions::ApprovalDecision;
use crate::providers::{Message, ToolSpec};
use serde_json::Value;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

/// Future returned by the approval callback.
pub type ApprovalFuture = Pin<Box<dyn Future<Output = ApprovalDecision> + Send>>;

/// Callback invoked when the permission engine returns `Ask`.
/// Interactive UIs prompt the user; headless contexts deny.
pub type ApprovalCallback =
    Arc<dyn Fn(crate::permissions::PermissionVerdict) -> ApprovalFuture + Send + Sync>;

/// Context shared by all tool implementations.
pub struct ToolContext {
    pub permissions: crate::permissions::PermissionEngine,
    pub max_output_chars: usize,
    pub command_timeout_secs: u64,
    pub max_file_bytes: u64,
    /// Final approval callback invoked when the permission engine returns
    /// `Ask`. Interactive UIs prompt the user; headless contexts deny.
    pub approval: ApprovalCallback,
    /// Optional Firecrawl integration for web tools.
    pub firecrawl: Option<Arc<crate::firecrawl::Firecrawl>>,
}

impl ToolContext {
    pub fn workspace(&self) -> &std::path::Path {
        self.permissions
            .policy
            .roots()
            .first()
            .map(|p| p.as_path())
            .unwrap_or_else(|| std::path::Path::new("."))
    }
}

/// A tool call as received from the model.
#[derive(Debug, Clone)]
pub struct ToolInvocation {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

/// Result of executing a tool.
pub struct ToolOutput {
    pub content: String,
    pub is_error: bool,
}

impl ToolOutput {
    pub fn ok(content: impl Into<String>) -> Self {
        Self {
            content: content.into(),
            is_error: false,
        }
    }
    pub fn err(content: impl Into<String>) -> Self {
        Self {
            content: content.into(),
            is_error: true,
        }
    }
}

/// Truncate output to the configured limit, noting truncation.
pub fn truncate_output(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_string();
    }
    let mut end = max;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    format!(
        "{}\n\n[output truncated: {} of {} bytes shown]",
        &s[..end],
        end,
        s.len()
    )
}

/// Registry of all built-in tools.
pub fn tool_specs(include_web: bool) -> Vec<ToolSpec> {
    let mut tools = vec![
        files::read_file_spec(),
        files::write_file_spec(),
        files::edit_file_spec(),
        files::list_dir_spec(),
        files::search_files_spec(),
        files::delete_path_spec(),
        exec::run_command_spec(),
    ];
    if include_web {
        tools.push(crate::firecrawl::web_search_spec());
        tools.push(crate::firecrawl::scrape_url_spec());
    }
    tools
}

/// Dispatch a tool call to its implementation.
pub async fn dispatch(ctx: &ToolContext, inv: &ToolInvocation) -> ToolOutput {
    let result: Result<ToolOutput> = match inv.name.as_str() {
        "read_file" => files::read_file(ctx, &inv.arguments).await,
        "write_file" => files::write_file(ctx, &inv.arguments).await,
        "edit_file" => files::edit_file(ctx, &inv.arguments).await,
        "list_dir" => files::list_dir(ctx, &inv.arguments).await,
        "search_files" => files::search_files(ctx, &inv.arguments).await,
        "delete_path" => files::delete_path(ctx, &inv.arguments).await,
        "run_command" => exec::run_command(ctx, &inv.arguments).await,
        "web_search" => crate::firecrawl::web_search(ctx, &inv.arguments).await,
        "scrape_url" => crate::firecrawl::scrape_url(ctx, &inv.arguments).await,
        other => Ok(ToolOutput::err(format!("unknown tool '{other}'"))),
    };
    match result {
        Ok(o) => {
            let content = truncate_output(&o.content, ctx.max_output_chars);
            ToolOutput {
                content,
                is_error: o.is_error,
            }
        }
        Err(e) => ToolOutput::err(e.to_string()),
    }
}

/// Serialize tool results into provider messages.
pub fn tool_result_message(call_id: &str, output: &ToolOutput) -> Message {
    Message::tool_result(call_id, &output.content, output.is_error)
}

pub fn arg_str<'a>(args: &'a Value, key: &str) -> Result<&'a str> {
    args.get(key).and_then(|v| v.as_str()).ok_or_else(|| {
        crate::errors::ChimpError::Tool(format!("missing required argument '{key}'"))
    })
}

pub fn arg_opt_str<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(|v| v.as_str())
}
