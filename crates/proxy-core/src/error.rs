use thiserror::Error;

use crate::types::FlowId;

#[derive(Debug, Error)]
pub enum ProxyError {
    #[error("storage error: {0}")]
    Storage(String),

    #[error("invalid rule: {0}")]
    InvalidRule(String),

    #[error("invalid regex: {0}")]
    InvalidRegex(String),

    #[error("invalid JSON pointer: {0}")]
    InvalidJsonPointer(String),

    #[error("codec error: {0}")]
    Codec(String),

    #[error("intercept flow {0} not found")]
    InterceptNotFound(FlowId),

    #[error("intercept channel closed")]
    InterceptClosed,

    #[error("CA error: {0}")]
    Ca(String),

    #[error("proxy error: {0}")]
    Proxy(String),

    #[error("{0}")]
    RepeaterFailed(String),

    #[error("request cancelled")]
    RepeaterCancelled,

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("validation error: {0}")]
    Validation(String),
}

impl From<rusqlite::Error> for ProxyError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Storage(error.to_string())
    }
}
