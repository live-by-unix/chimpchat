//! Persistent conversation storage (JSON Lines under
//! <config_dir>/conversations/).

use crate::errors::{ChimpError, Result};
use crate::providers::Message;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversationMeta {
    pub id: String,
    pub title: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub message_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Conversation {
    pub meta: ConversationMeta,
    pub messages: Vec<Message>,
}

fn conv_dir() -> PathBuf {
    crate::config::config_dir().join("conversations")
}

fn conv_path(id: &str) -> PathBuf {
    // Sanitize id to prevent traversal.
    let safe: String = id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    conv_dir().join(format!("{safe}.jsonl"))
}

pub fn new_conversation(model: Option<&str>) -> Conversation {
    let now = Utc::now();
    Conversation {
        meta: ConversationMeta {
            id: uuid::Uuid::new_v4().to_string(),
            title: String::new(),
            created_at: now,
            updated_at: now,
            model: model.map(|s| s.to_string()),
            message_count: 0,
        },
        messages: Vec::new(),
    }
}

pub fn save(conv: &Conversation) -> Result<()> {
    let dir = conv_dir();
    std::fs::create_dir_all(&dir)
        .map_err(|e| ChimpError::Fs(format!("cannot create {}: {e}", dir.display())))?;
    let path = conv_path(&conv.meta.id);
    let mut out = String::new();
    out.push_str(&serde_json::to_string(&conv.meta).unwrap_or_default());
    out.push('\n');
    for m in &conv.messages {
        out.push_str(&serde_json::to_string(m).unwrap_or_default());
        out.push('\n');
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, out).map_err(|e| ChimpError::Fs(e.to_string()))?;
    std::fs::rename(&tmp, &path).map_err(|e| ChimpError::Fs(e.to_string()))?;
    Ok(())
}

pub fn load(id: &str) -> Result<Conversation> {
    let path = conv_path(id);
    if !path.exists() {
        return Err(ChimpError::InvalidInput(format!(
            "conversation '{id}' not found"
        )));
    }
    let text = std::fs::read_to_string(&path)
        .map_err(|e| ChimpError::Fs(format!("cannot read {}: {e}", path.display())))?;
    let mut lines = text.lines();
    let meta_line = lines
        .next()
        .ok_or_else(|| ChimpError::Fs("empty conversation file".into()))?;
    let meta: ConversationMeta = serde_json::from_str(meta_line)
        .map_err(|e| ChimpError::Fs(format!("bad conversation header: {e}")))?;
    let mut messages = Vec::new();
    for line in lines {
        if line.trim().is_empty() {
            continue;
        }
        match serde_json::from_str::<Message>(line) {
            Ok(m) => messages.push(m),
            Err(e) => {
                tracing::warn!("skipping malformed message in {}: {e}", path.display())
            }
        }
    }
    Ok(Conversation { meta, messages })
}

pub fn list() -> Result<Vec<ConversationMeta>> {
    let dir = conv_dir();
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for e in std::fs::read_dir(&dir).map_err(|e| ChimpError::Fs(e.to_string()))? {
        let e = e.map_err(|e| ChimpError::Fs(e.to_string()))?;
        let p = e.path();
        if p.extension().and_then(|x| x.to_str()) != Some("jsonl") {
            continue;
        }
        if let Ok(text) = std::fs::read_to_string(&p) {
            if let Some(first) = text.lines().next() {
                if let Ok(meta) = serde_json::from_str::<ConversationMeta>(first) {
                    out.push(meta);
                }
            }
        }
    }
    out.sort_by_key(|m| std::cmp::Reverse(m.updated_at));
    Ok(out)
}

pub fn delete(id: &str) -> Result<()> {
    let path = conv_path(id);
    if path.exists() {
        std::fs::remove_file(&path).map_err(|e| ChimpError::Fs(e.to_string()))?;
    }
    Ok(())
}

/// Derive a title from the first user message.
pub fn auto_title(conv: &mut Conversation) {
    if !conv.meta.title.is_empty() {
        return;
    }
    for m in &conv.messages {
        if m.role == crate::providers::Role::User {
            let t = m.text_content();
            let t = t.trim();
            if !t.is_empty() {
                conv.meta.title = t.chars().take(60).collect();
                return;
            }
        }
    }
}

/// Render a conversation as Markdown for /export.
pub fn to_markdown(conv: &Conversation) -> String {
    let mut out = String::new();
    out.push_str(&format!("# {}\n\n", conv.meta.title));
    out.push_str(&format!(
        "_Exported from ChimpChat · {} · model: {}_\n\n---\n\n",
        conv.meta.updated_at.to_rfc3339(),
        conv.meta.model.as_deref().unwrap_or("unknown")
    ));
    for m in &conv.messages {
        use crate::providers::{ContentBlock, Role};
        match m.role {
            Role::System => {
                out.push_str(&format!("> **system**: {}\n\n", m.text_content()));
            }
            Role::User => {
                for b in &m.content {
                    match b {
                        ContentBlock::Text { text } => {
                            out.push_str(&format!("## User\n\n{text}\n\n"));
                        }
                        ContentBlock::ToolResult { .. } => {}
                        ContentBlock::ToolUse { .. } => {}
                    }
                }
            }
            Role::Assistant => {
                let mut text = String::new();
                let mut tools = Vec::new();
                for b in &m.content {
                    match b {
                        ContentBlock::Text { text: t } => {
                            if !text.is_empty() {
                                text.push('\n');
                            }
                            text.push_str(t);
                        }
                        ContentBlock::ToolUse { name, input, .. } => {
                            tools.push(format!(
                                "`{name}` {}",
                                serde_json::to_string(input).unwrap_or_default()
                            ));
                        }
                        ContentBlock::ToolResult { .. } => {}
                    }
                }
                if !text.is_empty() {
                    out.push_str(&format!("## Assistant\n\n{text}\n\n"));
                }
                let had_tools = !tools.is_empty();
                for t in tools {
                    out.push_str(&format!("- tool call: {t}\n"));
                }
                if had_tools {
                    out.push('\n');
                }
            }
            Role::Tool => {
                for b in &m.content {
                    if let ContentBlock::ToolResult {
                        tool_use_id,
                        content,
                        is_error,
                    } = b
                    {
                        let status = if *is_error { "error" } else { "ok" };
                        out.push_str(&format!(
                            "<details><summary>tool result ({status}, {tool_use_id})</summary>\n\n```\n{}\n```\n\n</details>\n\n",
                            content
                        ));
                    }
                }
            }
        }
    }
    out
}
