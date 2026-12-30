use std::fmt;

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::ProxyError;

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
        let is_binary = is_binary_body(raw_body);
        let body_text = if is_binary {
            None
        } else {
            std::str::from_utf8(raw_body).ok().map(str::to_owned)
        };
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

pub fn is_binary_body(raw_body: &[u8]) -> bool {
    if raw_body.contains(&0) {
        return true;
    }

    std::str::from_utf8(raw_body).is_err()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlowDetail {
    pub summary: FlowSummary,
    pub request_original: FlowMessageSnapshot,
    pub request_modified: Option<FlowMessageSnapshot>,
    pub response_original: Option<FlowMessageSnapshot>,
    pub response_modified: Option<FlowMessageSnapshot>,
    pub matched_rule_ids: Vec<RuleId>,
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyConfig {
    pub listen_host: String,
    pub listen_port: u16,
    pub max_body_capture_bytes: usize,
    pub allow_insecure_upstream_tls: bool,
    pub tls_passthrough_hosts: Vec<String>,
    pub intercept_enabled: bool,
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
    pub offset: usize,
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
            offset: 0,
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
