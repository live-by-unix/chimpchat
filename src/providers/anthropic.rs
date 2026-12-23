//! Anthropic Claude provider (Messages API, streaming SSE).

use super::{
    expand_env_vars, Capabilities, ChatEvent, ChatRequest, ChatStream, ContentBlock, HttpClient,
    Provider, Role, ToolCallEvent, ToolSpec,
};
use crate::errors::{ChimpError, Result};
use async_trait::async_trait;
use futures::StreamExt;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

const ANTHROPIC_VERSION: &str = "2023-06-01";

pub struct AnthropicProvider {
    name: String,
    base_url: String,
    api_key: String,
    headers: Vec<(String, String)>,
    http: HttpClient,
}

struct ToolBlock {
    id: String,
    name: String,
    json_buf: String,
}

struct StreamState {
    buf: String,
    // content block index -> accumulating tool call
    blocks: HashMap<usize, ToolBlock>,
    block_kind: HashMap<usize, String>, // "text" | "tool_use" | "other"
    input_tokens: u64,
    saw_message_stop: bool,
}

impl AnthropicProvider {
    pub fn new(
        name: String,
        base_url: String,
        api_key: String,
        headers: Vec<(String, String)>,
        http: HttpClient,
    ) -> Self {
        Self {
            name,
            base_url: base_url.trim_end_matches('/').to_string(),
            api_key,
            headers,
            http,
        }
    }

    fn convert_messages(req: &ChatRequest) -> Vec<Value> {
        let mut out: Vec<Value> = Vec::new();
        for m in &req.messages {
            match m.role {
                Role::System => continue, // handled via `system` field
                Role::User => {
                    let mut blocks: Vec<Value> = Vec::new();
                    for b in &m.content {
                        match b {
                            ContentBlock::Text { text } => {
                                blocks.push(json!({"type": "text", "text": text}))
                            }
                            ContentBlock::ToolResult {
                                tool_use_id,
                                content,
                                is_error,
                            } => {
                                // Anthropic represents tool results as user
                                // messages with tool_result blocks.
                                out.push(json!({
                                    "role": "user",
                                    "content": [{
                                        "type": "tool_result",
                                        "tool_use_id": tool_use_id,
                                        "content": content,
                                        "is_error": is_error,
                                    }],
                                }));
                            }
                            ContentBlock::ToolUse { .. } => {}
                        }
                    }
                    if !blocks.is_empty() {
                        out.push(json!({"role": "user", "content": blocks}));
                    }
                }
                Role::Assistant => {
                    let mut blocks: Vec<Value> = Vec::new();
                    for b in &m.content {
                        match b {
                            ContentBlock::Text { text } => {
                                blocks.push(json!({"type": "text", "text": text}))
                            }
                            ContentBlock::ToolUse { id, name, input } => {
                                blocks.push(json!({
                                    "type": "tool_use",
                                    "id": id,
                                    "name": name,
                                    "input": input,
                                }));
                            }
                            ContentBlock::ToolResult { .. } => {}
                        }
                    }
                    if !blocks.is_empty() {
                        out.push(json!({"role": "assistant", "content": blocks}));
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
                            out.push(json!({
                                "role": "user",
                                "content": [{
                                    "type": "tool_result",
                                    "tool_use_id": tool_use_id,
                                    "content": content,
                                    "is_error": is_error,
                                }],
                            }));
                        }
                    }
                }
            }
        }
        out
    }

    fn convert_tools(tools: &[ToolSpec]) -> Vec<Value> {
        tools
            .iter()
            .map(|t| {
                json!({
                    "name": t.name,
                    "description": t.description,
                    "input_schema": t.parameters,
                })
            })
            .collect()
    }
}

#[async_trait]
impl Provider for AnthropicProvider {
    fn name(&self) -> &str {
        &self.name
    }
    fn kind_label(&self) -> &'static str {
        "anthropic"
    }
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            tools: true,
            streaming: true,
            vision: true,
        }
    }

    async fn chat_stream(&self, req: ChatRequest) -> Result<ChatStream> {
        let system = req
            .system
            .clone()
            .or_else(|| {
                req.messages
                    .iter()
                    .find(|m| m.role == Role::System)
                    .map(|m| m.text_content())
            })
            .filter(|s| !s.is_empty());

        let mut body = json!({
            "model": req.model,
            "max_tokens": req.max_tokens.unwrap_or(8192),
            "messages": Self::convert_messages(&req),
            "stream": true,
        });
        if let Some(s) = system {
            body["system"] = json!(s);
        }
        if !req.tools.is_empty() {
            body["tools"] = json!(Self::convert_tools(&req.tools));
        }
        if let Some(t) = req.temperature {
            body["temperature"] = json!(t);
        }

        let mut rb = self
            .http
            .client
            .post(format!("{}/v1/messages", self.base_url))
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", ANTHROPIC_VERSION)
            .header("content-type", "application/json")
            .json(&body);
        for (k, v) in &self.headers {
            rb = rb.header(k.as_str(), expand_env_vars(v));
        }

        let resp = rb.send().await.map_err(|e| {
            if e.is_timeout() {
                ChimpError::Timeout(std::time::Duration::from_secs(120))
            } else {
                ChimpError::provider(&self.name, e.to_string())
            }
        })?;

        let status = resp.status();
        if !status.is_success() {
            let text = resp.text().await.unwrap_or_default();
            return Err(super::openai_compat::map_http_error(
                &self.name,
                status.as_u16(),
                &text,
            ));
        }

        Ok(Box::pin(sse_events(resp.bytes_stream(), self.name.clone())))
    }
}

fn sse_events(
    byte_stream: impl futures::Stream<Item = reqwest::Result<bytes::Bytes>> + Send + 'static,
    provider_name: String,
) -> ChatStream {
    let state = Arc::new(Mutex::new(StreamState {
        buf: String::new(),
        blocks: HashMap::new(),
        block_kind: HashMap::new(),
        input_tokens: 0,
        saw_message_stop: false,
    }));
    let pname = provider_name.clone();
    let state_for_chain = state.clone();

    let events = byte_stream
        .map(move |chunk| {
            chunk.map_err(|e| {
                if e.is_timeout() {
                    ChimpError::Timeout(std::time::Duration::from_secs(120))
                } else {
                    ChimpError::provider(&pname, e.to_string())
                }
            })
        })
        .flat_map(move |res| {
            let mut out: Vec<Result<ChatEvent>> = Vec::new();
            let frames: Vec<String> = match res {
                Ok(bytes) => {
                    let text = String::from_utf8_lossy(&bytes).to_string();
                    let mut st = state.lock().unwrap();
                    st.buf.push_str(&text);
                    let mut frames = Vec::new();
                    while let Some(pos) = st.buf.find("\n\n") {
                        let frame = st.buf[..pos].to_string();
                        st.buf.drain(..pos + 2);
                        for line in frame.lines() {
                            if let Some(data) = line.strip_prefix("data:") {
                                let data = data.trim();
                                if !data.is_empty() {
                                    frames.push(data.to_string());
                                }
                            }
                        }
                    }
                    frames
                }
                Err(e) => {
                    out.push(Err(e));
                    Vec::new()
                }
            };

            for data in frames {
                let v: Value = match serde_json::from_str(&data) {
                    Ok(v) => v,
                    Err(_) => continue,
                };
                let ty = v.get("type").and_then(|t| t.as_str()).unwrap_or("");
                match ty {
                    "message_start" => {
                        let mut st = state.lock().unwrap();
                        if let Some(u) = v.pointer("/message/usage") {
                            st.input_tokens =
                                u.get("input_tokens").and_then(|x| x.as_u64()).unwrap_or(0);
                        }
                    }
                    "content_block_start" => {
                        let idx = v.get("index").and_then(|i| i.as_u64()).unwrap_or(0) as usize;
                        let cb = v.pointer("/content_block");
                        let kind = cb
                            .and_then(|c| c.get("type"))
                            .and_then(|t| t.as_str())
                            .unwrap_or("")
                            .to_string();
                        let mut st = state.lock().unwrap();
                        st.block_kind.insert(idx, kind.clone());
                        if kind == "tool_use" {
                            let id = cb
                                .and_then(|c| c.get("id"))
                                .and_then(|i| i.as_str())
                                .unwrap_or("")
                                .to_string();
                            let name = cb
                                .and_then(|c| c.get("name"))
                                .and_then(|n| n.as_str())
                                .unwrap_or("")
                                .to_string();
                            st.blocks.insert(
                                idx,
                                ToolBlock {
                                    id,
                                    name,
                                    json_buf: String::new(),
                                },
                            );
                        }
                    }
                    "content_block_delta" => {
                        let idx = v.get("index").and_then(|i| i.as_u64()).unwrap_or(0) as usize;
                        let delta = v.get("delta");
                        let dtype = delta
                            .and_then(|d| d.get("type"))
                            .and_then(|t| t.as_str())
                            .unwrap_or("");
                        match dtype {
                            "text_delta" => {
                                if let Some(t) =
                                    delta.and_then(|d| d.get("text")).and_then(|t| t.as_str())
                                {
                                    if !t.is_empty() {
                                        out.push(Ok(ChatEvent::TextDelta(t.to_string())));
                                    }
                                }
                            }
                            "input_json_delta" => {
                                if let Some(p) = delta
                                    .and_then(|d| d.get("partial_json"))
                                    .and_then(|p| p.as_str())
                                {
                                    let mut st = state.lock().unwrap();
                                    if let Some(b) = st.blocks.get_mut(&idx) {
                                        b.json_buf.push_str(p);
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                    "content_block_stop" => {
                        let idx = v.get("index").and_then(|i| i.as_u64()).unwrap_or(0) as usize;
                        let mut st = state.lock().unwrap();
                        if let Some(b) = st.blocks.remove(&idx) {
                            let arguments = if b.json_buf.trim().is_empty() {
                                json!({})
                            } else {
                                serde_json::from_str(&b.json_buf)
                                    .unwrap_or_else(|_| json!({ "_raw": b.json_buf }))
                            };
                            drop(st);
                            out.push(Ok(ChatEvent::ToolCall(ToolCallEvent {
                                id: b.id,
                                name: b.name,
                                arguments,
                            })));
                        }
                    }
                    "message_delta" => {
                        let st = state.lock().unwrap();
                        if let Some(u) = v.pointer("/usage") {
                            let out_tok =
                                u.get("output_tokens").and_then(|x| x.as_u64()).unwrap_or(0);
                            drop(st);
                            out.push(Ok(ChatEvent::Usage {
                                input_tokens: state.lock().unwrap().input_tokens,
                                output_tokens: out_tok,
                            }));
                        }
                    }
                    "message_stop" => {
                        state.lock().unwrap().saw_message_stop = true;
                        out.push(Ok(ChatEvent::Finish {
                            reason: "stop".to_string(),
                        }));
                    }
                    "error" => {
                        let msg = v
                            .pointer("/error/message")
                            .and_then(|m| m.as_str())
                            .unwrap_or("anthropic stream error");
                        out.push(Err(ChimpError::provider(&provider_name, msg)));
                    }
                    _ => {}
                }
            }
            futures::stream::iter(out)
        });

    let state2 = state_for_chain;
    let events = events.chain(
        futures::stream::once(async move {
            let mut st = state2.lock().unwrap();
            let mut out: Vec<Result<ChatEvent>> = Vec::new();
            for (_, b) in st.blocks.drain() {
                let arguments = if b.json_buf.trim().is_empty() {
                    json!({})
                } else {
                    serde_json::from_str(&b.json_buf)
                        .unwrap_or_else(|_| json!({ "_raw": b.json_buf }))
                };
                out.push(Ok(ChatEvent::ToolCall(ToolCallEvent {
                    id: b.id,
                    name: b.name,
                    arguments,
                })));
            }
            if !st.saw_message_stop {
                out.push(Ok(ChatEvent::Finish {
                    reason: "stop".to_string(),
                }));
            }
            futures::stream::iter(out)
        })
        .flatten(),
    );

    Box::pin(events)
}
