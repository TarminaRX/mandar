mod hyper_client;
#[cfg(feature = "impersonate")]
mod impersonation;

use http::header::{HeaderName, HeaderValue};
use hudsucker::Body;
use hyper_rustls::HttpsConnector;
use hyper_util::client::legacy::connect::HttpConnector;

use crate::error::ProxyError;
use crate::types::{HttpHeader, ImpersonationProfileInfo, ProxyConfig};

pub(crate) use hyper_client::build_upstream_https_connector;
use hyper_client::{build_hyper_client, send_with_hyper, HyperClient};
#[cfg(feature = "impersonate")]
use impersonation::Impersonator;

pub(crate) struct UpstreamRequest {
    pub(crate) method: String,
    pub(crate) url: String,
    pub(crate) headers: Vec<HttpHeader>,
    pub(crate) body: Vec<u8>,
}

pub(crate) struct UpstreamResponse {
    pub(crate) status: u16,
    pub(crate) headers: Vec<HttpHeader>,
    pub(crate) body: Body,
}

#[derive(Clone)]
pub(crate) struct UpstreamTransport {
    hyper_client: HyperClient,
    #[cfg(feature = "impersonate")]
    impersonator: Option<Impersonator>,
}

impl UpstreamTransport {
    #[cfg_attr(not(feature = "impersonate"), allow(unused_variables))]
    pub(crate) fn new(
        connector: HttpsConnector<HttpConnector>,
        config: &ProxyConfig,
    ) -> Result<Self, ProxyError> {
        Ok(Self {
            hyper_client: build_hyper_client(connector),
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

        send_with_hyper(&self.hyper_client, request).await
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

fn forwarded_headers(headers: &[HttpHeader]) -> Vec<(HeaderName, HeaderValue)> {
    let mut forwarded = Vec::with_capacity(headers.len());
    for header in headers {
        if is_skipped_upstream_header(&header.name) {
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
