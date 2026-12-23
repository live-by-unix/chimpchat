//! OpenAI chat-completions provider, also used for every
//! OpenAI-compatible endpoint (Groq, OpenRouter, vLLM, llama.cpp, ...).

use super::{
    expand_env_vars, Capabilities, ChatEvent, ChatRequest, ChatStream, ContentBlock, HttpClient,
    Provider, Role, ToolCallEvent, ToolSpec,
};
use crate::config::ProviderKind;
use crate::errors::{ChimpError, Result};
use async_trait::async_trait;
use futures::StreamExt;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

pub struct OpenAiCompatProvider {
    name: String,
    kind: ProviderKind,
    base_url: String,
    api_key: String,
    headers: Vec<(String, String)>,
    http: HttpClient,
    force_no_stream: bool,
    model_streaming: bool,
}

/// Accumulates streaming tool-call deltas and emits completed calls.
#[derive(Default)]
pub(crate) struct ToolCallAccumulator {
    calls: HashMap<usize, (String, String, String)>, // index -> (id, name, args_json)
    order: Vec<usize>,
}

impl ToolCallAccumulator {
    pub(crate) fn apply_delta(&mut self, tool_calls: &[Value]) {
        let calls = tool_calls;
        for tc in calls {
            let idx = tc.get("index").and_then(|i| i.as_u64()).unwrap_or(0) as usize;
            if !self.calls.contains_key(&idx) {
                self.order.push(idx);
            }
            let entry = self
                .calls
                .entry(idx)
                .or_insert_with(|| (String::new(), String::new(), String::new()));
            if let Some(id) = tc.get("id").and_then(|i| i.as_str()) {
                if !id.is_empty() {
                    entry.0 = id.to_string();
                }
            }
            if let Some(f) = tc.pointer("/function") {
                if let Some(n) = f.get("name").and_then(|n| n.as_str()) {
                    if !n.is_empty() {
                        entry.1.push_str(n);
                    }
                }
                if let Some(a) = f.get("arguments").and_then(|a| a.as_str()) {
                    entry.2.push_str(a);
                }
            }
        }
    }

    pub(crate) fn drain(&mut self) -> Vec<ToolCallEvent> {
        let mut out = Vec::new();
        for idx in self.order.drain(..) {
            if let Some((id, name, args)) = self.calls.remove(&idx) {
                let arguments = if args.trim().is_empty() {
                    json!({})
                } else {
                    serde_json::from_str(&args).unwrap_or_else(|_| json!({ "_raw": args }))
                };
                out.push(ToolCallEvent {
                    id: if id.is_empty() {
                        format!("call_{idx}")
                    } else {
                        id
                    },
                    name,
                    arguments,
                });
            }
        }
        out
    }
}

impl OpenAiCompatProvider {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        name: String,
        kind: ProviderKind,
        base_url: String,
        api_key: String,
        headers: Vec<(String, String)>,
        http: HttpClient,
        force_no_stream: bool,
        model_streaming: bool,
    ) -> Self {
        Self {
            name,
            kind,
            base_url: base_url.trim_end_matches('/').to_string(),
            api_key,
            headers,
            http,
            force_no_stream,
            model_streaming,
        }
    }

    fn streaming_enabled(&self) -> bool {
        !self.force_no_stream && self.model_streaming
    }

    fn endpoint(&self) -> String {
        format!("{}/chat/completions", self.base_url)
    }

    fn auth_headers(&self, req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        let mut r = req.bearer_auth(&self.api_key);
        for (k, v) in &self.headers {
            r = r.header(k.as_str(), expand_env_vars(v));
        }
        r
    }

    /// Convert the neutral message model into OpenAI chat format.
    pub fn convert_messages(req: &ChatRequest) -> Vec<Value> {
        let mut out: Vec<Value> = Vec::new();

        for m in &req.messages {
            match m.role {
                Role::System => {
                    out.push(json!({
                        "role": "system",
                        "content": m.text_content(),
                    }));
                }
                Role::User | Role::Tool => {
                    // Collect text and tool results.
                    let mut text_parts: Vec<String> = Vec::new();
                    let mut tool_results: Vec<Value> = Vec::new();
                    for b in &m.content {
                        match b {
                            ContentBlock::Text { text } => text_parts.push(text.clone()),
                            ContentBlock::ToolResult {
                                tool_use_id,
                                content,
                                is_error,
                            } => {
                                tool_results.push(json!({
                                    "role": "tool",
                                    "tool_call_id": tool_use_id,
                                    "content": if *is_error {
                                        format!("ERROR: {content}")
                                    } else {
                                        content.clone()
                                    },
                                }));
                            }
                            ContentBlock::ToolUse { .. } => {}
                        }
                    }
                    out.extend(tool_results);
                    if !text_parts.is_empty() {
                        out.push(json!({
                            "role": "user",
                            "content": text_parts.join("\n"),
                        }));
                    }
                }
                Role::Assistant => {
                    let mut content = String::new();
                    let mut tool_calls: Vec<Value> = Vec::new();
                    for b in &m.content {
                        match b {
                            ContentBlock::Text { text } => {
                                if !content.is_empty() {
                                    content.push('\n');
                                }
                                content.push_str(text);
                            }
                            ContentBlock::ToolUse { id, name, input } => {
                                tool_calls.push(json!({
                                    "id": id,
                                    "type": "function",
                                    "function": {
                                        "name": name,
                                        "arguments": serde_json::to_string(input)
                                            .unwrap_or_else(|_| "{}".to_string()),
                                    }
                                }));
                            }
                            ContentBlock::ToolResult { .. } => {}
                        }
                    }
                    let mut msg = json!({ "role": "assistant" });
                    msg["content"] = if content.is_empty() && !tool_calls.is_empty() {
                        Value::Null
                    } else {
                        json!(content)
                    };
                    if !tool_calls.is_empty() {
                        msg["tool_calls"] = json!(tool_calls);
                    }
                    out.push(msg);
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
                    "type": "function",
                    "function": {
                        "name": t.name,
                        "description": t.description,
                        "parameters": t.parameters,
                    }
                })
            })
            .collect()
    }

    fn build_body(&self, req: &ChatRequest, stream: bool) -> Value {
        let mut body = json!({
            "model": req.model,
            "messages": Self::convert_messages(req),
            "stream": stream,
        });
        if !req.tools.is_empty() {
            body["tools"] = json!(Self::convert_tools(&req.tools));
            body["tool_choice"] = json!("auto");
        }
        if let Some(mt) = req.max_tokens {
            body["max_tokens"] = json!(mt);
        }
        if let Some(t) = req.temperature {
            body["temperature"] = json!(t);
        }
        if stream {
            body["stream_options"] = json!({ "include_usage": true });
        }
        body
    }
}

#[async_trait]
impl Provider for OpenAiCompatProvider {
    fn name(&self) -> &str {
        &self.name
    }
    fn kind_label(&self) -> &'static str {
        self.kind.label()
    }
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            tools: true,
            streaming: self.streaming_enabled(),
            vision: false,
        }
    }

    async fn chat_stream(&self, req: ChatRequest) -> Result<ChatStream> {
        if self.streaming_enabled() {
            match self.chat_stream_inner(req.clone(), true).await {
                Ok(s) => return Ok(s),
                Err(e) => {
                    tracing::warn!("streaming request failed ({e}); falling back to non-stream");
                }
            }
        }
        self.chat_stream_inner(req, false).await
    }
}

impl OpenAiCompatProvider {
    async fn chat_stream_inner(&self, req: ChatRequest, stream: bool) -> Result<ChatStream> {
        let body = self.build_body(&req, stream);
        let resp = self
            .auth_headers(self.http.client.post(self.endpoint()))
            .json(&body)
            .send()
            .await
            .map_err(|e| map_reqwest_error(&self.name, e))?;

        let status = resp.status();
        if !status.is_success() {
            let text = resp.text().await.unwrap_or_default();
            return Err(map_http_error(&self.name, status.as_u16(), &text));
        }

        if stream {
            Ok(Box::pin(sse_to_events(
                resp.bytes_stream(),
                self.name.clone(),
            )))
        } else {
            let json: Value = resp
                .json()
                .await
                .map_err(|e| ChimpError::provider(&self.name, e.to_string()))?;
            Ok(Box::pin(futures::stream::iter(nonstream_events(
                &self.name, json,
            ))))
        }
    }
}

fn map_reqwest_error(provider: &str, e: reqwest::Error) -> ChimpError {
    if e.is_timeout() {
        ChimpError::Timeout(std::time::Duration::from_secs(120))
    } else {
        ChimpError::provider(provider, e.to_string())
    }
}

pub(crate) fn map_http_error(provider: &str, status: u16, body: &str) -> ChimpError {
    let msg = extract_error_message(body).unwrap_or_else(|| body.chars().take(500).collect());
    match status {
        401 | 403 => ChimpError::Auth(format!("{provider}: {msg}")),
        429 => ChimpError::RateLimited {
            retry_after_secs: extract_retry_after(body),
        },
        _ => ChimpError::provider(provider, format!("HTTP {status}: {msg}")),
    }
}

fn extract_error_message(body: &str) -> Option<String> {
    let v: Value = serde_json::from_str(body).ok()?;
    v.pointer("/error/message")
        .or_else(|| v.get("message"))
        .and_then(|m| m.as_str())
        .map(|s| s.to_string())
}

fn extract_retry_after(body: &str) -> Option<u64> {
    let v: Value = serde_json::from_str(body).ok()?;
    v.pointer("/error/retry_after")
        .or_else(|| v.get("retry_after"))
        .and_then(|m| m.as_u64())
        .or_else(|| {
            v.pointer("/error/metadata/retry_after")
                .and_then(|m| m.as_str())
                .and_then(|s| s.parse().ok())
        })
}

struct SseState {
    buf: String,
    acc: ToolCallAccumulator,
}

fn sse_to_events(
    byte_stream: impl futures::Stream<Item = reqwest::Result<bytes::Bytes>> + Send + 'static,
    provider_name: String,
) -> ChatStream {
    let state = Arc::new(Mutex::new(SseState {
        buf: String::new(),
        acc: ToolCallAccumulator::default(),
    }));
    let pname = provider_name.clone();
    let state_for_chain = state.clone();

    let events = byte_stream
        .map(move |chunk| chunk.map_err(|e| map_reqwest_error(&pname, e)))
        .flat_map(move |res| {
            let mut out: Vec<Result<ChatEvent>> = Vec::new();
            match res {
                Ok(bytes) => {
                    let text = String::from_utf8_lossy(&bytes).to_string();
                    let frames = {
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
                    };
                    for data in frames {
                        if data == "[DONE]" {
                            continue;
                        }
                        match serde_json::from_str::<Value>(&data) {
                            Ok(v) => {
                                if let Some(usage) = v.get("usage") {
                                    out.push(Ok(ChatEvent::Usage {
                                        input_tokens: usage
                                            .get("prompt_tokens")
                                            .and_then(|x| x.as_u64())
                                            .unwrap_or(0),
                                        output_tokens: usage
                                            .get("completion_tokens")
                                            .and_then(|x| x.as_u64())
                                            .unwrap_or(0),
                                    }));
                                }
                                if let Some(choices) = v.get("choices").and_then(|c| c.as_array()) {
                                    for ch in choices {
                                        if let Some(delta) = ch.get("delta") {
                                            if let Some(c) =
                                                delta.get("content").and_then(|c| c.as_str())
                                            {
                                                if !c.is_empty() {
                                                    out.push(Ok(ChatEvent::TextDelta(
                                                        c.to_string(),
                                                    )));
                                                }
                                            }
                                            if let Some(tcs) = delta.get("tool_calls") {
                                                if let Some(arr) = tcs.as_array() {
                                                    state.lock().unwrap().acc.apply_delta(arr);
                                                }
                                            }
                                        }
                                        if let Some(fr) =
                                            ch.get("finish_reason").and_then(|f| f.as_str())
                                        {
                                            for call in state.lock().unwrap().acc.drain() {
                                                out.push(Ok(ChatEvent::ToolCall(call)));
                                            }
                                            out.push(Ok(ChatEvent::Finish {
                                                reason: fr.to_string(),
                                            }));
                                        }
                                    }
                                }
                            }
                            Err(e) => {
                                out.push(Err(ChimpError::provider(
                                    &provider_name,
                                    format!("malformed stream data: {e}"),
                                )));
                            }
                        }
                    }
                }
                Err(e) => out.push(Err(e)),
            }
            futures::stream::iter(out)
        });

    // Flush any buffered tool calls and emit a final Finish event.
    let state2 = state_for_chain;
    let events = events.chain(
        futures::stream::once(async move {
            let mut st = state2.lock().unwrap();
            let mut out: Vec<Result<ChatEvent>> = Vec::new();
            for call in st.acc.drain() {
                out.push(Ok(ChatEvent::ToolCall(call)));
            }
            out.push(Ok(ChatEvent::Finish {
                reason: "stop".to_string(),
            }));
            futures::stream::iter(out)
        })
        .flatten(),
    );

    Box::pin(events)
}

fn nonstream_events(provider_name: &str, json: Value) -> Vec<Result<ChatEvent>> {
    let mut out = Vec::new();
    let mut acc = ToolCallAccumulator::default();
    if let Some(usage) = json.get("usage") {
        out.push(Ok(ChatEvent::Usage {
            input_tokens: usage
                .get("prompt_tokens")
                .and_then(|x| x.as_u64())
                .unwrap_or(0),
            output_tokens: usage
                .get("completion_tokens")
                .and_then(|x| x.as_u64())
                .unwrap_or(0),
        }));
    }
    if let Some(choices) = json.get("choices").and_then(|c| c.as_array()) {
        for ch in choices {
            if let Some(msg) = ch.get("message") {
                if let Some(c) = msg.get("content").and_then(|c| c.as_str()) {
                    if !c.is_empty() {
                        out.push(Ok(ChatEvent::TextDelta(c.to_string())));
                    }
                }
                if let Some(tcs) = msg.get("tool_calls").and_then(|t| t.as_array()) {
                    acc.apply_delta(tcs);
                }
            }
            if let Some(fr) = ch.get("finish_reason").and_then(|f| f.as_str()) {
                for call in acc.drain() {
                    out.push(Ok(ChatEvent::ToolCall(call)));
                }
                out.push(Ok(ChatEvent::Finish {
                    reason: fr.to_string(),
                }));
            }
        }
    }
    if out.is_empty() {
        out.push(Err(ChimpError::provider(
            provider_name,
            "empty response from provider",
        )));
    }
    out
}
