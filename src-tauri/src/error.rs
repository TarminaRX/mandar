use proxy_core::ProxyError;
use serde::Serialize;

use crate::keychain::KeychainError;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IpcError {
    pub code: String,
    pub message: String,
    pub details: Option<String>,
}

impl IpcError {
    pub fn new(
        code: impl Into<String>,
        message: impl Into<String>,
        details: Option<String>,
    ) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            details,
        }
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new("not_found", message, None)
    }
}

impl From<KeychainError> for IpcError {
    fn from(error: KeychainError) -> Self {
        let code = match &error {
            KeychainError::Cancelled => "keychain_cancelled",
            KeychainError::Certificate(_)
            | KeychainError::Io(_)
            | KeychainError::CommandFailed(_)
            | KeychainError::StillUntrusted
            | KeychainError::StillTrusted => "keychain_error",
        };

        Self::new(code, error.to_string(), None)
    }
}

impl From<ProxyError> for IpcError {
    fn from(error: ProxyError) -> Self {
        let code = match &error {
            ProxyError::Storage(_) => "storage_error",
            ProxyError::InvalidRule(_) => "invalid_rule",
            ProxyError::InvalidRegex(_) => "invalid_regex",
            ProxyError::InvalidJsonPointer(_) => "invalid_json_pointer",
            ProxyError::Codec(_) => "codec_error",
            ProxyError::InterceptNotFound(_) => "intercept_not_found",
            ProxyError::InterceptClosed => "intercept_closed",
            ProxyError::Ca(_) => "ca_error",
            ProxyError::Proxy(_) => "proxy_error",
            ProxyError::RepeaterFailed(_) => "repeater_failed",
            ProxyError::RepeaterCancelled => "repeater_cancelled",
            ProxyError::Io(_) => "io_error",
            ProxyError::Validation(_) => "validation_error",
        };

        Self {
            code: code.to_owned(),
            message: error.to_string(),
            details: None,
        }
    }
}
