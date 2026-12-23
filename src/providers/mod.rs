//! Provider abstraction: a neutral message model plus a streaming chat
//! interface implemented by OpenAI(-compatible), Gemini, and Anthropic.

pub mod anthropic;
pub mod gemini;
pub mod openai_compat;

use crate::config::ModelConfig;
use crate::credentials;
use crate::errors::{ChimpError, Result};
use async_trait::async_trait;
use futures::Stream;
use serde::{Deserialize, Serialize};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Clone, Default)]
pub struct Capabilities {
    pub tools: bool,
    pub streaming: bool,
    pub vision: bool,
}

/// A single piece of message content.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ContentBlock {
    Text {
        text: String,
    },
    ToolUse {
        id: String,
        name: String,
        input: serde_json::Value,
    },
    ToolResult {
        tool_use_id: String,
        content: String,
        is_error: bool,
    },
}

impl ContentBlock {
    pub fn text(s: impl Into<String>) -> Self {
        ContentBlock::Text { text: s.into() }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    System,
    User,
    Assistant,
    Tool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    pub role: Role,
    pub content: Vec<ContentBlock>,
    /// For Tool role: the id of the tool call this responds to.
    #[serde(default)]
    pub tool_call_id: Option<String>,
    /// For Assistant role: provider-specific name (e.g. Gemini function name).
    #[serde(default)]
    pub name: Option<String>,
}

impl Message {
    pub fn user_text(text: impl Into<String>) -> Self {
        Message {
            role: Role::User,
            content: vec![ContentBlock::text(text)],
            tool_call_id: None,
            name: None,
        }
    }

    pub fn system(text: impl Into<String>) -> Self {
        Message {
            role: Role::System,
            content: vec![ContentBlock::text(text)],
            tool_call_id: None,
            name: None,
        }
    }

    pub fn assistant_text(text: impl Into<String>) -> Self {
        Message {
            role: Role::Assistant,
            content: vec![ContentBlock::text(text)],
            tool_call_id: None,
            name: None,
        }
    }

    pub fn tool_result(
        tool_use_id: impl Into<String>,
        content: impl Into<String>,
        is_error: bool,
    ) -> Self {
        Message {
            role: Role::Tool,
            content: vec![ContentBlock::ToolResult {
                tool_use_id: tool_use_id.into(),
                content: content.into(),
                is_error,
            }],
            tool_call_id: None,
            name: None,
        }
    }

    pub fn text_content(&self) -> String {
        self.content
            .iter()
            .filter_map(|b| match b {
                ContentBlock::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// JSON schema for a tool exposed to the model.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub parameters: serde_json::Value,
}

#[derive(Debug, Clone)]
pub struct ChatRequest {
    pub model: String,
    pub messages: Vec<Message>,
    pub tools: Vec<ToolSpec>,
    pub max_tokens: Option<u32>,
    pub temperature: Option<f32>,
    /// System prompt override (providers that support a separate system
    /// channel use it; others prepend it as a message).
    pub system: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ToolCallEvent {
    pub id: String,
    pub name: String,
    pub arguments: serde_json::Value,
}

#[derive(Debug, Clone)]
pub enum ChatEvent {
    TextDelta(String),
    /// A complete tool call (arguments already parsed as JSON).
    ToolCall(ToolCallEvent),
    Usage {
        input_tokens: u64,
        output_tokens: u64,
    },
    /// Stream finished. `reason` is provider-specific ("stop", "tool_calls", ...).
    Finish {
        reason: String,
    },
}

pub type ChatStream = Pin<Box<dyn Stream<Item = Result<ChatEvent>> + Send>>;

#[async_trait]
pub trait Provider: Send + Sync {
    fn name(&self) -> &str;
    fn kind_label(&self) -> &'static str;
    fn capabilities(&self) -> Capabilities;
    async fn chat_stream(&self, req: ChatRequest) -> Result<ChatStream>;
}

/// Shared HTTP client builder honoring provider timeouts.
pub struct HttpClient {
    pub client: reqwest::Client,
    pub timeout: Duration,
}

impl HttpClient {
    pub fn new(timeout_secs: u64) -> Result<Self> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(timeout_secs))
            .connect_timeout(Duration::from_secs(15))
            .user_agent(concat!("chimpchat/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| ChimpError::Network(e.to_string()))?;
        Ok(Self {
            client,
            timeout: Duration::from_secs(timeout_secs),
        })
    }
}

/// Resolve `${VAR}` placeholders in header values.
pub fn expand_env_vars(value: &str) -> String {
    let mut out = value.to_string();
    for (k, v) in std::env::vars() {
        out = out.replace(&format!("${{{k}}}"), &v);
    }
    out
}

/// Build the concrete provider for a model config entry.
pub fn build_provider(
    app_config: &crate::config::ChimpConfig,
    model: &ModelConfig,
) -> Result<Arc<dyn Provider>> {
    let pc = app_config
        .provider_by_name(&model.provider)
        .ok_or_else(|| {
            ChimpError::Config(format!(
                "model '{}' references unknown provider '{}'",
                model.name, model.provider
            ))
        })?;
    let api_key = credentials::resolve_credential(
        pc.credential.as_deref(),
        &pc.env_vars,
    )?
    .ok_or_else(|| {
        ChimpError::Auth(format!(
            "no credential found for provider '{}' (configure one with /config or set the documented env var)",
            pc.name
        ))
    })?;

    let base_url = pc.resolved_base_url();
    crate::config::validate_endpoint_url(&base_url)?;
    let timeout = pc.timeout_secs.unwrap_or(120);
    let http = HttpClient::new(timeout)?;

    let provider: Arc<dyn Provider> = match pc.kind {
        crate::config::ProviderKind::OpenAi | crate::config::ProviderKind::OpenAiCompatible => {
            Arc::new(openai_compat::OpenAiCompatProvider::new(
                pc.name.clone(),
                pc.kind.clone(),
                base_url,
                api_key,
                pc.headers.clone(),
                http,
                pc.no_stream,
                model.capabilities.streaming,
            ))
        }
        crate::config::ProviderKind::Gemini => Arc::new(gemini::GeminiProvider::new(
            pc.name.clone(),
            base_url,
            api_key,
            pc.headers.clone(),
            http,
        )),
        crate::config::ProviderKind::Anthropic => Arc::new(anthropic::AnthropicProvider::new(
            pc.name.clone(),
            base_url,
            api_key,
            pc.headers.clone(),
            http,
        )),
    };
    Ok(provider)
}

/// Convenience: collect a whole stream into (text, tool_calls, usage).
pub async fn collect_stream(
    mut stream: ChatStream,
) -> Result<(String, Vec<ToolCallEvent>, Option<(u64, u64)>)> {
    use futures::StreamExt;
    let mut text = String::new();
    let mut calls = Vec::new();
    let mut usage = None;
    while let Some(ev) = stream.next().await {
        match ev? {
            ChatEvent::TextDelta(d) => text.push_str(&d),
            ChatEvent::ToolCall(c) => calls.push(c),
            ChatEvent::Usage {
                input_tokens,
                output_tokens,
            } => usage = Some((input_tokens, output_tokens)),
            ChatEvent::Finish { .. } => {}
        }
    }
    Ok((text, calls, usage))
}
