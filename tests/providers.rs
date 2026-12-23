//! Provider integration tests against mock HTTP servers (wiremock).

use chimpchat::config::{
    ChimpConfig, ModelCapabilities, ModelConfig, ProviderConfig, ProviderKind,
};
use chimpchat::providers::collect_stream;
use chimpchat::providers::{self, ChatRequest, ContentBlock, Message, Role};
use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn test_config(base_url: &str) -> ChimpConfig {
    let mut cfg = ChimpConfig::default();
    cfg.providers.push(ProviderConfig {
        name: "mock".into(),
        kind: ProviderKind::OpenAiCompatible,
        base_url: Some(base_url.into()),
        credential: Some("env:CHIMPCHAT_TEST_KEY".into()),
        env_vars: vec![],
        headers: vec![],
        timeout_secs: Some(10),
        no_stream: false,
    });
    cfg.models.push(ModelConfig {
        name: "mock-model".into(),
        provider: "mock".into(),
        model_id: "mock-model-v1".into(),
        context_window: Some(8192),
        price_input_per_mtok: None,
        price_output_per_mtok: None,
        capabilities: ModelCapabilities {
            tools: true,
            vision: false,
            streaming: true,
        },
    });
    cfg.default_model = Some("mock-model".into());
    cfg
}

fn req() -> ChatRequest {
    ChatRequest {
        model: "mock-model-v1".into(),
        messages: vec![
            Message::system("you are helpful"),
            Message::user_text("hello"),
        ],
        tools: vec![],
        max_tokens: None,
        temperature: None,
        system: None,
    }
}

#[tokio::test]
async fn openai_compat_streaming_text() {
    std::env::set_var("CHIMPCHAT_TEST_KEY", "test-key");
    let server = MockServer::start().await;
    let sse = concat!(
        "data: {\"choices\":[{\"delta\":{\"content\":\"Hello\"}}]}\n\n",
        "data: {\"choices\":[{\"delta\":{\"content\":\" world\"}}]}\n\n",
        "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":5,\"completion_tokens\":2}}\n\n",
        "data: [DONE]\n\n",
    );
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_string(sse))
        .mount(&server)
        .await;

    let cfg = test_config(&format!("{}/v1", server.uri()));
    let model = cfg.model_by_name("mock-model").unwrap().clone();
    let provider = providers::build_provider(&cfg, &model).unwrap();
    let stream = provider.chat_stream(req()).await.unwrap();
    let (text, calls, usage) = collect_stream(stream).await.unwrap();
    assert_eq!(text, "Hello world");
    assert!(calls.is_empty());
    assert_eq!(usage, Some((5, 2)));
}

#[tokio::test]
async fn openai_compat_streaming_tool_call() {
    std::env::set_var("CHIMPCHAT_TEST_KEY", "test-key");
    let server = MockServer::start().await;
    let frame1 = json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_1","function":{"name":"read_file","arguments":"{\"path\":"}}]}}]});
    let frame2 = json!({"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"\"a.txt\"}"}}]}}]});
    let frame3 = json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}]});
    let sse = format!(
        "data: {}\n\ndata: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
        frame1, frame2, frame3
    );
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_string(sse))
        .mount(&server)
        .await;

    let cfg = test_config(&format!("{}/v1", server.uri()));
    let model = cfg.model_by_name("mock-model").unwrap().clone();
    let provider = providers::build_provider(&cfg, &model).unwrap();
    let stream = provider.chat_stream(req()).await.unwrap();
    let (_text, calls, _u) = collect_stream(stream).await.unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].name, "read_file");
    assert_eq!(calls[0].arguments["path"], "a.txt");
}

#[tokio::test]
async fn openai_compat_non_stream_fallback() {
    std::env::set_var("CHIMPCHAT_TEST_KEY", "test-key");
    let server = MockServer::start().await;
    let body = json!({
        "choices": [{
            "message": {"role": "assistant", "content": "non-stream reply"},
            "finish_reason": "stop"
        }],
        "usage": {"prompt_tokens": 3, "completion_tokens": 4}
    });
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(&body))
        .mount(&server)
        .await;

    // Force non-streaming via provider no_stream.
    let mut cfg = test_config(&format!("{}/v1", server.uri()));
    cfg.providers[0].no_stream = true;
    let model = cfg.model_by_name("mock-model").unwrap().clone();
    let provider = providers::build_provider(&cfg, &model).unwrap();
    let stream = provider.chat_stream(req()).await.unwrap();
    let (text, _c, usage) = collect_stream(stream).await.unwrap();
    assert_eq!(text, "non-stream reply");
    assert_eq!(usage, Some((3, 4)));
}

#[tokio::test]
async fn openai_compat_error_mapping() {
    std::env::set_var("CHIMPCHAT_TEST_KEY", "bad-key");
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(401).set_body_json(json!({
            "error": {"message": "invalid api key"}
        })))
        .mount(&server)
        .await;

    let cfg = test_config(&format!("{}/v1", server.uri()));
    let model = cfg.model_by_name("mock-model").unwrap().clone();
    let provider = providers::build_provider(&cfg, &model).unwrap();
    let err = provider.chat_stream(req()).await.err().unwrap();
    assert!(
        matches!(err, chimpchat::errors::ChimpError::Auth(_)),
        "{err:?}"
    );
}

#[tokio::test]
async fn openai_compat_rate_limit() {
    std::env::set_var("CHIMPCHAT_TEST_KEY", "k");
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(429).set_body_json(json!({
            "error": {"message": "rate limited", "retry_after": 7}
        })))
        .mount(&server)
        .await;
    let cfg = test_config(&format!("{}/v1", server.uri()));
    let model = cfg.model_by_name("mock-model").unwrap().clone();
    let provider = providers::build_provider(&cfg, &model).unwrap();
    let err = provider.chat_stream(req()).await.err().unwrap();
    assert!(matches!(
        err,
        chimpchat::errors::ChimpError::RateLimited { .. }
    ));
}

#[tokio::test]
async fn anthropic_streaming() {
    std::env::set_var("CHIMPCHAT_TEST_KEY", "sk-ant");
    let server = MockServer::start().await;
    let sse = concat!(
        "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":11}}}\n\n",
        "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Hi\"}}\n\n",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\" there\"}}\n\n",
        "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
        "event: message_delta\ndata: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":3}}\n\n",
        "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n",
    );
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_string(sse))
        .mount(&server)
        .await;

    let mut cfg = test_config(&server.uri());
    cfg.providers[0].kind = ProviderKind::Anthropic;
    cfg.providers[0].base_url = Some(server.uri());
    let model = cfg.model_by_name("mock-model").unwrap().clone();
    let provider = providers::build_provider(&cfg, &model).unwrap();
    let stream = provider.chat_stream(req()).await.unwrap();
    let (text, _c, usage) = collect_stream(stream).await.unwrap();
    assert_eq!(text, "Hi there");
    assert_eq!(usage, Some((11, 3)));
}

#[tokio::test]
async fn anthropic_tool_call_stream() {
    std::env::set_var("CHIMPCHAT_TEST_KEY", "sk-ant");
    let server = MockServer::start().await;
    let sse = concat!(
        "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":5}}}\n\n",
        "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"tool_use\",\"id\":\"tu_1\",\"name\":\"run_command\"}}\n\n",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"command\\\":\\\"ls\\\"}\"}}\n\n",
        "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
        "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n",
    );
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_string(sse))
        .mount(&server)
        .await;
    let mut cfg = test_config(&server.uri());
    cfg.providers[0].kind = ProviderKind::Anthropic;
    cfg.providers[0].base_url = Some(server.uri());
    let model = cfg.model_by_name("mock-model").unwrap().clone();
    let provider = providers::build_provider(&cfg, &model).unwrap();
    let stream = provider.chat_stream(req()).await.unwrap();
    let (_t, calls, _u) = collect_stream(stream).await.unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].name, "run_command");
    assert_eq!(calls[0].arguments["command"], "ls");
}

#[tokio::test]
async fn gemini_streaming() {
    std::env::set_var("CHIMPCHAT_TEST_KEY", "gem-key");
    let server = MockServer::start().await;
    let body = json!([
        {
            "candidates": [{
                "content": {"role": "model", "parts": [{"text": "Gemini says hi"}]},
                "finishReason": "STOP"
            }],
            "usageMetadata": {"promptTokenCount": 7, "candidatesTokenCount": 3}
        }
    ]);
    // Gemini SSE sends each response as a data: line of a JSON array? Actually
    // streamGenerateContent?alt=sse returns one JSON object per data frame.
    let sse = format!("data: {}\n\n", serde_json::to_string(&body[0]).unwrap());
    Mock::given(method("POST"))
        .and(path("/v1beta/models/mock-model-v1:streamGenerateContent"))
        .respond_with(ResponseTemplate::new(200).set_body_string(sse))
        .mount(&server)
        .await;

    let mut cfg = test_config(&format!("{}/v1beta", server.uri()));
    cfg.providers[0].kind = ProviderKind::Gemini;
    let model = cfg.model_by_name("mock-model").unwrap().clone();
    let provider = providers::build_provider(&cfg, &model).unwrap();
    let stream = provider.chat_stream(req()).await.unwrap();
    let (text, _c, usage) = collect_stream(stream).await.unwrap();
    assert_eq!(text, "Gemini says hi");
    assert_eq!(usage, Some((7, 3)));
}

#[tokio::test]
async fn gemini_function_call() {
    std::env::set_var("CHIMPCHAT_TEST_KEY", "gem-key");
    let server = MockServer::start().await;
    let resp = json!({
        "candidates": [{
            "content": {"role": "model", "parts": [
                {"functionCall": {"name": "list_dir", "args": {"path": "."}}}
            ]},
            "finishReason": "STOP"
        }]
    });
    let sse = format!("data: {}\n\n", serde_json::to_string(&resp).unwrap());
    Mock::given(method("POST"))
        .and(path("/v1beta/models/mock-model-v1:streamGenerateContent"))
        .respond_with(ResponseTemplate::new(200).set_body_string(sse))
        .mount(&server)
        .await;
    let mut cfg = test_config(&format!("{}/v1beta", server.uri()));
    cfg.providers[0].kind = ProviderKind::Gemini;
    let model = cfg.model_by_name("mock-model").unwrap().clone();
    let provider = providers::build_provider(&cfg, &model).unwrap();
    let stream = provider.chat_stream(req()).await.unwrap();
    let (_t, calls, _u) = collect_stream(stream).await.unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].name, "list_dir");
}

#[tokio::test]
async fn missing_credential_errors() {
    let mut cfg = test_config("http://localhost:1/v1");
    cfg.providers[0].credential = Some("env:CHIMPCHAT_DEFINITELY_MISSING_KEY_XYZZY".into());
    let model = cfg.model_by_name("mock-model").unwrap().clone();
    let err = providers::build_provider(&cfg, &model).err().unwrap();
    assert!(matches!(err, chimpchat::errors::ChimpError::Auth(_)));
}

#[test]
fn openai_message_conversion() {
    use chimpchat::providers::openai_compat::OpenAiCompatProvider;
    let req = ChatRequest {
        model: "m".into(),
        messages: vec![
            Message::system("sys"),
            Message::user_text("hi"),
            Message {
                role: Role::Assistant,
                content: vec![
                    ContentBlock::text("let me check"),
                    ContentBlock::ToolUse {
                        id: "c1".into(),
                        name: "read_file".into(),
                        input: json!({"path": "a"}),
                    },
                ],
                tool_call_id: None,
                name: None,
            },
            Message::tool_result("c1", "file contents", false),
        ],
        tools: vec![],
        max_tokens: None,
        temperature: None,
        system: None,
    };
    let msgs = OpenAiCompatProvider::convert_messages(&req);
    assert_eq!(msgs.len(), 4);
    assert_eq!(msgs[0]["role"], "system");
    assert_eq!(msgs[2]["role"], "assistant");
    assert_eq!(msgs[2]["tool_calls"][0]["function"]["name"], "read_file");
    assert_eq!(msgs[3]["role"], "tool");
    assert_eq!(msgs[3]["tool_call_id"], "c1");
}
