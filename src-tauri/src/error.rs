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
struct SerializedError {
    code: &'static str,
    message: String,
}

impl Serialize for AppError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let code = match self {
            AppError::Database(_) => "DATABASE_ERROR",
            AppError::Serialization(_) => "SERIALIZATION_ERROR",
            AppError::Window(_) => "WINDOW_ERROR",
            AppError::Hotkey(_) => "HOTKEY_ERROR",
            AppError::Io(_) => "IO_ERROR",
            AppError::StateLock(_) => "STATE_LOCK_ERROR",
            AppError::Network(_) => "NETWORK_ERROR",
            AppError::RateLimited(_) => "RATE_LIMITED",
            AppError::AssetBlocked(_) => "ASSET_BLOCKED",
            AppError::InvalidInput(_) => "INVALID_INPUT",
            AppError::Unauthorized(_) => "UNAUTHORIZED",
            AppError::CloudflareBlocked(_) => "CLOUDFLARE_BLOCKED",
            AppError::Crypto(_) => "CRYPTO_ERROR",
        };
        let payload = SerializedError {
            code,
            message: self.to_string(),
        };
        payload.serialize(serializer)
    }
}

pub type AppResult<T> = Result<T, AppError>;
