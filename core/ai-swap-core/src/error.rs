use thiserror::Error;

#[derive(Debug, Error, uniffi::Error)]
pub enum CoreError {
    #[error(
        "{app_name} ({bundle_id}) did not quit cleanly within the timeout; aborting switch to protect app data"
    )]
    AppQuitTimedOut { app_name: String, bundle_id: String },

    #[error("Account '{query}' not found for {provider}")]
    AccountNotFound { provider: String, query: String },

    #[error("An account labeled '{label}' already exists for {provider}")]
    AccountAlreadyExists { provider: String, label: String },

    #[error("No active session detected for {provider}: {detail}")]
    NoActiveSession { provider: String, detail: String },

    #[error("Reserve floor must be between 0 and 95 percent (got {percent})")]
    InvalidReserveFloor { percent: u8 },

    #[error("Keychain error: {message}")]
    Keychain { message: String },

    #[error("I/O error: {message}")]
    Io { message: String },

    #[error("Serialization error: {message}")]
    Serialization { message: String },

    #[error("Process lifecycle error: {message}")]
    Process { message: String },

    #[error("Rex scripting error: {message}")]
    Rex { message: String },

    #[error("Usage polling error: {message}")]
    Usage { message: String },

    #[error("Import error: {message}")]
    Import { message: String },
}

impl From<std::io::Error> for CoreError {
    fn from(value: std::io::Error) -> Self {
        Self::Io {
            message: value.to_string(),
        }
    }
}

impl From<serde_json::Error> for CoreError {
    fn from(value: serde_json::Error) -> Self {
        Self::Serialization {
            message: value.to_string(),
        }
    }
}

pub type CoreResult<T> = Result<T, CoreError>;
