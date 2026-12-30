use std::sync::Arc;

use http::header;
use http::uri::Uri;
use http::{Method, Request, Version};
use hudsucker::Body;
use hyper_rustls::{HttpsConnector, HttpsConnectorBuilder};
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::client::legacy::Client;
use hyper_util::rt::TokioExecutor;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{
    ClientConfig, DigitallySignedStruct, Error as RustlsError, RootCertStore, SignatureScheme,
};

use crate::ca::ring_crypto_provider;
use crate::error::ProxyError;

use super::{forwarded_headers, headers_from_http, UpstreamRequest, UpstreamResponse};

pub(super) type HyperClient = Client<HttpsConnector<HttpConnector>, Body>;

pub(super) async fn send_with_hyper(
    client: &HyperClient,
    upstream_request: UpstreamRequest,
) -> Result<UpstreamResponse, ProxyError> {
    let request = build_upstream_request(upstream_request)?;
    let response = client
        .request(request)
        .await
        .map_err(|error| ProxyError::Proxy(format!("upstream request failed: {error}")))?;

    Ok(UpstreamResponse {
        status: response.status().as_u16(),
        headers: headers_from_http(response.headers()),
        body: Body::from(response.into_body()),
    })
}

pub(crate) fn build_upstream_https_connector(
    allow_insecure_upstream_tls: bool,
) -> Result<HttpsConnector<HttpConnector>, ProxyError> {
    let provider = Arc::new(ring_crypto_provider());
    let tls_builder = ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .map_err(|error| {
            ProxyError::Proxy(format!("failed to configure upstream TLS client: {error}"))
        })?;

    let client_config = if allow_insecure_upstream_tls {
        let verifier = Arc::new(InsecureServerCertVerifier { provider });
        tls_builder
            .dangerous()
            .with_custom_certificate_verifier(verifier)
            .with_no_client_auth()
    } else {
        let mut root_store = RootCertStore::empty();
        root_store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        tls_builder
            .with_root_certificates(root_store)
            .with_no_client_auth()
    };

    let mut http_connector = HttpConnector::new();
    http_connector.enforce_http(false);

    let https_connector = HttpsConnectorBuilder::new()
        .with_tls_config(client_config)
        .https_or_http()
        .enable_http1()
        .enable_http2()
        .wrap_connector(http_connector);

    Ok(https_connector)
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

fn build_upstream_request(upstream_request: UpstreamRequest) -> Result<Request<Body>, ProxyError> {
    let UpstreamRequest {
        method,
        url,
        headers,
        body,
    } = upstream_request;
    let uri: Uri = url
        .parse()
        .map_err(|error| ProxyError::Proxy(format!("invalid upstream URL '{url}': {error}")))?;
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

    let should_set_content_length = !body.is_empty()
        || !(method == Method::GET || method == Method::HEAD || method == Method::DELETE);
    if should_set_content_length {
        builder = builder.header(header::CONTENT_LENGTH, body.len().to_string());
    }

    builder
        .body(Body::from(body))
        .map_err(|error| ProxyError::Proxy(format!("failed to build upstream request: {error}")))
}
