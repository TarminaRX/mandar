use std::ffi::CString;
use std::net::{IpAddr, SocketAddr};

use http::header::HeaderName;
use http::uri::Uri;
use http::Method;

use crate::error::ProxyError;
use crate::types::HttpHeader;
use crate::upstream::{forwarded_headers, UpstreamRequest};

const DEFAULT_HTTPS_PORT: u16 = 443;

// curl fills these in by itself unless they are listed without a value.
const HEADERS_CURL_WOULD_ADD: [&str; 5] = [
    "User-Agent",
    "Accept",
    "Accept-Encoding",
    "Content-Type",
    "Expect",
];

pub(super) struct CurlRequest {
    pub(super) url: CString,
    pub(super) method: CString,
    pub(super) header_lines: Vec<CString>,
    pub(super) header_order: CString,
    pub(super) resolved_host: Option<CString>,
    pub(super) body: Vec<u8>,
    pub(super) sends_body: bool,
    pub(super) skips_response_body: bool,
}

impl CurlRequest {
    pub(super) async fn prepare(request: UpstreamRequest) -> Result<Self, ProxyError> {
        let target = UpstreamTarget::parse(&request.url)?;
        let method = Method::from_bytes(request.method.as_bytes()).map_err(|error| {
            ProxyError::Proxy(format!(
                "invalid upstream method '{}': {error}",
                request.method
            ))
        })?;

        let requires_content_length =
            method == Method::POST || method == Method::PUT || method == Method::PATCH;
        let skips_response_body = method == Method::HEAD;

        Ok(Self {
            url: c_string(format!(
                "https://{}{}",
                target.authority(),
                target.path_and_query()
            ))?,
            method: c_string(method.as_str())?,
            header_lines: header_lines(&request.headers, request.host_override.as_deref())?,
            header_order: c_string(header_order(&request.headers))?,
            resolved_host: target.resolve().await?,
            sends_body: !skips_response_body
                && (requires_content_length || !request.body.is_empty()),
            skips_response_body,
            body: request.body,
        })
    }
}

pub(super) struct UpstreamTarget {
    host: String,
    port: u16,
    path_and_query: String,
}

impl UpstreamTarget {
    pub(super) fn parse(url: &str) -> Result<Self, ProxyError> {
        let uri: Uri = url
            .parse()
            .map_err(|error| ProxyError::Proxy(format!("invalid upstream URL '{url}': {error}")))?;
        let host = uri
            .host()
            .ok_or_else(|| ProxyError::Proxy(format!("upstream URL '{url}' has no host")))?;
        let path_and_query = uri.path_and_query().map_or("/", |value| value.as_str());

        Ok(Self {
            host: host.to_owned(),
            port: uri.port_u16().unwrap_or(DEFAULT_HTTPS_PORT),
            path_and_query: path_and_query.to_owned(),
        })
    }

    pub(super) fn authority(&self) -> String {
        if self.port == DEFAULT_HTTPS_PORT {
            return self.host.clone();
        }
        format!("{}:{}", self.host, self.port)
    }

    pub(super) fn path_and_query(&self) -> &str {
        &self.path_and_query
    }

    // curl's bundled resolver misses `.local` names, so the system resolver does the lookup.
    pub(super) async fn resolve(&self) -> Result<Option<CString>, ProxyError> {
        let bare_host = self.host.trim_matches(['[', ']']);
        if bare_host.parse::<IpAddr>().is_ok() {
            return Ok(None);
        }

        let addresses: Vec<SocketAddr> = tokio::net::lookup_host((bare_host, self.port))
            .await
            .map_err(|error| {
                ProxyError::Proxy(format!(
                    "upstream request failed: could not resolve {bare_host}: {error}"
                ))
            })?
            .collect();
        let address_list: Vec<String> = addresses
            .iter()
            .map(|address| address.ip().to_string())
            .collect();

        let entry = format!("+{bare_host}:{}:{}", self.port, address_list.join(","));
        c_string(entry).map(Some)
    }
}

fn header_lines(
    headers: &[HttpHeader],
    host_override: Option<&str>,
) -> Result<Vec<CString>, ProxyError> {
    let mut lines = Vec::with_capacity(headers.len() + HEADERS_CURL_WOULD_ADD.len());

    if let Some(host) = host_override {
        lines.push(header_line("Host", host.as_bytes())?);
    }

    for (name, value) in forwarded_headers(headers) {
        lines.push(header_line(
            &wire_header_name(name.as_str()),
            value.as_bytes(),
        )?);
    }
    if accepts_trailers(headers) {
        lines.push(c_string("Te: trailers")?);
    }
    for name in HEADERS_CURL_WOULD_ADD {
        if !contains_header(headers, name) {
            lines.push(c_string(format!("{name}:"))?);
        }
    }

    Ok(lines)
}

fn header_line(wire_name: &str, value: &[u8]) -> Result<CString, ProxyError> {
    let mut line = wire_name.as_bytes().to_vec();
    if value.is_empty() {
        line.push(b';');
    } else {
        line.extend_from_slice(b": ");
        line.extend_from_slice(value);
    }
    c_string(line)
}

fn header_order(headers: &[HttpHeader]) -> String {
    let mut ordered_names: Vec<String> = Vec::with_capacity(headers.len() + 1);
    if !contains_header(headers, "Host") {
        ordered_names.push("Host".to_owned());
    }
    for header in headers {
        if HeaderName::from_bytes(header.name.as_bytes()).is_err() {
            continue;
        }
        let name = wire_header_name(&header.name);
        if !ordered_names.contains(&name) {
            ordered_names.push(name);
        }
    }
    ordered_names.join(",")
}

pub(super) fn contains_header(headers: &[HttpHeader], name: &str) -> bool {
    headers
        .iter()
        .any(|header| header.name.eq_ignore_ascii_case(name))
}

fn accepts_trailers(headers: &[HttpHeader]) -> bool {
    headers.iter().any(|header| {
        header.name.eq_ignore_ascii_case("te")
            && header.value.trim().eq_ignore_ascii_case("trailers")
    })
}

// Browsers write `User-Agent`, `sec-ch-ua` and `Sec-WebSocket-Key` over HTTP/1.1. HTTP/2
// lowercases every name anyway.
pub(super) fn wire_header_name(name: &str) -> String {
    let lowercase_name = name.to_ascii_lowercase();
    if lowercase_name.starts_with("sec-ch-") {
        return lowercase_name;
    }
    if let Some(suffix) = lowercase_name.strip_prefix("sec-websocket-") {
        return format!("Sec-WebSocket-{}", wire_header_name(suffix));
    }

    let mut wire_name = String::with_capacity(name.len());
    let mut starts_word = true;
    for character in lowercase_name.chars() {
        if starts_word {
            wire_name.push(character.to_ascii_uppercase());
        } else {
            wire_name.push(character);
        }
        starts_word = character == '-';
    }
    wire_name
}

pub(super) fn c_string(text: impl Into<Vec<u8>>) -> Result<CString, ProxyError> {
    CString::new(text).map_err(|error| {
        ProxyError::Proxy(format!("upstream request contains a NUL byte: {error}"))
    })
}
