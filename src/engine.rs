//! The agent engine: runs provider turns, executes tool calls, enforces
//! permissions, and emits UI events.

use crate::config::ChimpConfig;
use crate::conversations::Conversation;
use crate::errors::{ChimpError, Result};
use crate::paths::PathPolicy;
use crate::permissions::{ApprovalDecision, PermissionEngine, PermissionVerdict};
use crate::providers::{
    self, Capabilities, ChatEvent, ChatRequest, ContentBlock, Message, Provider, Role,
    ToolCallEvent,
};
use crate::tools::{self, ToolContext, ToolInvocation, ToolOutput};
use futures::StreamExt;
use serde_json::{json, Value};
use std::sync::Arc;
use tokio::sync::mpsc;

/// Events emitted by the engine for the UI to render.
#[derive(Debug, Clone)]
pub enum EngineEvent {
    /// Incremental assistant text.
    TextDelta(String),
    /// The assistant finished a text segment (before any tool calls).
    AssistantMessage(String),
    /// A tool call is about to execute.
    ToolStart { name: String, summary: String },
    /// A tool call finished.
    ToolEnd {
        name: String,
        ok: bool,
        summary: String,
    },
    /// Token usage for the last provider call.
    Usage { input: u64, output: u64 },
    /// The turn completed (model produced final text or stopped).
    TurnComplete,
    /// A non-fatal error message to display.
    Error(String),
}

pub struct Engine {
    pub config: ChimpConfig,
    pub model_name: String,
    pub model_id: String,
    pub context_window: Option<u64>,
    pub capabilities: Capabilities,
    provider: Arc<dyn Provider>,
    tool_ctx: ToolContext,
    system_prompt: String,
    /// Approval requests forwarded to the UI. The TUI owns the receiver
    /// and must respond via each request's `respond` oneshot channel.
    pub approval_tx: mpsc::UnboundedSender<ApprovalRequest>,
    /// Max tool-call iterations per user turn.
    pub max_tool_iterations: usize,
}

pub struct ApprovalRequest {
    pub verdict: PermissionVerdict,
    pub respond: tokio::sync::oneshot::Sender<ApprovalDecision>,
}

impl Engine {
    /// Build an engine for the given model name. Approval prompts are
    /// delivered on `approval_tx`; the caller owns the receiver.
    pub async fn new(
        config: ChimpConfig,
        model_name: &str,
        workspace: &std::path::Path,
    ) -> Result<(Self, mpsc::UnboundedReceiver<ApprovalRequest>)> {
        let model = config
            .model_by_name(model_name)
            .ok_or_else(|| ChimpError::Config(format!("unknown model '{model_name}'")))?
            .clone();
        let provider = providers::build_provider(&config, &model)?;
        let caps = provider.capabilities();

        let perm_cfg = config.permissions.clone();
        let extra: Vec<String> = perm_cfg.extra_roots.clone();
        let deny = perm_cfg.deny_paths.clone();
        let policy = PathPolicy::new(workspace, &extra, &deny)?;
        let engine_perms = PermissionEngine::new(config.approval_mode, perm_cfg, policy);

        let firecrawl = crate::firecrawl::Firecrawl::from_config(&config)?;

        let (approval_tx, approval_rx) = mpsc::unbounded_channel::<ApprovalRequest>();

        // The approval callback bridges sync tool code to the async UI:
        // it sends a request and awaits the response via a oneshot.
        let tx_for_cb = approval_tx.clone();
        let approval_cb: tools::ApprovalCallback = Arc::new(move |verdict| {
            let tx = tx_for_cb.clone();
            Box::pin(async move {
                let (respond_tx, respond_rx) = tokio::sync::oneshot::channel();
                let _ = tx.send(ApprovalRequest {
                    verdict,
                    respond: respond_tx,
                });
                respond_rx.await.unwrap_or(ApprovalDecision::Deny)
            })
        });

        let tool_ctx = ToolContext {
            permissions: engine_perms,
            max_output_chars: config.tools.max_output_chars,
            command_timeout_secs: config.tools.command_timeout_secs,
            max_file_bytes: config.tools.max_file_bytes,
            approval: approval_cb,
            firecrawl,
        };

        let system_prompt = build_system_prompt(&config, workspace);

        Ok((
            Self {
                config,
                model_name: model.name.clone(),
                model_id: model.model_id.clone(),
                context_window: model.context_window,
                capabilities: caps,
                provider,
                tool_ctx,
                system_prompt,
                approval_tx,
                max_tool_iterations: 24,
            },
            approval_rx,
        ))
    }

    /// Whether Firecrawl web tools are available.
    pub fn tool_ctx_has_firecrawl(&self) -> bool {
        self.tool_ctx.firecrawl.is_some()
    }

    /// Update the runtime approval mode (e.g. after /auto or /bypass).
    pub fn set_approval_mode(&mut self, mode: crate::config::ApprovalMode) {
        self.tool_ctx.permissions.mode = mode;
    }

    /// Replace permission-related config at runtime.
    pub fn update_permissions(&mut self, cfg: crate::config::PermissionsConfig) {
        // Rebuild deny rules against current roots.
        let roots: Vec<String> = self
            .tool_ctx
            .permissions
            .policy
            .roots()
            .iter()
            .map(|p| p.to_string_lossy().to_string())
            .collect();
        if let Ok(policy) = PathPolicy::new(
            std::path::Path::new(&roots[0]),
            &cfg.extra_roots,
            &cfg.deny_paths,
        ) {
            self.tool_ctx.permissions.config = cfg;
            self.tool_ctx.permissions.policy = policy;
        }
    }

    /// Rebuild the provider after a model switch.
    pub async fn switch_model(&mut self, model_name: &str) -> Result<()> {
        let model = self
            .config
            .model_by_name(model_name)
            .ok_or_else(|| ChimpError::Config(format!("unknown model '{model_name}'")))?
            .clone();
        self.provider = providers::build_provider(&self.config, &model)?;
        self.capabilities = self.provider.capabilities();
        self.model_name = model.name.clone();
        self.model_id = model.model_id.clone();
        self.context_window = model.context_window;
        Ok(())
    }

    /// Run one full agent turn: stream the response, execute tool calls,
    /// and repeat until the model stops calling tools. The conversation is
    /// shared behind a mutex so the turn can run on a spawned task while
    /// the UI keeps rendering.
    pub async fn run_turn(
        &self,
        conv: &tokio::sync::Mutex<Conversation>,
        events: &mpsc::UnboundedSender<EngineEvent>,
    ) -> Result<String> {
        let mut conv = conv.lock().await;
        let final_text;
        for _iter in 0..self.max_tool_iterations {
            let req = self.build_request(&conv);
            let mut stream = self.provider.chat_stream(req).await?;

            let mut text_buf = String::new();
            let mut tool_calls: Vec<ToolCallEvent> = Vec::new();
            let mut finish_reason;

            while let Some(ev) = stream.next().await {
                match ev {
                    Ok(ChatEvent::TextDelta(d)) => {
                        text_buf.push_str(&d);
                        let _ = events.send(EngineEvent::TextDelta(d));
                    }
                    Ok(ChatEvent::ToolCall(c)) => tool_calls.push(c),
                    Ok(ChatEvent::Usage {
                        input_tokens,
                        output_tokens,
                    }) => {
                        let _ = events.send(EngineEvent::Usage {
                            input: input_tokens,
                            output: output_tokens,
                        });
                    }
                    Ok(ChatEvent::Finish { reason }) => finish_reason = reason,
                    Err(e) => {
                        let _ = events.send(EngineEvent::Error(e.to_string()));
                        return Err(e);
                    }
                }
            }

            // Build the assistant message for history.
            let mut blocks: Vec<ContentBlock> = Vec::new();
            if !text_buf.is_empty() {
                blocks.push(ContentBlock::text(text_buf.clone()));
            }
            for c in &tool_calls {
                blocks.push(ContentBlock::ToolUse {
                    id: c.id.clone(),
                    name: c.name.clone(),
                    input: c.arguments.clone(),
                });
            }
            if !blocks.is_empty() {
                conv.messages.push(Message {
                    role: Role::Assistant,
                    content: blocks,
                    tool_call_id: None,
                    name: None,
                });
            }

            if tool_calls.is_empty() {
                final_text = text_buf;
                let _ = events.send(EngineEvent::AssistantMessage(final_text.clone()));
                let _ = events.send(EngineEvent::TurnComplete);
                return Ok(final_text);
            }

            // Execute tool calls sequentially (deterministic, safer).
            for call in &tool_calls {
                let inv = ToolInvocation {
                    id: call.id.clone(),
                    name: call.name.clone(),
                    arguments: call.arguments.clone(),
                };
                let summary = tool_summary(&inv);
                let _ = events.send(EngineEvent::ToolStart {
                    name: inv.name.clone(),
                    summary: summary.clone(),
                });
                let output = tools::dispatch(&self.tool_ctx, &inv).await;
                let ok = !output.is_error;
                let out_summary = output_summary(&output);
                let _ = events.send(EngineEvent::ToolEnd {
                    name: inv.name.clone(),
                    ok,
                    summary: out_summary,
                });
                conv.messages.push(Message::tool_result(
                    &call.id,
                    &output.content,
                    output.is_error,
                ));
            }
            let _ = finish_reason;
        }
        Err(ChimpError::Internal(
            "max tool iterations reached; stopping turn".into(),
        ))
    }

    fn build_request(&self, conv: &Conversation) -> ChatRequest {
        let mut messages = Vec::new();
        // System prompt first.
        messages.push(Message::system(&self.system_prompt));
        // Attach referenced files content already merged into user messages
        // by the caller; here we pass history through.
        messages.extend(conv.messages.iter().cloned());
        let tools = if self.capabilities.tools {
            tools::tool_specs(self.tool_ctx.firecrawl.is_some())
        } else {
            Vec::new()
        };
        ChatRequest {
            model: self.model_id.clone(),
            messages,
            tools,
            max_tokens: None,
            temperature: None,
            system: Some(self.system_prompt.clone()),
        }
    }

    /// Non-streaming single completion (used by /compact and doctor).
    pub async fn complete(&self, prompt: &str) -> Result<String> {
        let req = ChatRequest {
            model: self.model_id.clone(),
            messages: vec![
                Message::system(&self.system_prompt),
                Message::user_text(prompt),
            ],
            tools: Vec::new(),
            max_tokens: Some(2048),
            temperature: Some(0.2),
            system: None,
        };
        let (_t, calls, _u) =
            providers::collect_stream(self.provider.chat_stream(req).await?).await?;
        if !calls.is_empty() {
            return Err(ChimpError::Internal(
                "unexpected tool call in completion".into(),
            ));
        }
        Ok(_t)
    }
}

fn tool_summary(inv: &ToolInvocation) -> String {
    let get = |k: &str| inv.arguments.get(k).and_then(|v| v.as_str()).unwrap_or("");
    match inv.name.as_str() {
        "read_file" | "write_file" | "edit_file" | "delete_path" => get("path").to_string(),
        "list_dir" => get("path").to_string(),
        "search_files" => get("pattern").to_string(),
        "run_command" => get("command").chars().take(80).collect(),
        "web_search" => get("query").to_string(),
        "scrape_url" => get("url").to_string(),
        _ => String::new(),
    }
}

fn output_summary(out: &ToolOutput) -> String {
    let first = out.content.lines().next().unwrap_or("");
    first.chars().take(100).collect()
}

fn build_system_prompt(config: &ChimpConfig, workspace: &std::path::Path) -> String {
    let ws = workspace.display();
    let mut p = String::new();
    p.push_str(&format!(
        "You are ChimpChat, a terminal AI agent. Your working directory is {ws}. \
         You can read, create, and edit files; run terminal commands; and search the web when configured. \
         Use the provided tools to perform real work. Always confirm destructive actions are approved by the permission system — \
         never attempt to bypass it. When you use web_search or scrape_url results, cite sources by URL. \
         Be concise. Prefer edit_file over rewriting whole files."
    ));
    if config.firecrawl.is_some() {
        p.push_str(" Web research is available via Firecrawl.");
    }
    p
}

/// Estimate token usage roughly (4 chars/token) for context display.
pub fn estimate_tokens(messages: &[Message]) -> usize {
    let chars: usize = messages
        .iter()
        .map(|m| serde_json::to_string(m).map(|s| s.len()).unwrap_or(0))
        .sum();
    chars / 4
}

/// Build a provider-neutral JSON schema helper.
pub fn schema_object(properties: Value, required: &[&str]) -> Value {
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
    })
}
