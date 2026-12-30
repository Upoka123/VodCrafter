use serde::Serialize;

/// Errors carry a stable `code` so the UI, the assistant and MCP clients can react to the
/// kind of failure rather than parsing the message.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0} not found")]
    NotFound(String),
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    Conflict(String),
    #[error("cancelled")]
    Cancelled,
    #[error("ffmpeg: {0}")]
    Ffmpeg(String),
    #[error("AI worker: {0}")]
    Worker(String),
    #[error("language model: {0}")]
    Llm(String),
    #[error("renderer: {0}")]
    Render(String),
    #[error("database: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("invalid data: {0}")]
    Json(#[from] serde_json::Error),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Serialize)]
pub struct ErrorBody {
    pub code: &'static str,
    pub message: String,
}

impl Error {
    pub fn code(&self) -> &'static str {
        match self {
            Error::NotFound(_) => "not_found",
            Error::Invalid(_) => "invalid",
            Error::Conflict(_) => "conflict",
            Error::Cancelled => "cancelled",
            Error::Ffmpeg(_) => "ffmpeg",
            Error::Worker(_) => "worker",
            Error::Llm(_) => "llm",
            Error::Render(_) => "render",
            Error::Db(_) => "database",
            Error::Io(_) => "io",
            Error::Json(_) => "json",
        }
    }
    pub fn body(&self) -> ErrorBody {
        ErrorBody { code: self.code(), message: self.to_string() }
    }
    pub fn invalid(msg: impl Into<String>) -> Self {
        Error::Invalid(msg.into())
    }
}
