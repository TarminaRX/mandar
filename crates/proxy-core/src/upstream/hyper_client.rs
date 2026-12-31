use std::error::Error;
use std::sync::Arc;

use http::header;
use http::uri::Uri;
use http::{Method, Request, StatusCode, Version};
use hudsucker::Body;
use hyper_rustls::{HttpsConnector, HttpsConnectorBuilder};
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::client::legacy::Client;
use hyper_util::rt::{TokioExecutor, TokioIo};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{
    ClientConfig, DigitallySignedStruct, Error as RustlsError, RootCertStore, SignatureScheme,
};

use crate::ca::ring_crypto_provider;
use crate::error::ProxyError;

use super::{
    forwarded_headers, headers_from_http, websocket_headers, UpstreamRequest, UpstreamResponse,
    WebSocketResponse,
};

pub(super) type HyperClient = Client<HttpsConnector<HttpConnector>, Body>;

pub(super) async fn send_with_hyper(
    client: &HyperClient,
    upstream_request: UpstreamRequest,
) -> Result<UpstreamResponse, ProxyError> {
    let request = build_upstream_request(upstream_request)?;
    let response = client.request(request).await.map_err(|error| {
        ProxyError::Proxy(format!(
            "upstream request failed: {}",
            describe_error_chain(&error)
        ))
    })?;

    Ok(UpstreamResponse {
        status: response.status().as_u16(),
        headers: headers_from_http(response.headers()),
        body: Body::from(response.into_body()),
    })
}

// hyper's own message is only "client error (Connect)". The cause sits in its sources.
fn describe_error_chain(error: &dyn Error) -> String {
    let mut description = error.to_string();
    let mut next_source = error.source();
    while let Some(source) = next_source {
        let source_text = source.to_string();
        if !description.ends_with(&source_text) {
            description.push_str(": ");
            description.push_str(&source_text);
        }
        next_source = source.source();
    }
    description
}

pub(crate) fn build_upstream_https_connector(
    allow_insecure_upstream_tls: bool,
) -> Result<HttpsConnector<HttpConnector>, ProxyError> {
    Ok(HttpsConnectorBuilder::new()
        .with_tls_config(build_upstream_tls_config(allow_insecure_upstream_tls)?)
        .https_or_http()
        .enable_http1()
        .enable_http2()
        .build())
}

// A WebSocket upgrade only exists in HTTP/1.1, so this client must never negotiate HTTP/2.
pub(super) fn build_http1_client(
    allow_insecure_upstream_tls: bool,
) -> Result<HyperClient, ProxyError> {
    let connector = HttpsConnectorBuilder::new()
        .with_tls_config(build_upstream_tls_config(allow_insecure_upstream_tls)?)
        .https_or_http()
        .enable_http1()
        .build();
    Ok(build_hyper_client(connector))
}

fn build_upstream_tls_config(
    allow_insecure_upstream_tls: bool,
) -> Result<ClientConfig, ProxyError> {
    let provider = Arc::new(ring_crypto_provider());
    let tls_builder = ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .map_err(|error| {
            ProxyError::Proxy(format!("failed to configure upstream TLS client: {error}"))
        })?;

    if allow_insecure_upstream_tls {
        let verifier = Arc::new(InsecureServerCertVerifier { provider });
        return Ok(tls_builder
            .dangerous()
            .with_custom_certificate_verifier(verifier)
            .with_no_client_auth());
    }

    let mut root_store = RootCertStore::empty();
    root_store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    Ok(tls_builder
        .with_root_certificates(root_store)
        .with_no_client_auth())
}

pub(super) fn build_hyper_client(connector: HttpsConnector<HttpConnector>) -> HyperClient {
    let mut client_builder = Client::builder(TokioExecutor::new());
    client_builder
        .http1_title_case_headers(true)
        .http1_preserve_header_case(true);
    client_builder.build::<_, Body>(connector)
}

#[derive(Debug)]
struct InsecureServerCertVerifier {
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for InsecureServerCertVerifier {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, RustlsError> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, RustlsError> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, RustlsError> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

pub(super) async fn open_websocket_with_hyper(
    client: &HyperClient,
    handshake: UpstreamRequest,
) -> Result<WebSocketResponse, ProxyError> {
    let uri = parse_upstream_uri(&handshake.url)?;
    let mut builder = Request::builder().method(Method::GET).uri(uri);
    for (header_name, header_value) in websocket_headers(&handshake.headers) {
        builder = builder.header(header_name, header_value);
    }
    let request = builder.body(Body::empty()).map_err(|error| {
        ProxyError::Proxy(format!("failed to build WebSocket handshake: {error}"))
    })?;

    let mut response = client
        .request(request)
        .await
        .map_err(|error| ProxyError::Proxy(format!("upstream request failed: {error}")))?;
    let status = response.status().as_u16();
    let headers = headers_from_http(response.headers());

    if response.status() != StatusCode::SWITCHING_PROTOCOLS {
        return Ok(WebSocketResponse::Refused(UpstreamResponse {
            status,
            headers,
            body: Body::from(response.into_body()),
        }));
    }

    let connection = hyper::upgrade::on(&mut response)
        .await
        .map_err(|error| ProxyError::Proxy(format!("WebSocket upgrade failed: {error}")))?;
    Ok(WebSocketResponse::Accepted {
        headers,
        connection: Box::new(TokioIo::new(connection)),
    })
}

fn parse_upstream_uri(url: &str) -> Result<Uri, ProxyError> {
    url.parse()
        .map_err(|error| ProxyError::Proxy(format!("invalid upstream URL '{url}': {error}")))
}

fn build_upstream_request(upstream_request: UpstreamRequest) -> Result<Request<Body>, ProxyError> {
    let UpstreamRequest {
        method,
        url,
        headers,
        host_override,
        body,
    } = upstream_request;
    let uri = parse_upstream_uri(&url)?;
    let method = Method::from_bytes(method.as_bytes()).map_err(|error| {
        ProxyError::Proxy(format!("invalid upstream method '{method}': {error}"))
    })?;

    let mut builder = Request::builder()
        .method(method.clone())
        .uri(uri)
        .version(Version::HTTP_11);

    for (header_name, header_value) in forwarded_headers(&headers) {
        builder = builder.header(header_name, header_value);
    }

    if let Some(host) = host_override {
        builder = builder.header(header::HOST, host);
    }

    let should_set_content_length = !body.is_empty()
        || !(method == Method::GET || method == Method::HEAD || method == Method::DELETE);
    if should_set_content_length {
        builder = builder.header(header::CONTENT_LENGTH, body.len().to_string());
    }

    builder
        .body(Body::from(body))
        .map_err(|error| ProxyError::Proxy(format!("failed to build upstream request: {error}")))
}
