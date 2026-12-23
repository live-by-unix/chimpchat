//! Centralized slash-command registry and handlers.

use crate::config::{ApprovalMode, ChimpConfig, ProviderKind};
use crate::conversations::{self, Conversation};
use crate::engine::Engine;
use crate::errors::{ChimpError, Result};
use crate::providers::Role;
use std::path::{Path, PathBuf};

/// A file or directory attached to the conversation via /reference.
#[derive(Debug, Clone)]
pub struct FileRef {
    pub path: PathBuf,
    pub display: String,
    pub is_dir: bool,
    /// Cached text content (files only), refreshed on demand.
    pub content: Option<String>,
    pub size: u64,
}

/// Everything a command handler may touch.
pub struct CommandEnv<'a> {
    pub config: &'a mut ChimpConfig,
    pub config_path: &'a Path,
    pub config_ephemeral: bool,
    pub conv: &'a mut Conversation,
    pub engine: Option<&'a Engine>,
    pub refs: &'a mut Vec<FileRef>,
    pub workspace: &'a Path,
    /// Pending undo snapshots managed by the TUI.
    pub undo_stack: &'a mut Vec<Vec<crate::providers::Message>>,
    pub redo_stack: &'a mut Vec<Vec<crate::providers::Message>>,
    /// Model name override requested by /modelnow etc.
    pub requested_model: &'a mut Option<String>,
    /// When true, /new was requested.
    pub new_conversation_requested: &'a mut bool,
    /// Armed state for /bypass double-confirmation.
    pub bypass_armed: &'a mut bool,
    /// Extra lines the command wants printed verbatim.
    pub output: &'a mut String,
}

fn eng<'a>(env: &'a CommandEnv<'_>) -> Result<&'a Engine> {
    env.engine
        .ok_or_else(|| ChimpError::Config("no model configured".into()))
}

/// Result of running a slash command.
#[derive(Debug)]
pub enum CommandOutcome {
    /// Handled; output already written to env.output.
    Handled,
    /// Not a slash command — caller should treat input as a user message.
    NotACommand,
}

pub struct CommandSpec {
    pub name: &'static str,
    pub usage: &'static str,
    pub description: &'static str,
    pub handler: fn(&mut CommandEnv) -> Result<()>,
}

/// The registry. `/help` is generated from this list.
pub fn registry() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            name: "help",
            usage: "/help",
            description: "Show all commands",
            handler: cmd_help,
        },
        CommandSpec {
            name: "config",
            usage: "/config [show|set KEY VALUE|providers|models]",
            description: "View or edit configuration",
            handler: cmd_config,
        },
        CommandSpec {
            name: "modelnow",
            usage: "/modelnow [name]",
            description: "Switch the active model",
            handler: cmd_modelnow,
        },
        CommandSpec {
            name: "modelconfig",
            usage: "/modelconfig",
            description: "Open the interactive model picker",
            handler: cmd_modelconfig,
        },
        CommandSpec {
            name: "models",
            usage: "/models",
            description: "List configured models",
            handler: cmd_models,
        },
        CommandSpec {
            name: "providers",
            usage: "/providers",
            description: "List configured providers",
            handler: cmd_providers,
        },
        CommandSpec {
            name: "reference",
            usage: "/reference [add|remove|list|clear] [path...]",
            description: "Manage referenced files",
            handler: cmd_reference,
        },
        CommandSpec {
            name: "auto",
            usage: "/auto",
            description: "Toggle automatic approval of permitted operations",
            handler: cmd_auto,
        },
        CommandSpec {
            name: "bypass",
            usage: "/bypass",
            description: "Reduce approval prompts (safety limits still apply)",
            handler: cmd_bypass,
        },
        CommandSpec {
            name: "permissions",
            usage: "/permissions",
            description: "Show permission mode and rules",
            handler: cmd_permissions,
        },
        CommandSpec {
            name: "history",
            usage: "/history",
            description: "Show conversation history",
            handler: cmd_history,
        },
        CommandSpec {
            name: "clear",
            usage: "/clear",
            description: "Clear the transcript view",
            handler: cmd_clear,
        },
        CommandSpec {
            name: "compact",
            usage: "/compact",
            description: "Summarize earlier context",
            handler: cmd_compact,
        },
        CommandSpec {
            name: "tokens",
            usage: "/tokens",
            description: "Show token usage estimate",
            handler: cmd_tokens,
        },
        CommandSpec {
            name: "cost",
            usage: "/cost",
            description: "Show estimated cost",
            handler: cmd_cost,
        },
        CommandSpec {
            name: "tools",
            usage: "/tools",
            description: "List available tools",
            handler: cmd_tools,
        },
        CommandSpec {
            name: "web",
            usage: "/web [on|off|status]",
            description: "Firecrawl web tools status",
            handler: cmd_web,
        },
        CommandSpec {
            name: "files",
            usage: "/files",
            description: "List referenced files",
            handler: cmd_files,
        },
        CommandSpec {
            name: "terminal",
            usage: "/terminal [cwd]",
            description: "Show/set working directory",
            handler: cmd_terminal,
        },
        CommandSpec {
            name: "export",
            usage: "/export [path]",
            description: "Export conversation to Markdown",
            handler: cmd_export,
        },
        CommandSpec {
            name: "theme",
            usage: "/theme [dark|light|claude]",
            description: "Switch color theme",
            handler: cmd_theme,
        },
        CommandSpec {
            name: "doctor",
            usage: "/doctor",
            description: "Run diagnostics",
            handler: cmd_doctor_cmd,
        },
        CommandSpec {
            name: "version",
            usage: "/version",
            description: "Show version",
            handler: cmd_version,
        },
        CommandSpec {
            name: "status",
            usage: "/status",
            description: "Show session status",
            handler: cmd_status,
        },
        CommandSpec {
            name: "reset",
            usage: "/reset",
            description: "Reset conversation context",
            handler: cmd_reset,
        },
        CommandSpec {
            name: "undo",
            usage: "/undo",
            description: "Undo last exchange",
            handler: cmd_undo,
        },
        CommandSpec {
            name: "redo",
            usage: "/redo",
            description: "Redo undone exchange",
            handler: cmd_redo,
        },
        CommandSpec {
            name: "copy",
            usage: "/copy [n]",
            description: "Copy last assistant message",
            handler: cmd_copy,
        },
        CommandSpec {
            name: "new",
            usage: "/new",
            description: "Start a new conversation",
            handler: cmd_new,
        },
        CommandSpec {
            name: "resume",
            usage: "/resume [id|list]",
            description: "Resume a conversation",
            handler: cmd_resume,
        },
        CommandSpec {
            name: "rename",
            usage: "/rename <title>",
            description: "Rename conversation",
            handler: cmd_rename,
        },
        CommandSpec {
            name: "search",
            usage: "/search <query>",
            description: "Search past conversations",
            handler: cmd_search,
        },
        CommandSpec {
            name: "settings",
            usage: "/settings",
            description: "Open settings summary",
            handler: cmd_settings,
        },
        CommandSpec {
            name: "shortcuts",
            usage: "/shortcuts",
            description: "Show keyboard shortcuts",
            handler: cmd_shortcuts,
        },
        CommandSpec {
            name: "feedback",
            usage: "/feedback <text>",
            description: "Send feedback (copies to clipboard/file)",
            handler: cmd_feedback,
        },
        CommandSpec {
            name: "quit",
            usage: "/quit",
            description: "Exit ChimpChat",
            handler: cmd_quit,
        },
        CommandSpec {
            name: "exit",
            usage: "/exit",
            description: "Exit ChimpChat",
            handler: cmd_quit,
        },
    ]
}

fn specs() -> &'static [CommandSpec] {
    // Leak a small static registry — commands are fixed at compile time.
    Box::leak(Box::new(registry().into_boxed_slice()))
}

/// Parse and dispatch a slash command. Returns NotACommand if the input
/// doesn't start with a known command.
pub fn dispatch(input: &str, env: &mut CommandEnv) -> Result<CommandOutcome> {
    let trimmed = input.trim();
    if !trimmed.starts_with('/') {
        return Ok(CommandOutcome::NotACommand);
    }
    let mut parts = trimmed[1..].splitn(2, char::is_whitespace);
    let name = parts.next().unwrap_or("");
    for spec in specs() {
        if spec.name == name {
            (spec.handler)(env).map_err(|e| ChimpError::InvalidInput(format!("/{name}: {e}")))?;
            return Ok(CommandOutcome::Handled);
        }
    }
    // Unknown command: suggest similar.
    let suggestion = suggest(name);
    let msg = if let Some(s) = suggestion {
        format!("unknown command '/{name}'. Did you mean '/{s}'?")
    } else {
        format!("unknown command '/{name}'. Try /help.")
    };
    env.output.push_str(&msg);
    env.output.push('\n');
    Ok(CommandOutcome::Handled)
}

fn suggest(name: &str) -> Option<String> {
    let mut best: Option<(&str, usize)> = None;
    for s in specs() {
        let dist = levenshtein(name, s.name);
        if dist <= 2 && best.map(|(_, d)| dist < d).unwrap_or(true) {
            best = Some((s.name, dist));
        }
    }
    best.map(|(n, _)| n.to_string())
}

fn levenshtein(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            cur.push(
                (prev[j] + usize::from(ca != cb))
                    .min(prev[j + 1] + 1)
                    .min(cur[j] + 1),
            );
        }
        prev = cur;
    }
    prev[b.len()]
}

// ---------- handlers ----------

fn out(env: &mut CommandEnv, s: impl AsRef<str>) {
    env.output.push_str(s.as_ref());
    if !s.as_ref().ends_with('\n') {
        env.output.push('\n');
    }
}

fn cmd_help(env: &mut CommandEnv) -> Result<()> {
    out(env, "ChimpChat commands:\n");
    let mut maxlen = 0;
    for s in specs() {
        maxlen = maxlen.max(s.usage.len());
    }
    for s in specs() {
        out(
            env,
            format!("  {:<width$}  {}", s.usage, s.description, width = maxlen),
        );
    }
    Ok(())
}

fn cmd_config(env: &mut CommandEnv) -> Result<()> {
    let sub = current_args();
    if sub.is_empty() || sub[0] == "show" {
        out(env, format!("config file: {}", env.config_path.display()));
        out(env, format!("models: {}", env.config.models.len()));
        out(env, format!("providers: {}", env.config.providers.len()));
        out(
            env,
            format!(
                "default model: {}",
                env.config.default_model.as_deref().unwrap_or("(none)")
            ),
        );
        out(
            env,
            format!("approval mode: {:?}", env.config.approval_mode),
        );
        out(
            env,
            "use /config set <key> <value> or edit the file directly.",
        );
        return Ok(());
    }
    match sub[0].as_str() {
        "providers" => {
            let lines: Vec<String> = env
                .config
                .providers
                .iter()
                .map(|p| format!("  {} ({:?}) -> {}", p.name, p.kind, p.resolved_base_url()))
                .collect();
            for l in lines {
                out(env, l);
            }
        }
        "models" => {
            let lines: Vec<String> = env
                .config
                .models
                .iter()
                .map(|m| format!("  {} -> {} ({})", m.name, m.model_id, m.provider))
                .collect();
            for l in lines {
                out(env, l);
            }
        }
        "set" => {
            if sub.len() < 3 {
                return Err(ChimpError::InvalidInput(
                    "usage: /config set <key> <value>".into(),
                ));
            }
            let key = sub[1].clone();
            let value = sub[2..].join(" ");
            match key.as_str() {
                "default_model" | "model" => {
                    if env.config.model_by_name(&value).is_none() {
                        return Err(ChimpError::InvalidInput(format!("unknown model '{value}'")));
                    }
                    env.config.default_model = Some(value.clone());
                    *env.requested_model = Some(value.clone());
                }
                "theme" => {
                    env.config.tui.theme = Some(value.clone());
                }
                "approval_mode" | "auto" => {
                    env.config.approval_mode = match value.as_str() {
                        "ask" => ApprovalMode::Ask,
                        "auto" => ApprovalMode::Auto,
                        "bypass" => ApprovalMode::Bypass,
                        _ => {
                            return Err(ChimpError::InvalidInput(
                                "approval_mode must be ask|auto|bypass".into(),
                            ))
                        }
                    };
                }
                _ => {
                    return Err(ChimpError::InvalidInput(format!(
                        "unknown config key '{key}'"
                    )))
                }
            }
            if !env.config_ephemeral {
                crate::config::save(env.config_path, env.config)?;
            }
            out(env, format!("set {key} = {value}"));
        }
        other => {
            return Err(ChimpError::InvalidInput(format!(
                "unknown /config subcommand '{other}'"
            )))
        }
    }
    Ok(())
}

fn cmd_modelnow(env: &mut CommandEnv) -> Result<()> {
    let sub = current_args();
    if sub.is_empty() {
        let cur = env
            .engine
            .map(|e| e.model_name.clone())
            .unwrap_or_else(|| "(none)".into());
        out(env, format!("current model: {cur}"));
        out(env, "usage: /modelnow <name> — see /models");
        return Ok(());
    }
    let name = sub[0].clone();
    if env.config.model_by_name(&name).is_none() {
        return Err(ChimpError::InvalidInput(format!("unknown model '{name}'")));
    }
    *env.requested_model = Some(name);
    out(
        env,
        format!(
            "switching to model '{}'",
            env.requested_model.as_deref().unwrap_or("")
        ),
    );
    Ok(())
}

fn cmd_modelconfig(env: &mut CommandEnv) -> Result<()> {
    if env.config.models.is_empty() {
        out(
            env,
            "no models configured. Add providers/models to .chimpconfig.",
        );
        return Ok(());
    }
    env.output.push_str("__MODEL_PICKER__\n");
    Ok(())
}

fn cmd_models(env: &mut CommandEnv) -> Result<()> {
    if env.config.models.is_empty() {
        out(
            env,
            "no models configured. Add providers/models to .chimpconfig.",
        );
        return Ok(());
    }
    let default = env.config.default_model.clone();
    let lines: Vec<String> = env
        .config
        .models
        .iter()
        .map(|m| {
            let marker = if Some(&m.name) == default.as_ref() {
                "*"
            } else {
                " "
            };
            format!(
                "{marker} {:<24} {:<28} provider={} ctx={}",
                m.name,
                m.model_id,
                m.provider,
                m.context_window
                    .map(|c| c.to_string())
                    .unwrap_or("?".into())
            )
        })
        .collect();
    for l in lines {
        out(env, l);
    }
    Ok(())
}

fn cmd_providers(env: &mut CommandEnv) -> Result<()> {
    if env.config.providers.is_empty() {
        out(env, "no providers configured.");
        return Ok(());
    }
    let lines: Vec<String> = env
        .config
        .providers
        .iter()
        .map(|p| {
            let cred = if p.credential.is_some() {
                "credential set"
            } else {
                "no credential"
            };
            format!(
                "  {} ({:?}) {} — {}",
                p.name,
                p.kind,
                p.resolved_base_url(),
                cred
            )
        })
        .collect();
    for l in lines {
        out(env, l);
    }
    Ok(())
}

fn cmd_reference(env: &mut CommandEnv) -> Result<()> {
    let sub = current_args();
    let action = sub.first().map(String::as_str).unwrap_or("list");
    match action {
        "list" | "ls" => {
            if env.refs.is_empty() {
                out(env, "no referenced files. Use /reference add <path>");
            } else {
                let lines: Vec<String> = env
                    .refs
                    .iter()
                    .map(|r| {
                        format!(
                            "  {} ({} bytes{})",
                            r.display,
                            r.size,
                            if r.is_dir { ", dir" } else { "" }
                        )
                    })
                    .collect();
                for l in lines {
                    out(env, l);
                }
            }
        }
        "clear" => {
            env.refs.clear();
            out(env, "references cleared");
        }
        "remove" | "rm" => {
            if sub.len() < 2 {
                return Err(ChimpError::InvalidInput(
                    "usage: /reference remove <path>".into(),
                ));
            }
            let before = env.refs.len();
            env.refs.retain(|r| r.display != sub[1]);
            out(
                env,
                format!("removed {} reference(s)", before - env.refs.len()),
            );
        }
        _ => {
            let paths: &[String] = if action == "add" { &sub[1..] } else { &sub[..] };
            if paths.is_empty() {
                return Err(ChimpError::InvalidInput(
                    "usage: /reference add <path> [path...]".into(),
                ));
            }
            for p in paths {
                match load_reference(env.workspace, p) {
                    Ok(r) => {
                        out(env, format!("referenced {} ({} bytes)", r.display, r.size));
                        env.refs.push(r);
                    }
                    Err(e) => out(env, format!("cannot reference {p}: {e}")),
                }
            }
        }
    }
    Ok(())
}

fn load_reference(workspace: &Path, path: &str) -> Result<FileRef> {
    let policy_path = crate::paths::PathPolicy::new(workspace, &[], &[])?;
    let (canon, class) = policy_path.classify(path)?;
    if matches!(class, crate::paths::PathClass::Denied) {
        return Err(ChimpError::PermissionDenied("path denied".into()));
    }
    let meta = std::fs::metadata(&canon).map_err(|e| ChimpError::Fs(format!("{e}")))?;
    if meta.is_dir() {
        // Don't recursively read; just record the dir.
        return Ok(FileRef {
            path: canon.clone(),
            display: path.to_string(),
            is_dir: true,
            content: None,
            size: 0,
        });
    }
    if meta.len() > 1024 * 1024 {
        return Err(ChimpError::InvalidInput(
            "file exceeds 1MB reference limit".into(),
        ));
    }
    let bytes = std::fs::read(&canon).map_err(|e| ChimpError::Fs(e.to_string()))?;
    if bytes.iter().take(8192).any(|&b| b == 0) {
        return Err(ChimpError::InvalidInput(
            "binary file cannot be referenced".into(),
        ));
    }
    let content = String::from_utf8_lossy(&bytes).to_string();
    Ok(FileRef {
        path: canon,
        display: path.to_string(),
        is_dir: false,
        content: Some(content),
        size: meta.len(),
    })
}

/// Render all referenced file contents for injection into a user message.
pub fn refs_context(refs: &[FileRef]) -> String {
    if refs.is_empty() {
        return String::new();
    }
    let mut s = String::from("\n\n<referenced_files>\n");
    for r in refs {
        if let Some(c) = &r.content {
            s.push_str(&format!("### {}\n```\n{}\n```\n", r.display, c));
        } else {
            s.push_str(&format!("### {} (directory — not inlined)\n", r.display));
        }
    }
    s.push_str("</referenced_files>\n");
    s
}

fn cmd_auto(env: &mut CommandEnv) -> Result<()> {
    env.config.approval_mode = match env.config.approval_mode {
        ApprovalMode::Ask => ApprovalMode::Auto,
        ApprovalMode::Auto => ApprovalMode::Ask,
        ApprovalMode::Bypass => ApprovalMode::Ask,
    };
    if !env.config_ephemeral {
        crate::config::save(env.config_path, env.config)?;
    }
    out(
        env,
        format!("approval mode: {:?}", env.config.approval_mode),
    );
    Ok(())
}

fn cmd_bypass(env: &mut CommandEnv) -> Result<()> {
    if env.config.approval_mode == ApprovalMode::Bypass {
        env.config.approval_mode = ApprovalMode::Ask;
        *env.bypass_armed = false;
        if !env.config_ephemeral {
            crate::config::save(env.config_path, env.config)?;
        }
        out(env, "approval mode: Ask (bypass disabled)");
        return Ok(());
    }
    if !*env.bypass_armed {
        *env.bypass_armed = true;
        out(
            env,
            "WARNING: Bypass mode reduces approval prompts for permitted \
             operations. Filesystem boundaries, deny rules, and confirmations \
             for destructive or privileged operations remain enforced.\n\
             Run /bypass again within a few seconds to enable it.",
        );
        return Ok(());
    }
    *env.bypass_armed = false;
    env.config.approval_mode = ApprovalMode::Bypass;
    if !env.config_ephemeral {
        crate::config::save(env.config_path, env.config)?;
    }
    out(
        env,
        "approval mode: Bypass (restricted operations still require confirmation)",
    );
    Ok(())
}

fn cmd_permissions(env: &mut CommandEnv) -> Result<()> {
    out(
        env,
        format!("approval mode: {:?}", env.config.approval_mode),
    );
    out(env, format!("workspace: {}", env.workspace.display()));
    let p = env.config.permissions.clone();
    out(
        env,
        format!("auto_approve_writes: {}", p.auto_approve_writes),
    );
    out(env, format!("deny_paths: {:?}", p.deny_paths));
    out(env, format!("deny_commands: {:?}", p.deny_commands));
    out(env, format!("allow_commands: {:?}", p.allow_commands));
    Ok(())
}

fn cmd_history(env: &mut CommandEnv) -> Result<()> {
    if env.conv.messages.is_empty() {
        out(env, "(empty)");
        return Ok(());
    }
    let lines: Vec<String> = env
        .conv
        .messages
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let role = match m.role {
                Role::System => "system",
                Role::User => "user",
                Role::Assistant => "assistant",
                Role::Tool => "tool",
            };
            let text = m.text_content();
            let preview: String = text.chars().take(120).collect();
            format!("{i:>4} {role:<9} {preview}")
        })
        .collect();
    for l in lines {
        out(env, l);
    }
    Ok(())
}

fn cmd_clear(_env: &mut CommandEnv) -> Result<()> {
    // The TUI clears its transcript view; conversation history is kept.
    _env.output.push_str("__CLEAR_TRANSCRIPT__\n");
    Ok(())
}

fn cmd_compact(env: &mut CommandEnv) -> Result<()> {
    // Keep system + last N messages; summarize the rest via the model.
    let msgs = &env.conv.messages;
    if msgs.len() < 12 {
        out(env, "not enough history to compact");
        return Ok(());
    }
    let keep = 8usize;
    let split = msgs.len() - keep;
    let mut digest = String::new();
    for m in &msgs[..split] {
        digest.push_str(&format!("[{:?}] {}\n", m.role, m.text_content()));
    }
    let tail: Vec<crate::providers::Message> = msgs[split..].to_vec();
    let prompt = format!(
        "Summarize this conversation history in <=300 words, preserving key facts, \
         decisions, file paths, and pending tasks. Output only the summary.\n\n{digest}"
    );
    let summary = tokio::task::block_in_place(|| {
        tokio::runtime::Handle::current().block_on(eng(env)?.complete(&prompt))
    })
    .map_err(|e| ChimpError::Provider {
        provider: "engine".into(),
        message: e.to_string(),
    })?;
    let mut new_msgs = vec![crate::providers::Message::system(format!(
        "[compact summary] {summary}"
    ))];
    new_msgs.extend(tail);
    env.conv.messages = new_msgs;
    out(env, format!("compacted {} messages into a summary", split));
    Ok(())
}

fn cmd_tokens(env: &mut CommandEnv) -> Result<()> {
    let est = crate::engine::estimate_tokens(&env.conv.messages);
    let ctx = eng(env)?.context_window.unwrap_or(128_000);
    out(
        env,
        format!(
            "estimated tokens in context: ~{est} / {ctx} ({:.1}%)",
            est as f64 / ctx as f64 * 100.0
        ),
    );
    Ok(())
}

fn cmd_cost(env: &mut CommandEnv) -> Result<()> {
    let est = crate::engine::estimate_tokens(&env.conv.messages);
    let model = env
        .config
        .model_by_name(&eng(env)?.model_name)
        .or_else(|| env.config.default_model_config());
    if let Some(m) = model {
        if let (Some(pi), Some(po)) = (m.price_input_per_mtok, m.price_output_per_mtok) {
            // Rough split: 70% input, 30% output of cumulative usage is
            // unknowable; use current-context estimate as approximation.
            let cost = est as f64 / 1_000_000.0 * (pi * 0.7 + po * 0.3);
            out(
                env,
                format!(
                    "estimated cost so far (approx): ${cost:.4} (model {})",
                    m.name
                ),
            );
        } else {
            out(env, format!("no pricing configured for model '{}'; set price_input_per_mtok/price_output_per_mtok in .chimpconfig", m.name));
        }
    } else {
        out(env, "no model configured");
    }
    Ok(())
}

fn cmd_tools(env: &mut CommandEnv) -> Result<()> {
    for t in crate::tools::tool_specs(eng(env)?.tool_ctx_has_firecrawl()) {
        out(env, format!("  {}", t.name));
    }
    Ok(())
}

fn cmd_web(env: &mut CommandEnv) -> Result<()> {
    let sub = current_args();
    match sub.first().map(String::as_str) {
        Some("status") | None => {
            if eng(env)?.tool_ctx_has_firecrawl() {
                out(
                    env,
                    "Firecrawl: configured (web_search, scrape_url available)",
                );
            } else {
                out(env, "Firecrawl: not configured. Set [firecrawl] api_key_credential or FIRECRAWL_API_KEY.");
            }
        }
        Some("on") | Some("off") => {
            out(env, "web tools are configured via .chimpconfig [firecrawl]; edit the file and restart or reconfigure.");
        }
        _ => {
            return Err(ChimpError::InvalidInput(
                "usage: /web [status|on|off]".into(),
            ))
        }
    }
    Ok(())
}

fn cmd_files(env: &mut CommandEnv) -> Result<()> {
    cmd_reference(env)
}

fn cmd_terminal(env: &mut CommandEnv) -> Result<()> {
    let sub = current_args();
    if sub.is_empty() {
        out(env, format!("workspace: {}", env.workspace.display()));
        return Ok(());
    }
    let p = PathBuf::from(sub[0].as_str());
    if p.is_dir() {
        out(
            env,
            format!("workspace is fixed at launch: {}", env.workspace.display()),
        );
        out(
            env,
            "to change it, restart chimpchat from that directory or set permissions.workspace.",
        );
    } else {
        out(env, format!("not a directory: {}", sub[0]));
    }
    Ok(())
}

fn cmd_export(env: &mut CommandEnv) -> Result<()> {
    let sub = current_args();
    let md = conversations::to_markdown(env.conv);
    if let Some(p) = sub.first() {
        let path = PathBuf::from(p);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| ChimpError::Fs(e.to_string()))?;
        }
        std::fs::write(&path, &md).map_err(|e| ChimpError::Fs(e.to_string()))?;
        out(env, format!("exported to {}", path.display()));
    } else {
        let dir = crate::config::config_dir().join("exports");
        std::fs::create_dir_all(&dir).map_err(|e| ChimpError::Fs(e.to_string()))?;
        let path = dir.join(format!("{}.md", env.conv.meta.id));
        std::fs::write(&path, &md).map_err(|e| ChimpError::Fs(e.to_string()))?;
        out(env, format!("exported to {}", path.display()));
    }
    Ok(())
}

fn cmd_theme(env: &mut CommandEnv) -> Result<()> {
    let sub = current_args();
    match sub.first().map(String::as_str) {
        Some("dark") | Some("light") | Some("claude") => {
            env.config.tui.theme = Some(sub[0].to_string());
            if !env.config_ephemeral {
                crate::config::save(env.config_path, env.config)?;
            }
            out(env, format!("theme: {}", sub[0]));
            env.output.push_str("__THEME_CHANGED__\n");
        }
        _ => {
            out(
                env,
                format!(
                    "current theme: {}",
                    env.config.tui.theme.as_deref().unwrap_or("claude")
                ),
            );
            out(env, "usage: /theme [dark|light|claude]");
        }
    }
    Ok(())
}

fn cmd_doctor_cmd(env: &mut CommandEnv) -> Result<()> {
    let cfg = env.config.clone();
    let path = env.config_path.to_path_buf();
    let ephemeral = env.config_ephemeral;
    let report = tokio::task::block_in_place(|| {
        tokio::runtime::Handle::current()
            .block_on(crate::doctor::run_doctor(&cfg, &path, ephemeral, false))
    });
    out(env, report.to_text());
    Ok(())
}

fn cmd_version(env: &mut CommandEnv) -> Result<()> {
    out(env, format!("chimpchat {}", crate::VERSION));
    Ok(())
}

fn cmd_status(env: &mut CommandEnv) -> Result<()> {
    out(
        env,
        format!("model: {} ({})", eng(env)?.model_name, eng(env)?.model_id),
    );
    out(
        env,
        format!(
            "provider capabilities: tools={} streaming={}",
            eng(env)?.capabilities.tools,
            eng(env)?.capabilities.streaming
        ),
    );
    out(
        env,
        format!("approval mode: {:?}", env.config.approval_mode),
    );
    out(
        env,
        format!(
            "conversation: {} ({} messages)",
            env.conv.meta.id,
            env.conv.messages.len()
        ),
    );
    out(env, format!("workspace: {}", env.workspace.display()));
    out(
        env,
        format!(
            "firecrawl: {}",
            if eng(env)?.tool_ctx_has_firecrawl() {
                "configured"
            } else {
                "not configured"
            }
        ),
    );
    Ok(())
}

fn cmd_reset(env: &mut CommandEnv) -> Result<()> {
    env.conv.messages.clear();
    env.undo_stack.clear();
    env.redo_stack.clear();
    out(
        env,
        "conversation context reset (history file kept; use /new for a fresh conversation)",
    );
    Ok(())
}

fn cmd_undo(env: &mut CommandEnv) -> Result<()> {
    // Snapshot model: the TUI pushes a snapshot before each user turn.
    // Undo restores the most recent snapshot.
    if let Some(snap) = env.undo_stack.pop() {
        env.redo_stack.push(env.conv.messages.clone());
        env.conv.messages = snap;
        out(env, "undone last exchange");
    } else {
        out(env, "nothing to undo");
    }
    Ok(())
}

fn cmd_redo(env: &mut CommandEnv) -> Result<()> {
    if let Some(snap) = env.redo_stack.pop() {
        env.undo_stack.push(env.conv.messages.clone());
        env.conv.messages = snap;
        out(env, "redone");
    } else {
        out(env, "nothing to redo");
    }
    Ok(())
}

fn cmd_copy(env: &mut CommandEnv) -> Result<()> {
    // Find last assistant text.
    let text = env
        .conv
        .messages
        .iter()
        .rev()
        .find(|m| m.role == Role::Assistant)
        .map(|m| m.text_content())
        .unwrap_or_default();
    if text.is_empty() {
        out(env, "nothing to copy");
        return Ok(());
    }
    // Try platform clipboard, else write to a file and say so.
    let copied = copy_to_clipboard(&text);
    if copied {
        out(env, "copied last assistant message to clipboard");
    } else {
        let dir = crate::config::config_dir().join("exports");
        std::fs::create_dir_all(&dir).map_err(|e| ChimpError::Fs(e.to_string()))?;
        let path = dir.join("last-message.txt");
        std::fs::write(&path, &text).map_err(|e| ChimpError::Fs(e.to_string()))?;
        out(
            env,
            format!("clipboard unavailable; wrote to {}", path.display()),
        );
    }
    Ok(())
}

fn copy_to_clipboard(text: &str) -> bool {
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("pbcopy")
            .stdin(std::process::Stdio::piped())
            .spawn()
            .and_then(|mut c| {
                use std::io::Write;
                if let Some(mut stdin) = c.stdin.take() {
                    let _ = stdin.write_all(text.as_bytes());
                }
                c.wait()
            })
            .map(|s| s.success())
            .unwrap_or(false)
    }
    #[cfg(target_os = "windows")]
    {
        // clip.exe reads stdin.
        use std::io::Write;
        let mut child = match std::process::Command::new("clip")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
        {
            Ok(c) => c,
            Err(_) => return false,
        };
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(text.as_bytes());
        }
        child.wait().map(|s| s.success()).unwrap_or(false)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        for prog in ["wl-copy", "xclip", "xsel"] {
            let args: Vec<String> = if prog == "xclip" {
                vec!["-selection".to_string(), "clipboard".to_string()]
            } else if prog == "xsel" {
                vec!["--clipboard".to_string(), "--input".to_string()]
            } else {
                Vec::new()
            };
            let ok = std::process::Command::new(prog)
                .args(&args)
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .and_then(|mut c| {
                    use std::io::Write;
                    if let Some(mut stdin) = c.stdin.take() {
                        let _ = stdin.write_all(text.as_bytes());
                    }
                    c.wait()
                })
                .map(|s| s.success())
                .unwrap_or(false);
            if ok {
                return true;
            }
        }
        false
    }
}

fn cmd_new(env: &mut CommandEnv) -> Result<()> {
    *env.new_conversation_requested = true;
    out(env, "starting a new conversation");
    Ok(())
}

fn cmd_resume(env: &mut CommandEnv) -> Result<()> {
    let sub = current_args();
    let metas = conversations::list()?;
    if metas.is_empty() {
        out(env, "no saved conversations");
        return Ok(());
    }
    if sub.is_empty() || sub[0] == "list" {
        for m in metas.iter().take(20) {
            out(
                env,
                format!(
                    "  {}  {}  ({} msgs, {})",
                    &m.id[..8.min(m.id.len())],
                    m.title,
                    m.message_count,
                    m.updated_at.format("%Y-%m-%d %H:%M")
                ),
            );
        }
        out(env, "use /resume <id-prefix> to load one");
        return Ok(());
    }
    let prefix = sub[0].clone();
    let found = metas.iter().find(|m| m.id.starts_with(prefix.as_str()));
    match found {
        Some(meta) => {
            let conv = conversations::load(&meta.id)?;
            let n = conv.messages.len();
            *env.conv = conv;
            out(
                env,
                format!("resumed conversation {} ({} messages)", meta.id, n),
            );
        }
        None => out(env, format!("no conversation matching '{prefix}'")),
    }
    Ok(())
}

fn cmd_rename(env: &mut CommandEnv) -> Result<()> {
    let sub = current_args();
    if sub.is_empty() {
        out(env, format!("title: {}", env.conv.meta.title));
        out(env, "usage: /rename <new title>");
        return Ok(());
    }
    let title = sub.join(" ");
    env.conv.meta.title = title.clone();
    conversations::save(env.conv)?;
    out(env, format!("renamed to '{title}'"));
    Ok(())
}

fn cmd_search(env: &mut CommandEnv) -> Result<()> {
    let sub = current_args();
    if sub.is_empty() {
        return Err(ChimpError::InvalidInput("usage: /search <query>".into()));
    }
    let query = sub.join(" ").to_lowercase();
    let metas = conversations::list()?;
    let mut hits = 0;
    for m in metas.iter().take(50) {
        if m.title.to_lowercase().contains(&query) {
            out(
                env,
                format!("  {}  {}", &m.id[..8.min(m.id.len())], m.title),
            );
            hits += 1;
        }
    }
    if hits == 0 {
        out(env, "no matching conversations");
    }
    Ok(())
}

fn cmd_settings(env: &mut CommandEnv) -> Result<()> {
    cmd_config(env)
}

fn cmd_shortcuts(_env: &mut CommandEnv) -> Result<()> {
    let text = "Keyboard shortcuts:\n\
                 \x20 Enter            send message\n\
                 \x20 Alt+Enter/Ctrl+J  newline in input\n\
                 \x20 Up/Down          input history\n\
                 \x20 PageUp/PageDown  scroll transcript\n\
                 \x20 Ctrl+L           clear transcript view\n\
                 \x20 Ctrl+C           cancel running turn / quit\n\
                 \x20 Tab              autocomplete slash commands\n\
                 \x20 Esc              close dialogs\n\
                 \x20 /help            list all commands";
    _env.output.push_str(text);
    _env.output.push('\n');
    Ok(())
}

fn cmd_feedback(env: &mut CommandEnv) -> Result<()> {
    let sub = current_args();
    let text = if sub.is_empty() {
        "(no feedback text provided)".to_string()
    } else {
        format!(
            "ChimpChat feedback (v{}):\n{}\n\nmodel: {}\nworkspace: {}",
            crate::VERSION,
            sub.join(" "),
            eng(env)?.model_name,
            env.workspace.display()
        )
    };
    if copy_to_clipboard(&text) {
        out(
            env,
            "feedback copied to clipboard — paste it into a GitHub issue",
        );
    } else {
        let path = env.workspace.join("chimpchat-feedback.txt");
        std::fs::write(&path, &text).map_err(|e| ChimpError::Fs(e.to_string()))?;
        out(
            env,
            format!(
                "clipboard unavailable; wrote feedback to {}",
                path.display()
            ),
        );
    }
    Ok(())
}

/// /quit and /exit set this flag; the TUI checks it after dispatch.
fn cmd_quit(env: &mut CommandEnv) -> Result<()> {
    env.output.push_str("__QUIT__\n");
    Ok(())
}

// Thread-local for passing args to handlers (dispatch sets it).
thread_local! {
    static CURRENT_ARGS: std::cell::RefCell<Vec<String>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

fn set_args(args: Vec<String>) {
    CURRENT_ARGS.with(|c| {
        *c.borrow_mut() = args;
    });
}

fn current_args() -> Vec<String> {
    CURRENT_ARGS.with(|c| c.borrow().clone())
}

/// Public entry: parse input, stash args, dispatch.
pub fn run(input: &str, env: &mut CommandEnv) -> Result<CommandOutcome> {
    let trimmed = input.trim();
    if !trimmed.starts_with('/') {
        return Ok(CommandOutcome::NotACommand);
    }
    let mut parts = trimmed[1..].splitn(2, char::is_whitespace);
    let _name = parts.next().unwrap_or("");
    let rest = parts.next().unwrap_or("").trim();
    let args: Vec<String> = if rest.is_empty() {
        Vec::new()
    } else {
        shell_words::split(rest)
            .unwrap_or_else(|_| rest.split_whitespace().map(|s| s.to_string()).collect())
    };
    set_args(args);
    dispatch(input, env)
}

// Keep ProviderKind import used (docs/examples).
#[allow(dead_code)]
fn _kind_label(k: ProviderKind) -> &'static str {
    k.label()
}
