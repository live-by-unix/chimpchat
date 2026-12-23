use thiserror::Error;

#[derive(Debug, Error)]
pub enum ChimpError {
    #[error("configuration error: {0}")]
    Config(String),

    #[error("credential error: {0}")]
    Credential(String),

    #[error("provider error ({provider}): {message}")]
    Provider { provider: String, message: String },

    #[error("network error: {0}")]
    Network(String),

    #[error("rate limited by provider; retry after {retry_after_secs:?}s")]
    RateLimited { retry_after_secs: Option<u64> },

    #[error("authentication failed: {0}")]
    Auth(String),

    #[error("permission denied: {0}")]
    PermissionDenied(String),

    #[error("operation cancelled")]
    Cancelled,

    #[error("timeout after {0:?}")]
    Timeout(std::time::Duration),

    #[error("filesystem error: {0}")]
    Fs(String),

    #[error("tool error: {0}")]
    Tool(String),

    #[error("invalid input: {0}")]
    InvalidInput(String),

    #[error("internal error: {0}")]
    Internal(String),
}

impl ChimpError {
    pub fn provider(provider: &str, message: impl Into<String>) -> Self {
        ChimpError::Provider {
            provider: provider.to_string(),
            message: message.into(),
        }
    }
}

impl From<std::io::Error> for ChimpError {
    fn from(e: std::io::Error) -> Self {
        ChimpError::Fs(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, ChimpError>;
