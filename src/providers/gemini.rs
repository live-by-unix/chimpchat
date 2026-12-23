//! Google Gemini provider (generateContent streaming via SSE).

use super::{
    expand_env_vars, Capabilities, ChatEvent, ChatRequest, ChatStream, ContentBlock, HttpClient,
    Provider, Role, ToolCallEvent, ToolSpec,
};
use crate::errors::{ChimpError, Result};
use async_trait::async_trait;
use futures::StreamExt;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

pub struct GeminiProvider {
    name: String,
    base_url: String,
    api_key: String,
    headers: Vec<(String, String)>,
    http: HttpClient,
}

impl GeminiProvider {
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

    fn endpoint(&self, model: &str) -> String {
        // Model IDs may already include a "models/" prefix.
        let m = model.strip_prefix("models/").unwrap_or(model);
        format!("{}/models/{m}:streamGenerateContent?alt=sse", self.base_url)
    }

    /// Convert neutral messages into Gemini `contents`.
    /// System messages become systemInstruction; consecutive same-role
    /// contents are merged.
    pub fn convert(req: &ChatRequest) -> (Option<Value>, Vec<Value>) {
        let mut system_parts: Vec<Value> = Vec::new();
        let mut contents: Vec<Value> = Vec::new();

        for m in &req.messages {
            match m.role {
                Role::System => {
                    system_parts.push(json!({"text": m.text_content()}));
                }
                Role::User | Role::Tool => {
                    let mut parts: Vec<Value> = Vec::new();
                    for b in &m.content {
                        match b {
                            ContentBlock::Text { text } => parts.push(json!({"text": text})),
                            ContentBlock::ToolResult {
                                tool_use_id,
                                content,
                                is_error,
                            } => {
                                // Gemini expects functionResponse with the
                                // function name; we stored the call id which
                                // for Gemini is "name:id" — parse it.
                                let (fname, fid) = split_gemini_call_id(tool_use_id);
                                parts.push(json!({
                                    "functionResponse": {
                                        "name": fname,
                                        "id": fid,
                                        "response": {
                                            "result": if *is_error {
                                                format!("ERROR: {content}")
                                            } else {
                                                content.clone()
                                            }
                                        }
                                    }
                                }));
                            }
                            ContentBlock::ToolUse { .. } => {}
                        }
                    }
                    if parts.is_empty() {
                        continue;
                    }
                    push_content(&mut contents, "user", parts);
                }
                Role::Assistant => {
                    let mut parts: Vec<Value> = Vec::new();
                    for b in &m.content {
                        match b {
                            ContentBlock::Text { text } => parts.push(json!({"text": text})),
                            ContentBlock::ToolUse { name, input, .. } => {
                                parts.push(json!({
                                    "functionCall": {
                                        "name": name,
                                        "args": input,
                                    }
                                }));
                            }
                            ContentBlock::ToolResult { .. } => {}
                        }
                    }
                    if parts.is_empty() {
                        continue;
                    }
                    push_content(&mut contents, "model", parts);
                }
            }
        }

        // req.system (explicit override) wins / is appended.
        if let Some(s) = &req.system {
            if !s.is_empty() {
                system_parts.insert(0, json!({"text": s}));
            }
        }
        let system_instruction = if system_parts.is_empty() {
            None
        } else {
            Some(json!({"parts": system_parts}))
        };
        (system_instruction, contents)
    }

    fn convert_tools(tools: &[ToolSpec]) -> Vec<Value> {
        tools
            .iter()
            .map(|t| {
                json!({
                    "name": t.name,
                    "description": t.description,
                    "parameters": t.parameters,
                })
            })
            .collect()
    }
}

/// Gemini tool-call ids encode "name" (the API does not provide ids for
/// function calls in all cases). We synthesize "name#n" ids.
fn split_gemini_call_id(id: &str) -> (String, String) {
    if let Some((name, rest)) = id.split_once('#') {
        (name.to_string(), rest.to_string())
    } else {
        (id.to_string(), String::new())
    }
}

fn push_content(contents: &mut Vec<Value>, role: &str, parts: Vec<Value>) {
    if let Some(last) = contents.last_mut() {
        if last.get("role").and_then(|r| r.as_str()) == Some(role) {
            if let Some(lp) = last.get_mut("parts").and_then(|p| p.as_array_mut()) {
                lp.extend(parts);
                return;
            }
        }
    }
    contents.push(json!({"role": role, "parts": parts}));
}

#[async_trait]
impl Provider for GeminiProvider {
    fn name(&self) -> &str {
        &self.name
    }
    fn kind_label(&self) -> &'static str {
        "gemini"
    }
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            tools: true,
            streaming: true,
            vision: true,
        }
    }

    async fn chat_stream(&self, req: ChatRequest) -> Result<ChatStream> {
        let (system_instruction, contents) = Self::convert(&req);
        let mut body = json!({
            "contents": contents,
        });
        if let Some(si) = system_instruction {
            body["systemInstruction"] = si;
        }
        if !req.tools.is_empty() {
            body["tools"] = json!([{ "functionDeclarations": Self::convert_tools(&req.tools) }]);
        }
        let mut generation_config = json!({});
        if let Some(mt) = req.max_tokens {
            generation_config["maxOutputTokens"] = json!(mt);
        }
        if let Some(t) = req.temperature {
            generation_config["temperature"] = json!(t);
        }
        if !generation_config.as_object().unwrap().is_empty() {
            body["generationConfig"] = generation_config;
        }

        let mut rb = self
            .http
            .client
            .post(self.endpoint(&req.model))
            .header("x-goog-api-key", &self.api_key)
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
    let state = Arc::new(Mutex::new(String::new()));
    let pname = provider_name.clone();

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
                    st.push_str(&text);
                    let mut frames = Vec::new();
                    while let Some(pos) = st.find("\n\n") {
                        let frame = st[..pos].to_string();
                        st.drain(..pos + 2);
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
                if let Some(u) = v.get("usageMetadata") {
                    out.push(Ok(ChatEvent::Usage {
                        input_tokens: u
                            .get("promptTokenCount")
                            .and_then(|x| x.as_u64())
                            .unwrap_or(0),
                        output_tokens: u
                            .get("candidatesTokenCount")
                            .and_then(|x| x.as_u64())
                            .unwrap_or(0),
                    }));
                }
                if let Some(cands) = v.get("candidates").and_then(|c| c.as_array()) {
                    for cand in cands {
                        if let Some(parts) =
                            cand.pointer("/content/parts").and_then(|p| p.as_array())
                        {
                            for part in parts {
                                if let Some(t) = part.get("text").and_then(|t| t.as_str()) {
                                    if !t.is_empty() {
                                        out.push(Ok(ChatEvent::TextDelta(t.to_string())));
                                    }
                                }
                                if let Some(fc) = part.get("functionCall") {
                                    let name = fc
                                        .get("name")
                                        .and_then(|n| n.as_str())
                                        .unwrap_or("")
                                        .to_string();
                                    let args = fc.get("args").cloned().unwrap_or(json!({}));
                                    out.push(Ok(ChatEvent::ToolCall(ToolCallEvent {
                                        // Gemini has no call ids; synthesize one
                                        // that encodes the name for functionResponse.
                                        id: format!("{name}#gemini"),
                                        name,
                                        arguments: args,
                                    })));
                                }
                            }
                        }
                        if let Some(fr) = cand.get("finishReason").and_then(|f| f.as_str()) {
                            out.push(Ok(ChatEvent::Finish {
                                reason: fr.to_string(),
                            }));
                        }
                    }
                }
                if let Some(err) = v.get("error") {
                    let msg = err
                        .get("message")
                        .and_then(|m| m.as_str())
                        .unwrap_or("gemini api error");
                    out.push(Err(ChimpError::provider(&provider_name, msg)));
                }
            }
            futures::stream::iter(out)
        });

    let events = events.chain(
        futures::stream::once(async {
            futures::stream::iter(vec![Ok(ChatEvent::Finish {
                reason: "stop".to_string(),
            })])
        })
        .flatten(),
    );

    Box::pin(events)
}
