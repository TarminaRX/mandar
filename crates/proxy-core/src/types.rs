use std::fmt;

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine;
use http::header::{HeaderName, HeaderValue};
use http::uri::Uri;
use http::Method;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::codec::{decode_body, extract_content_encoding};
use crate::error::ProxyError;

const MAX_READABLE_BODY_DECODE_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct FlowId(pub u64);

impl fmt::Display for FlowId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RuleId(pub String);

impl RuleId {
    pub fn new() -> Self {
        Self(Uuid::new_v4().to_string())
    }
}

impl Default for RuleId {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Display for RuleId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ListenPort(pub u16);

impl ListenPort {
    pub fn new(port: u16) -> Result<Self, ProxyError> {
        if port == 0 {
            return Err(ProxyError::Validation(
                "listen port must be between 1 and 65535".to_owned(),
            ));
        }

        Ok(Self(port))
    }

    pub const fn value(self) -> u16 {
        self.0
    }
}

impl fmt::Display for ListenPort {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Direction {
    Request,
    Response,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HttpHeader {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlowSummary {
    pub id: FlowId,
    pub started_at_ms: i64,
    pub method: String,
    pub scheme: String,
    pub host: String,
    pub port: u16,
    pub path: String,
    pub query: Option<String>,
    pub protocol: String,
    pub status: Option<u16>,
    pub mime_type: Option<String>,
    pub request_bytes: usize,
    pub response_bytes: usize,
    pub ttfb_ms: Option<u64>,
    pub total_ms: Option<u64>,
    pub auto_modified: bool,
    pub manual_modified: bool,
    pub dropped: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlowMessageSnapshot {
    pub headers: Vec<HttpHeader>,
    pub body_text: Option<String>,
    pub body_base64: String,
    pub is_binary: bool,
    pub size_bytes: usize,
}

impl FlowMessageSnapshot {
    pub fn from_parts(headers: Vec<HttpHeader>, raw_body: &[u8]) -> Self {
        let body_text = extract_readable_body_text(&headers, raw_body);
        let is_binary = body_text.is_none();
        let body_base64 = BASE64_STANDARD.encode(raw_body);

        Self {
            headers,
            body_text,
            body_base64,
            is_binary,
            size_bytes: raw_body.len(),
        }
    }

    pub fn body_bytes(&self) -> Result<Vec<u8>, ProxyError> {
        if self.body_base64.is_empty() {
            return Ok(Vec::new());
        }

        BASE64_STANDARD
            .decode(&self.body_base64)
            .map_err(|error| ProxyError::Validation(format!("invalid base64 body: {error}")))
    }
}

fn extract_readable_body_text(headers: &[HttpHeader], raw_body: &[u8]) -> Option<String> {
    let content_encoding = extract_content_encoding(headers);
    let decode_result = decode_body(content_encoding, raw_body, MAX_READABLE_BODY_DECODE_BYTES);
    // Truncated captures and mislabeled bodies fail to decode, so judge their raw bytes instead.
    let readable_body = match decode_result {
        Ok(decoded_body) => decoded_body,
        Err(_) => raw_body.to_vec(),
    };

    if is_binary_body(&readable_body) {
        return None;
    }

    String::from_utf8(readable_body).ok()
}

pub fn is_binary_body(raw_body: &[u8]) -> bool {
    if raw_body.contains(&0) {
        return true;
    }

    std::str::from_utf8(raw_body).is_err()
}

/// The first lines before any rule or manual edit. `FlowSummary` holds the final ones.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OriginalStartLine {
    pub method: String,
    pub url: String,
    pub status: Option<u16>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlowDetail {
    pub summary: FlowSummary,
    /// Null for flows captured before Mandar kept it.
    pub original_start_line: Option<OriginalStartLine>,
    pub request_original: FlowMessageSnapshot,
    pub request_modified: Option<FlowMessageSnapshot>,
    pub response_original: Option<FlowMessageSnapshot>,
    pub response_modified: Option<FlowMessageSnapshot>,
    pub matched_rule_ids: Vec<RuleId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RepeaterSendId(pub String);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RepeaterBody {
    Text { text: String },
    Binary { base64: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepeaterRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<HttpHeader>,
    pub body: RepeaterBody,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepeaterResponse {
    pub status: u16,
    pub message: FlowMessageSnapshot,
    pub body_truncated: bool,
    pub total_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct WebSocketMessageId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WebSocketSender {
    Client,
    Server,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WebSocketMessageKind {
    Text,
    Binary,
    Close,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapturedWebSocketMessage {
    pub sender: WebSocketSender,
    pub kind: WebSocketMessageKind,
    pub captured_at_ms: i64,
    /// Cut off at the body capture limit, while `size_bytes` is always the full size.
    pub payload: Vec<u8>,
    pub size_bytes: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebSocketMessageSummary {
    pub id: WebSocketMessageId,
    pub sender: WebSocketSender,
    pub kind: WebSocketMessageKind,
    pub captured_at_ms: i64,
    pub size_bytes: usize,
    pub preview: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebSocketMessagePage {
    pub messages: Vec<WebSocketMessageSummary>,
    pub has_more: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum WebSocketPayload {
    Text { text: String },
    Binary { base64: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebSocketMessageDetail {
    pub summary: WebSocketMessageSummary,
    pub payload: WebSocketPayload,
    pub is_truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingIntercept {
    pub flow_id: FlowId,
    pub direction: Direction,
    pub started_at_ms: i64,
    pub method: String,
    pub url: String,
    pub protocol: String,
    pub status: Option<u16>,
    pub headers: Vec<HttpHeader>,
    pub body_text: Option<String>,
    pub body_base64: String,
    pub is_binary: bool,
    pub body_truncated: bool,
}

impl PendingIntercept {
    #[allow(clippy::too_many_arguments)]
    pub fn from_snapshot(
        flow_id: FlowId,
        direction: Direction,
        started_at_ms: i64,
        method: String,
        url: String,
        protocol: String,
        status: Option<u16>,
        snapshot: FlowMessageSnapshot,
        body_truncated: bool,
    ) -> Self {
        Self {
            flow_id,
            direction,
            started_at_ms,
            method,
            url,
            protocol,
            status,
            headers: snapshot.headers,
            body_text: snapshot.body_text,
            body_base64: snapshot.body_base64,
            is_binary: snapshot.is_binary,
            body_truncated,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum InterceptDecision {
    ForwardOriginal,
    ForwardModified {
        method: Option<String>,
        url: Option<String>,
        status: Option<u16>,
        headers: Vec<HttpHeader>,
        body_text: Option<String>,
        body_base64: Option<String>,
    },
    ForwardAndInterceptResponse {
        method: Option<String>,
        url: Option<String>,
        headers: Vec<HttpHeader>,
        body_text: Option<String>,
        body_base64: Option<String>,
    },
    Drop,
}

impl InterceptDecision {
    pub fn replaces_body(&self) -> bool {
        match self {
            Self::ForwardModified {
                body_text,
                body_base64,
                ..
            }
            | Self::ForwardAndInterceptResponse {
                body_text,
                body_base64,
                ..
            } => body_text.is_some() || body_base64.is_some(),
            Self::ForwardOriginal | Self::Drop => false,
        }
    }

    /// Checked before the message is released, so a typing mistake can still be corrected.
    pub fn validate(&self) -> Result<(), ProxyError> {
        let (method, url, status, headers, body_base64) = match self {
            Self::ForwardOriginal | Self::Drop => return Ok(()),
            Self::ForwardModified {
                method,
                url,
                status,
                headers,
                body_base64,
                ..
            } => (method, url, *status, headers, body_base64),
            Self::ForwardAndInterceptResponse {
                method,
                url,
                headers,
                body_base64,
                ..
            } => (method, url, None, headers, body_base64),
        };

        if let Some(method) = method {
            validate_edited_method(method)?;
        }
        if let Some(url) = url {
            validate_edited_url(url)?;
        }
        if let Some(status) = status {
            validate_edited_status(status)?;
        }
        for header in headers {
            validate_edited_header(header)?;
        }
        if let Some(body_base64) = body_base64 {
            BASE64_STANDARD.decode(body_base64).map_err(|error| {
                ProxyError::Validation(format!("invalid edited body base64: {error}"))
            })?;
        }
        Ok(())
    }
}

fn validate_edited_method(method: &str) -> Result<(), ProxyError> {
    Method::from_bytes(method.trim().as_bytes())
        .map(|_| ())
        .map_err(|_| ProxyError::Validation(format!("'{method}' is not a valid method")))
}

fn validate_edited_url(url: &str) -> Result<(), ProxyError> {
    let invalid_url = || ProxyError::Validation(format!("'{url}' is not a valid address"));
    let uri: Uri = url.trim().parse().map_err(|_| invalid_url())?;
    let is_web_address = matches!(uri.scheme_str(), Some("http" | "https"));
    let is_parseable = url::Url::parse(url.trim()).is_ok();
    if !is_web_address || !is_parseable {
        return Err(invalid_url());
    }
    Ok(())
}

// 1xx only announces a later response, so a client would keep waiting for the real one.
fn validate_edited_status(status: u16) -> Result<(), ProxyError> {
    if !(200..=599).contains(&status) {
        return Err(ProxyError::Validation(format!(
            "status {status} must be between 200 and 599"
        )));
    }
    Ok(())
}

fn validate_edited_header(header: &HttpHeader) -> Result<(), ProxyError> {
    if HeaderName::from_bytes(header.name.as_bytes()).is_err() {
        return Err(ProxyError::Validation(format!(
            "'{}' is not a valid header name",
            header.name
        )));
    }
    if HeaderValue::from_bytes(header.value.as_bytes()).is_err() {
        return Err(ProxyError::Validation(format!(
            "the value of header '{}' contains invalid characters",
            header.name
        )));
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConditionField {
    Host,
    Path,
    Method,
    Query,
    Header,
    Body,
    StatusCode,
    ContentType,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MatchMode {
    Exact,
    Contains,
    Glob,
    Regex,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Condition {
    pub field: ConditionField,
    pub header_name: Option<String>,
    pub match_mode: MatchMode,
    pub value: String,
    pub case_sensitive: bool,
    pub negate: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RuleActionMode {
    Include,
    Exclude,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Combinator {
    All,
    Any,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InterceptRule {
    pub id: RuleId,
    pub name: String,
    pub enabled: bool,
    pub sort_order: i32,
    pub direction: Direction,
    pub action: RuleActionMode,
    pub combinator: Combinator,
    pub conditions: Vec<Condition>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum JsonPatchOp {
    Set,
    Remove,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum RewriteAction {
    SetHeader {
        name: String,
        value: String,
    },
    AddHeader {
        name: String,
        value: String,
    },
    RemoveHeader {
        name: String,
    },
    ReplaceInHeader {
        name: String,
        pattern: String,
        replacement: String,
        is_regex: bool,
    },
    RewritePath {
        pattern: String,
        replacement: String,
        is_regex: bool,
    },
    SetQueryParam {
        key: String,
        value: String,
    },
    RemoveQueryParam {
        key: String,
    },
    ReplaceBody {
        pattern: String,
        replacement: String,
        is_regex: bool,
    },
    PatchJson {
        pointer: String,
        op: JsonPatchOp,
        value_json: Option<String>,
    },
    SetStatus {
        code: u16,
    },
    MockResponse {
        status: u16,
        headers: Vec<HttpHeader>,
        body: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RewriteRule {
    pub id: RuleId,
    pub name: String,
    pub enabled: bool,
    pub sort_order: i32,
    pub direction: Direction,
    pub stop_on_match: bool,
    pub combinator: Combinator,
    pub conditions: Vec<Condition>,
    pub actions: Vec<RewriteAction>,
}

/// Stored in saved settings, so a published variant must never be renamed or removed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ImpersonationProfile {
    Chrome154,
    Chrome151,
    Chrome146,
    Firefox160,
    Firefox153,
    Firefox147,
    Safari270,
    Safari260,
    Safari260Ios,
    Safari184,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ImpersonatedBrowser {
    #[default]
    MatchClient,
    Profile {
        profile: ImpersonationProfile,
    },
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImpersonationConfig {
    pub enabled: bool,
    pub browser: ImpersonatedBrowser,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImpersonationProfileInfo {
    pub profile: ImpersonationProfile,
    pub label: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyConfig {
    pub listen_host: String,
    pub listen_port: u16,
    pub max_body_capture_bytes: usize,
    pub allow_insecure_upstream_tls: bool,
    pub tls_passthrough_hosts: Vec<String>,
    pub intercept_enabled: bool,
    #[serde(default)]
    pub impersonation: ImpersonationConfig,
}

impl Default for ProxyConfig {
    fn default() -> Self {
        Self {
            listen_host: "127.0.0.1".to_owned(),
            listen_port: 8080,
            max_body_capture_bytes: 10 * 1024 * 1024,
            allow_insecure_upstream_tls: false,
            tls_passthrough_hosts: Vec::new(),
            intercept_enabled: false,
            impersonation: ImpersonationConfig::default(),
        }
    }
}

impl ProxyConfig {
    pub fn validate(&self) -> Result<(), ProxyError> {
        if self.listen_host.trim().is_empty() {
            return Err(ProxyError::Validation(
                "listen host must not be empty".to_owned(),
            ));
        }

        ListenPort::new(self.listen_port)?;

        if self.max_body_capture_bytes == 0 {
            return Err(ProxyError::Validation(
                "max body capture bytes must be greater than zero".to_owned(),
            ));
        }

        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaInfo {
    pub common_name: String,
    pub fingerprint_sha256: String,
    pub valid_from_ms: i64,
    pub valid_to_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyStatus {
    pub running: bool,
    pub listen_host: String,
    pub listen_port: u16,
    pub pending_intercepts: usize,
    pub ca_info: Option<CaInfo>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StatusClass {
    #[serde(rename = "2xx")]
    TwoXx,
    #[serde(rename = "3xx")]
    ThreeXx,
    #[serde(rename = "4xx")]
    FourXx,
    #[serde(rename = "5xx")]
    FiveXx,
}

impl StatusClass {
    pub fn matches(self, status: u16) -> bool {
        match self {
            Self::TwoXx => (200..300).contains(&status),
            Self::ThreeXx => (300..400).contains(&status),
            Self::FourXx => (400..500).contains(&status),
            Self::FiveXx => (500..600).contains(&status),
        }
    }

    pub fn from_status(status: u16) -> Option<Self> {
        match status {
            200..=299 => Some(Self::TwoXx),
            300..=399 => Some(Self::ThreeXx),
            400..=499 => Some(Self::FourXx),
            500..=599 => Some(Self::FiveXx),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlowQuery {
    pub host: Option<String>,
    pub method: Option<String>,
    pub status_class: Option<StatusClass>,
    pub search: Option<String>,
    pub modified_only: bool,
    pub limit: usize,
    pub before_id: Option<FlowId>,
}

impl Default for FlowQuery {
    fn default() -> Self {
        Self {
            host: None,
            method: None,
            status_class: None,
            search: None,
            modified_only: false,
            limit: 200,
            before_id: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlowBatchEvent {
    pub flows: Vec<FlowSummary>,
    pub cleared: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum InterceptEvent {
    /// Everything paused right now. It replaces whatever a subscriber knew before.
    Snapshot {
        pending: Vec<PendingIntercept>,
    },
    Queued {
        intercept: PendingIntercept,
    },
    Resolved {
        flow_id: FlowId,
        direction: Direction,
    },
    TimedOut {
        flow_id: FlowId,
        direction: Direction,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleTestInput {
    pub direction: Direction,
    pub method: String,
    pub url: String,
    pub status: Option<u16>,
    pub headers: Vec<HttpHeader>,
    pub body_text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MockResponse {
    pub status: u16,
    pub headers: Vec<HttpHeader>,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleTestMessage {
    pub method: String,
    pub url: String,
    pub status: Option<u16>,
    pub headers: Vec<HttpHeader>,
    pub body_text: Option<String>,
    pub mock_response: Option<MockResponse>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleTestResult {
    pub intercept_matched: bool,
    pub matched_intercept_rule_ids: Vec<RuleId>,
    pub matched_rewrite_rule_ids: Vec<RuleId>,
    pub modified: bool,
    pub output: RuleTestMessage,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::encode_body;

    const JSON_BODY: &str = r#"{"message":"hello mandar","items":[1,2,3]}"#;

    fn encoding_header(content_encoding: &str) -> Vec<HttpHeader> {
        vec![HttpHeader {
            name: "content-encoding".to_owned(),
            value: content_encoding.to_owned(),
        }]
    }

    #[test]
    fn compressed_text_is_readable_and_keeps_original_bytes() {
        for content_encoding in ["gzip", "deflate", "br", "zstd", "gzip, br"] {
            let compressed_body =
                encode_body(Some(content_encoding), JSON_BODY.as_bytes()).expect("encode body");

            let snapshot = FlowMessageSnapshot::from_parts(
                encoding_header(content_encoding),
                &compressed_body,
            );

            assert!(!snapshot.is_binary, "{content_encoding}");
            assert_eq!(snapshot.body_text.as_deref(), Some(JSON_BODY));
            assert_eq!(snapshot.size_bytes, compressed_body.len());
            assert_eq!(snapshot.body_bytes().expect("body bytes"), compressed_body);
        }
    }

    #[test]
    fn compressed_binary_content_stays_binary() {
        let image_bytes = [0x89_u8, b'P', b'N', b'G', 0, 0, 255];
        let compressed_body = encode_body(Some("gzip"), &image_bytes).expect("encode body");

        let snapshot = FlowMessageSnapshot::from_parts(encoding_header("gzip"), &compressed_body);

        assert!(snapshot.is_binary);
        assert_eq!(snapshot.body_text, None);
    }

    #[test]
    fn truncated_compressed_body_stays_binary() {
        for content_encoding in ["gzip", "deflate", "br", "zstd"] {
            let compressed_body =
                encode_body(Some(content_encoding), JSON_BODY.as_bytes()).expect("encode body");
            let truncated_body = &compressed_body[..compressed_body.len() / 2];

            let snapshot =
                FlowMessageSnapshot::from_parts(encoding_header(content_encoding), truncated_body);

            assert!(snapshot.is_binary, "{content_encoding}");
            assert_eq!(snapshot.body_bytes().expect("body bytes"), truncated_body);
        }
    }

    #[test]
    fn plain_text_with_wrong_encoding_header_stays_readable() {
        for content_encoding in ["gzip", "zstd", "made-up"] {
            let snapshot = FlowMessageSnapshot::from_parts(
                encoding_header(content_encoding),
                JSON_BODY.as_bytes(),
            );

            assert!(!snapshot.is_binary, "{content_encoding}");
            assert_eq!(snapshot.body_text.as_deref(), Some(JSON_BODY));
        }
    }

    #[test]
    fn empty_body_with_encoding_header_is_not_binary() {
        for content_encoding in ["gzip", "deflate", "br", "zstd"] {
            let snapshot = FlowMessageSnapshot::from_parts(encoding_header(content_encoding), &[]);

            assert!(!snapshot.is_binary, "{content_encoding}");
            assert_eq!(snapshot.body_text.as_deref(), Some(""));
        }
    }

    #[test]
    fn config_saved_before_impersonation_existed_still_loads() {
        let saved_config = r#"{
            "listenHost": "127.0.0.1",
            "listenPort": 8080,
            "maxBodyCaptureBytes": 1024,
            "allowInsecureUpstreamTls": false,
            "tlsPassthroughHosts": [],
            "interceptEnabled": false
        }"#;

        let config: ProxyConfig = serde_json::from_str(saved_config).expect("parse old config");

        assert_eq!(config.impersonation, ImpersonationConfig::default());
        assert!(!config.impersonation.enabled);
    }

    #[test]
    fn impersonation_config_uses_the_frontend_field_names() {
        let impersonation = ImpersonationConfig {
            enabled: true,
            browser: ImpersonatedBrowser::Profile {
                profile: ImpersonationProfile::Safari260Ios,
            },
        };

        assert_eq!(
            serde_json::to_value(impersonation).expect("serialize config"),
            serde_json::json!({
                "enabled": true,
                "browser": { "kind": "profile", "profile": "safari260Ios" }
            })
        );
    }
}
