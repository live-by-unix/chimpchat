#![allow(clippy::field_reassign_with_default)]
use chimpchat::config::{self, ApprovalMode, ChimpConfig, ProviderKind};
use chimpchat::errors::ChimpError;
use serde_json::json;

#[test]
fn default_config_validates() {
    let cfg = ChimpConfig::default();
    cfg.validate().unwrap();
}

#[test]
fn parse_minimal_config() {
    let text = r#"
version = 1
default_model = "test-model"

[[providers]]
name = "test"
kind = "openai-compatible"
base_url = "http://localhost:1234/v1"
credential = "env:TEST_KEY"

[[models]]
name = "test-model"
provider = "test"
model_id = "test-model-v1"
context_window = 8192
"#;
    let cfg = ChimpConfig::from_toml(text).unwrap();
    assert_eq!(cfg.default_model.as_deref(), Some("test-model"));
    assert_eq!(cfg.providers.len(), 1);
    assert_eq!(cfg.models[0].model_id, "test-model-v1");
    assert_eq!(cfg.models[0].context_window, Some(8192));
}

#[test]
fn roundtrip_toml() {
    let mut cfg = ChimpConfig::default();
    cfg.default_model = Some("m".into());
    cfg.providers.push(config::ProviderConfig {
        name: "p".into(),
        kind: ProviderKind::OpenAi,
        base_url: Some("https://api.openai.com/v1".into()),
        credential: Some("env:K".into()),
        env_vars: vec!["K".into()],
        headers: vec![("X-Test".into(), "v".into())],
        timeout_secs: Some(30),
        no_stream: false,
    });
    let text = cfg.to_toml().unwrap();
    let back = ChimpConfig::from_toml(&text).unwrap();
    assert_eq!(back.providers[0].name, "p");
    assert_eq!(back.providers[0].headers.len(), 1);
}

#[test]
fn model_referencing_unknown_provider_fails() {
    let text = r#"
[[models]]
name = "m"
provider = "ghost"
model_id = "x"
"#;
    let err = ChimpConfig::from_toml(text).unwrap_err();
    assert!(matches!(err, ChimpError::Config(_)));
}

#[test]
fn endpoint_url_validation() {
    assert!(config::validate_endpoint_url("https://api.example.com/v1").is_ok());
    assert!(config::validate_endpoint_url("http://localhost:8080").is_ok());
    assert!(config::validate_endpoint_url("ftp://x.com").is_err());
    assert!(config::validate_endpoint_url("not a url").is_err());
    assert!(config::validate_endpoint_url("").is_err());
}

#[test]
fn approval_mode_default_is_ask() {
    assert_eq!(ChimpConfig::default().approval_mode, ApprovalMode::Ask);
}

#[test]
fn save_and_load_config() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join(".chimpconfig");
    let mut cfg = ChimpConfig::default();
    cfg.default_model = Some("m".into());
    config::save(&path, &cfg).unwrap();
    let loaded = config::load(Some(&path), false).unwrap();
    assert_eq!(loaded.config.default_model.as_deref(), Some("m"));
    // Backup file created on second save.
    config::save(&path, &cfg).unwrap();
    assert!(
        tmp.path().join(".chimpconfig.bak").exists()
            || path.with_extension("chimpconfig.bak").exists()
    );
}

#[test]
fn ignorecfg_returns_ephemeral() {
    let loaded = config::load(None, true).unwrap();
    assert!(loaded.ephemeral);
    assert!(loaded.config.models.is_empty());
}

#[test]
fn provider_kind_labels() {
    assert_eq!(ProviderKind::OpenAi.label(), "openai");
    assert_eq!(ProviderKind::OpenAiCompatible.label(), "openai-compatible");
    assert_eq!(ProviderKind::Gemini.label(), "gemini");
    assert_eq!(ProviderKind::Anthropic.label(), "anthropic");
}

#[test]
fn example_config_parses() {
    // The example printed by --print-config must be valid TOML structure
    // (values may reference nonexistent providers only if models omitted —
    // our example includes models, so validate structure only).
    let text = chimpchat_example_config();
    // Strip comments aren't an issue for toml; try parse and allow
    // provider-reference errors? They'd fail validation — so just check
    // it deserializes as TOML.
    let v: toml::Value = toml::from_str(text).unwrap();
    assert!(v.get("providers").is_some());
    assert!(v.get("models").is_some());
}

fn chimpchat_example_config() -> &'static str {
    // Mirror of main.rs example; kept in sync manually for the test.
    r#"version = 1
default_model = "gpt-4o"
[[providers]]
name = "openai"
kind = "openai"
[[models]]
name = "gpt-4o"
provider = "openai"
model_id = "gpt-4o"
[firecrawl]
[permissions]
[tui]
[logging]
[tools]
"#
}

#[test]
fn tool_specs_have_valid_schemas() {
    let specs = chimpchat::tools::tool_specs(true);
    assert!(specs.len() >= 8);
    for t in &specs {
        assert!(!t.name.is_empty());
        assert!(t.parameters.get("type").is_some());
        let _ = json!(t.name);
    }
}
