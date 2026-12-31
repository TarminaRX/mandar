mod hyper_client;
#[cfg(feature = "impersonate")]
mod impersonation;

use http::header::{HeaderName, HeaderValue};
use hudsucker::Body;
use hyper_rustls::HttpsConnector;
use hyper_util::client::legacy::connect::HttpConnector;
use tokio::io::{AsyncRead, AsyncWrite};

use crate::error::ProxyError;
use crate::types::{HttpHeader, ImpersonationProfileInfo, ProxyConfig};

pub(crate) use hyper_client::build_upstream_https_connector;
use hyper_client::{
    build_http1_client, build_hyper_client, open_websocket_with_hyper, send_with_hyper, HyperClient,
};
#[cfg(feature = "impersonate")]
use impersonation::Impersonator;

pub(crate) struct UpstreamRequest {
    pub(crate) method: String,
    pub(crate) url: String,
    pub(crate) headers: Vec<HttpHeader>,
    /// A `Host` value to send instead of the URL's own. `headers` never decides it.
    pub(crate) host_override: Option<String>,
    pub(crate) body: Vec<u8>,
}

pub(crate) struct UpstreamResponse {
    pub(crate) status: u16,
    pub(crate) headers: Vec<HttpHeader>,
    pub(crate) body: Body,
}

pub(crate) enum WebSocketResponse {
    Accepted {
        headers: Vec<HttpHeader>,
        connection: Box<dyn WebSocketConnection>,
    },
    Refused(UpstreamResponse),
}

/// The raw byte stream after a WebSocket handshake.
pub(crate) trait WebSocketConnection: AsyncRead + AsyncWrite + Send + Unpin {}

impl<T: AsyncRead + AsyncWrite + Send + Unpin> WebSocketConnection for T {}

#[derive(Clone)]
pub(crate) struct UpstreamTransport {
    hyper_client: HyperClient,
    http1_client: HyperClient,
    #[cfg(feature = "impersonate")]
    impersonator: Option<Impersonator>,
}

impl UpstreamTransport {
    pub(crate) fn new(
        connector: HttpsConnector<HttpConnector>,
        config: &ProxyConfig,
    ) -> Result<Self, ProxyError> {
        Ok(Self {
            hyper_client: build_hyper_client(connector),
            http1_client: build_http1_client(config.allow_insecure_upstream_tls)?,
            #[cfg(feature = "impersonate")]
            impersonator: Impersonator::from_config(config)?,
        })
    }

    pub(crate) async fn send(
        &self,
        request: UpstreamRequest,
    ) -> Result<UpstreamResponse, ProxyError> {
        #[cfg(feature = "impersonate")]
        if let Some(impersonator) = &self.impersonator {
            if let Some(profile) = impersonator.profile_for(&request) {
                return impersonator.send(request, profile).await;
            }
        }

        // Over HTTP/2 the server would see both names, because hyper takes `:authority` from the URL.
        let client = if request.host_override.is_some() {
            &self.http1_client
        } else {
            &self.hyper_client
        };
        send_with_hyper(client, request).await
    }

    pub(crate) async fn open_websocket(
        &self,
        handshake: UpstreamRequest,
    ) -> Result<WebSocketResponse, ProxyError> {
        #[cfg(feature = "impersonate")]
        if let Some(impersonator) = &self.impersonator {
            if let Some(profile) = impersonator.profile_for(&handshake) {
                return impersonator.open_websocket(handshake, profile).await;
            }
        }

        open_websocket_with_hyper(&self.http1_client, handshake).await
    }
}

#[cfg(feature = "impersonate")]
pub(crate) fn available_impersonation_profiles() -> Vec<ImpersonationProfileInfo> {
    impersonation::profile_catalog()
}

#[cfg(not(feature = "impersonate"))]
pub(crate) fn available_impersonation_profiles() -> Vec<ImpersonationProfileInfo> {
    Vec::new()
}

pub(crate) fn headers_from_http(headers: &http::HeaderMap) -> Vec<HttpHeader> {
    headers
        .iter()
        .map(|(name, value)| HttpHeader {
            name: name.as_str().to_owned(),
            value: String::from_utf8_lossy(value.as_bytes()).into_owned(),
        })
        .collect()
}

/// Drops the "proxy error" prefix, which callers add themselves or do not want.
pub(crate) fn upstream_error_message(error: ProxyError) -> String {
    match error {
        ProxyError::Proxy(message) => message,
        other => other.to_string(),
    }
}

fn forwarded_headers(headers: &[HttpHeader]) -> Vec<(HeaderName, HeaderValue)> {
    valid_headers_except(headers, is_skipped_upstream_header)
}

fn websocket_headers(headers: &[HttpHeader]) -> Vec<(HeaderName, HeaderValue)> {
    valid_headers_except(headers, is_skipped_websocket_header)
}

fn valid_headers_except(
    headers: &[HttpHeader],
    is_skipped: fn(&str) -> bool,
) -> Vec<(HeaderName, HeaderValue)> {
    let mut forwarded = Vec::with_capacity(headers.len());
    for header in headers {
        if is_skipped(&header.name) {
            continue;
        }

        let Ok(header_name) = HeaderName::from_bytes(header.name.as_bytes()) else {
            continue;
        };
        let Ok(header_value) = HeaderValue::from_bytes(header.value.as_bytes()) else {
            continue;
        };
        forwarded.push((header_name, header_value));
    }
    forwarded
}

fn is_skipped_websocket_header(name: &str) -> bool {
    let asks_for_the_upgrade =
        name.eq_ignore_ascii_case("connection") || name.eq_ignore_ascii_case("upgrade");
    is_skipped_upstream_header(name) && !asks_for_the_upgrade
}

fn is_skipped_upstream_header(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "host"
            | "connection"
            | "proxy-connection"
            | "keep-alive"
            | "proxy-authenticate"
            | "proxy-authorization"
            | "te"
            | "trailer"
            | "upgrade"
            | "transfer-encoding"
            | "content-length"
    )
}
