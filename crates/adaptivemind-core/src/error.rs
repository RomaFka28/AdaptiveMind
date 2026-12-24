use thiserror::Error;

pub type Result<T> = std::result::Result<T, AdaptiveMindError>;

#[derive(Debug, Error)]
pub enum AdaptiveMindError {
    #[error("storage error: {0}")]
    Storage(#[from] rusqlite::Error),

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    #[error("config parse error: {0}")]
    ConfigParse(#[from] toml::de::Error),

    #[error("config serialize error: {0}")]
    ConfigSerialize(#[from] toml::ser::Error),

    #[error("not found: {0}")]
    NotFound(String),

    #[error("invalid input: {0}")]
    InvalidInput(String),

    #[error("security violation: {0}")]
    SecurityViolation(String),

    #[error("permission denied: {0}")]
    PermissionDenied(String),

    #[error("invalid state transition: {from} -> {to}")]
    InvalidTransition { from: String, to: String },

    #[error("provider error: {0}")]
    Provider(String),

    #[error("conflict: {0}")]
    Conflict(String),
}
