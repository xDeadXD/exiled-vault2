use serde::Serialize;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("Database error: {0}")]
    Database(#[from] rusqlite::Error),

    #[error("Serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    #[error("Window error: {0}")]
    Window(String),

    #[error("Hotkey error: {0}")]
    Hotkey(String),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Internal state lock error: {0}")]
    StateLock(String),

    #[error("Network error: {0}")]
    Network(String),

    #[error("Rate limited: {0}")]
    RateLimited(String),

    #[error("{message}")]
    RateLimitedRetry {
        retry_after_secs: u64,
        message: String,
    },

    #[error("Search cancelled")]
    Cancelled,

    #[error("Asset request blocked: {0}")]
    AssetBlocked(String),

    #[error("Invalid input: {0}")]
    InvalidInput(String),

    #[error("Authentication required: {0}")]
    Unauthorized(String),

    #[error("Cloudflare verification required: {0}")]
    CloudflareBlocked(String),

    #[error("Encryption error: {0}")]
    Crypto(String),
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SerializedError {
    code: &'static str,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    retry_after_secs: Option<u64>,
}

impl Serialize for AppError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let (code, retry_after_secs) = match self {
            AppError::Database(_) => ("DATABASE_ERROR", None),
            AppError::Serialization(_) => ("SERIALIZATION_ERROR", None),
            AppError::Window(_) => ("WINDOW_ERROR", None),
            AppError::Hotkey(_) => ("HOTKEY_ERROR", None),
            AppError::Io(_) => ("IO_ERROR", None),
            AppError::StateLock(_) => ("STATE_LOCK_ERROR", None),
            AppError::Network(_) => ("NETWORK_ERROR", None),
            AppError::RateLimited(_) => ("RATE_LIMITED", None),
            AppError::RateLimitedRetry {
                retry_after_secs, ..
            } => ("RATE_LIMITED", Some(*retry_after_secs)),
            AppError::Cancelled => ("CANCELLED", None),
            AppError::AssetBlocked(_) => ("ASSET_BLOCKED", None),
            AppError::InvalidInput(_) => ("INVALID_INPUT", None),
            AppError::Unauthorized(_) => ("UNAUTHORIZED", None),
            AppError::CloudflareBlocked(_) => ("CLOUDFLARE_BLOCKED", None),
            AppError::Crypto(_) => ("CRYPTO_ERROR", None),
        };
        let payload = SerializedError {
            code,
            message: self.to_string(),
            retry_after_secs,
        };
        payload.serialize(serializer)
    }
}

pub type AppResult<T> = Result<T, AppError>;
