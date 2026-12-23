//! Persistent configuration stored in `.chimpconfig`.

use crate::errors::{ChimpError, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const CONFIG_VERSION: u32 = 1;
pub const CONFIG_FILE_NAME: &str = ".chimpconfig";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
#[derive(Default)]
pub enum ProviderKind {
    /// OpenAI's official API (chat completions).
    OpenAi,
    /// Any OpenAI-compatible endpoint (Groq, OpenRouter, vLLM, llama.cpp, ...).
    #[serde(rename = "openai-compatible")]
    #[default]
    OpenAiCompatible,
    /// Google Gemini (generateContent).
    Gemini,
    /// Anthropic Claude (messages API).
    Anthropic,
}

impl ProviderKind {
    pub fn default_base_url(&self) -> &'static str {
        match self {
            ProviderKind::OpenAi | ProviderKind::OpenAiCompatible => "https://api.openai.com/v1",
            ProviderKind::Gemini => "https://generativelanguage.googleapis.com/v1beta",
            ProviderKind::Anthropic => "https://api.anthropic.com",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            ProviderKind::OpenAi => "openai",
            ProviderKind::OpenAiCompatible => "openai-compatible",
            ProviderKind::Gemini => "gemini",
            ProviderKind::Anthropic => "anthropic",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ProviderConfig {
    /// Human-facing name used by models and `/providers`.
    pub name: String,
    pub kind: ProviderKind,
    /// Base URL of the API. Defaults per kind when empty.
    #[serde(default)]
    pub base_url: Option<String>,
    /// Name of the credential stored in the OS credential store,
    /// or an env var reference like `env:OPENAI_API_KEY`.
    #[serde(default)]
    pub credential: Option<String>,
    /// Well-known env vars consulted before the credential store.
    #[serde(default)]
    pub env_vars: Vec<String>,
    /// Extra request headers. Values may reference env vars as `${VAR}`.
    #[serde(default)]
    pub headers: Vec<(String, String)>,
    /// Request timeout in seconds (default 120).
    #[serde(default)]
    pub timeout_secs: Option<u64>,
    /// Disable streaming for this provider (some compatible endpoints).
    #[serde(default)]
    pub no_stream: bool,
}

impl ProviderConfig {
    pub fn resolved_base_url(&self) -> String {
        self.base_url
            .clone()
            .filter(|u| !u.trim().is_empty())
            .unwrap_or_else(|| self.kind.default_base_url().to_string())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ModelCapabilities {
    #[serde(default = "default_true")]
    pub tools: bool,
    #[serde(default)]
    pub vision: bool,
    #[serde(default)]
    pub streaming: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelConfig {
    /// Display name shown in the TUI and used by `/modelnow`.
    pub name: String,
    /// Name of the provider entry this model belongs to.
    pub provider: String,
    /// Actual model identifier sent to the API.
    pub model_id: String,
    /// Context window size in tokens, when known.
    #[serde(default)]
    pub context_window: Option<u64>,
    /// Approximate USD cost per 1M input / output tokens (for `/cost`).
    #[serde(default)]
    pub price_input_per_mtok: Option<f64>,
    #[serde(default)]
    pub price_output_per_mtok: Option<f64>,
    #[serde(default)]
    pub capabilities: ModelCapabilities,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FirecrawlConfig {
    #[serde(default)]
    pub api_key_credential: Option<String>,
    #[serde(default)]
    pub env_vars: Vec<String>,
    /// Override base URL (defaults to https://api.firecrawl.dev).
    #[serde(default)]
    pub base_url: Option<String>,
    /// Default number of search results.
    #[serde(default)]
    pub search_limit: Option<u32>,
    /// Max characters of page content to return per scrape.
    #[serde(default)]
    pub max_content_chars: Option<usize>,
}

impl FirecrawlConfig {
    pub fn resolved_base_url(&self) -> String {
        self.base_url
            .clone()
            .filter(|u| !u.trim().is_empty())
            .unwrap_or_else(|| "https://api.firecrawl.dev".to_string())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[derive(Default)]
pub enum ApprovalMode {
    /// Prompt before any non-read-only operation.
    #[default]
    Ask,
    /// Automatically approve permitted operations; still prompt for
    /// restricted/destructive ones.
    Auto,
    /// Reduce prompts further; filesystem boundaries and restricted
    /// operations are still enforced.
    Bypass,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PermissionsConfig {
    /// Directory the agent is allowed to modify by default.
    #[serde(default)]
    pub workspace: Option<String>,
    /// Extra directories the agent may read/write (still subject to
    /// approval policy).
    #[serde(default)]
    pub extra_roots: Vec<String>,
    /// Deny rules: glob-ish substrings matched against resolved paths.
    #[serde(default)]
    pub deny_paths: Vec<String>,
    /// Deny command patterns (substring match, case-insensitive).
    #[serde(default)]
    pub deny_commands: Vec<String>,
    /// Explicitly allowed command prefixes (added to built-in safe list).
    #[serde(default)]
    pub allow_commands: Vec<String>,
    /// Auto-approve file writes inside the workspace.
    #[serde(default)]
    pub auto_approve_writes: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TuiConfig {
    /// Theme name: "dark" (default) or "light".
    #[serde(default)]
    pub theme: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoggingConfig {
    #[serde(default = "default_log_level")]
    pub level: String,
    /// Write logs to <config_dir>/logs/chimpchat.log in addition to stderr.
    #[serde(default)]
    pub file: bool,
}

fn default_log_level() -> String {
    "warn".to_string()
}

impl Default for LoggingConfig {
    fn default() -> Self {
        Self {
            level: default_log_level(),
            file: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolConfig {
    /// Maximum output characters returned to the model per tool call.
    #[serde(default = "default_max_tool_output")]
    pub max_output_chars: usize,
    /// Default command timeout in seconds.
    #[serde(default = "default_cmd_timeout")]
    pub command_timeout_secs: u64,
    /// Maximum file size (bytes) that will be read into context.
    #[serde(default = "default_max_file_bytes")]
    pub max_file_bytes: u64,
}

fn default_max_tool_output() -> usize {
    30_000
}
fn default_cmd_timeout() -> u64 {
    120
}
fn default_max_file_bytes() -> u64 {
    512 * 1024
}

impl Default for ToolConfig {
    fn default() -> Self {
        Self {
            max_output_chars: default_max_tool_output(),
            command_timeout_secs: default_cmd_timeout(),
            max_file_bytes: default_max_file_bytes(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChimpConfig {
    #[serde(default = "default_version")]
    pub version: u32,
    /// Display name of the active model (must match a ModelConfig.name).
    #[serde(default)]
    pub default_model: Option<String>,
    #[serde(default)]
    pub providers: Vec<ProviderConfig>,
    #[serde(default)]
    pub models: Vec<ModelConfig>,
    #[serde(default)]
    pub firecrawl: Option<FirecrawlConfig>,
    #[serde(default)]
    pub permissions: PermissionsConfig,
    #[serde(default)]
    pub approval_mode: ApprovalMode,
    #[serde(default)]
    pub tui: TuiConfig,
    #[serde(default)]
    pub logging: LoggingConfig,
    #[serde(default)]
    pub tools: ToolConfig,
    /// Summarize conversations when they exceed this many messages.
    #[serde(default)]
    pub auto_compact_threshold: Option<usize>,
}

fn default_version() -> u32 {
    CONFIG_VERSION
}

impl Default for ChimpConfig {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            default_model: None,
            providers: Vec::new(),
            models: Vec::new(),
            firecrawl: None,
            permissions: PermissionsConfig::default(),
            approval_mode: ApprovalMode::default(),
            tui: TuiConfig::default(),
            logging: LoggingConfig::default(),
            tools: ToolConfig::default(),
            auto_compact_threshold: Some(200),
        }
    }
}

impl ChimpConfig {
    pub fn validate(&self) -> Result<()> {
        if self.version > CONFIG_VERSION {
            return Err(ChimpError::Config(format!(
                "config version {} is newer than supported version {}",
                self.version, CONFIG_VERSION
            )));
        }
        for p in &self.providers {
            if p.name.trim().is_empty() {
                return Err(ChimpError::Config("provider with empty name".into()));
            }
            if let Some(url) = &p.base_url {
                validate_endpoint_url(url)?;
            }
        }
        let provider_names: std::collections::HashSet<&str> =
            self.providers.iter().map(|p| p.name.as_str()).collect();
        for m in &self.models {
            if m.name.trim().is_empty() || m.model_id.trim().is_empty() {
                return Err(ChimpError::Config("model with empty name/model_id".into()));
            }
            if !provider_names.contains(m.provider.as_str()) {
                return Err(ChimpError::Config(format!(
                    "model '{}' references unknown provider '{}'",
                    m.name, m.provider
                )));
            }
        }
        if let Some(f) = &self.firecrawl {
            if let Some(url) = &f.base_url {
                validate_endpoint_url(url)?;
            }
        }
        Ok(())
    }

    pub fn model_by_name(&self, name: &str) -> Option<&ModelConfig> {
        self.models.iter().find(|m| m.name == name)
    }

    pub fn provider_by_name(&self, name: &str) -> Option<&ProviderConfig> {
        self.providers.iter().find(|p| p.name == name)
    }

    pub fn default_model_config(&self) -> Option<&ModelConfig> {
        self.default_model
            .as_deref()
            .and_then(|n| self.model_by_name(n))
            .or_else(|| self.models.first())
    }

    pub fn to_toml(&self) -> Result<String> {
        toml::to_string_pretty(self).map_err(|e| ChimpError::Config(e.to_string()))
    }

    pub fn from_toml(text: &str) -> Result<Self> {
        let cfg: ChimpConfig =
            toml::from_str(text).map_err(|e| ChimpError::Config(format!("parse error: {e}")))?;
        cfg.validate()?;
        Ok(cfg)
    }
}

pub fn validate_endpoint_url(url: &str) -> Result<()> {
    let url = url.trim();
    if url.is_empty() {
        return Err(ChimpError::Config("empty endpoint URL".into()));
    }
    let parsed = url::Url::parse(url)
        .map_err(|_| ChimpError::Config(format!("invalid endpoint URL: {url}")))?;
    match parsed.scheme() {
        "https" | "http" => {}
        other => {
            return Err(ChimpError::Config(format!(
                "endpoint URL must use http(s), got scheme '{other}'"
            )))
        }
    }
    if parsed.host_str().is_none() {
        return Err(ChimpError::Config(format!(
            "endpoint URL has no host: {url}"
        )));
    }
    Ok(())
}

/// Resolve the platform config directory for chimpchat.
pub fn config_dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(APP_DIR_NAME)
}

pub const APP_DIR_NAME: &str = "chimpchat";

pub fn default_config_path() -> PathBuf {
    config_dir().join(CONFIG_FILE_NAME)
}

/// Ensure the config directory and subdirectories exist.
pub fn ensure_dirs() -> Result<PathBuf> {
    let dir = config_dir();
    for sub in [
        "",
        "conversations",
        "references",
        "logs",
        "cache",
        "exports",
    ] {
        std::fs::create_dir_all(dir.join(sub)).map_err(|e| {
            ChimpError::Fs(format!("cannot create {}: {e}", dir.join(sub).display()))
        })?;
    }
    Ok(dir)
}

#[derive(Debug, Clone)]
pub struct LoadedConfig {
    pub config: ChimpConfig,
    pub path: PathBuf,
    /// True when `--ignorecfg` was used and no file was read or written.
    pub ephemeral: bool,
}

/// Load configuration. When `ignore` is true, returns defaults without
/// touching the filesystem config.
pub fn load(path: Option<&Path>, ignore: bool) -> Result<LoadedConfig> {
    if ignore {
        return Ok(LoadedConfig {
            config: ChimpConfig::default(),
            path: path
                .map(|p| p.to_path_buf())
                .unwrap_or_else(default_config_path),
            ephemeral: true,
        });
    }
    let path = path
        .map(|p| p.to_path_buf())
        .unwrap_or_else(default_config_path);
    let config = if path.exists() {
        let text = std::fs::read_to_string(&path)
            .map_err(|e| ChimpError::Fs(format!("cannot read {}: {e}", path.display())))?;
        let mut cfg = ChimpConfig::from_toml(&text)?;
        if cfg.version < CONFIG_VERSION {
            cfg = migrate(cfg, &path)?;
        }
        cfg
    } else {
        ChimpConfig::default()
    };
    config.validate()?;
    Ok(LoadedConfig {
        config,
        path,
        ephemeral: false,
    })
}

/// Save configuration, creating a `.bak` backup of any existing file.
pub fn save(path: &Path, config: &ChimpConfig) -> Result<()> {
    config.validate()?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| ChimpError::Fs(format!("cannot create {}: {e}", parent.display())))?;
    }
    if path.exists() {
        let backup = path.with_extension("chimpconfig.bak");
        let _ = std::fs::copy(path, &backup);
    }
    let text = config.to_toml()?;
    // Atomic-ish write via temp file + rename.
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text)
        .map_err(|e| ChimpError::Fs(format!("cannot write {}: {e}", tmp.display())))?;
    std::fs::rename(&tmp, path)
        .map_err(|e| ChimpError::Fs(format!("cannot rename {}: {e}", path.display())))?;
    Ok(())
}

fn migrate(cfg: ChimpConfig, path: &Path) -> Result<ChimpConfig> {
    // v0 -> v1: no structural changes yet, just stamp the version.
    let backup = path.with_extension("chimpconfig.bak");
    if path.exists() {
        let _ = std::fs::copy(path, &backup);
    }
    let mut cfg = cfg;
    cfg.version = CONFIG_VERSION;
    save(path, &cfg)?;
    Ok(cfg)
}
