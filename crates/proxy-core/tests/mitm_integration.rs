#![allow(deprecated)]

use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use proxy_core::{
    CaExportFormat, Combinator, Condition, ConditionField, Direction, FlowDetail, FlowQuery,
    FlowSummary, HttpHeader, ImpersonationConfig, InterceptDecision, InterceptEvent, JsonPatchOp,
    MatchMode, PendingIntercept, ProxyConfig, ProxyError, ProxyService, RepeaterBody,
    RepeaterRequest, RepeaterSendId, RewriteAction, RewriteRule, RuleId, Storage, WebSocketSender,
};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

type TestHandler = Arc<dyn Fn(CapturedHttpRequest) -> HttpResponseSpec + Send + Sync>;

#[derive(Clone)]
struct CapturedHttpRequest {
    method: String,
    path: String,
    query: Option<String>,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

struct HttpResponseSpec {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl HttpResponseSpec {
    fn json(status: u16, body: &Value) -> Self {
        Self {
            status,
            headers: vec![("Content-Type".to_owned(), "application/json".to_owned())],
            body: serde_json::to_vec(body).expect("serialize json response"),
        }
    }
}

struct ClientResponse {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

fn unique_temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mandar-mitm-{name}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn header(name: &str, value: &str) -> HttpHeader {
    HttpHeader {
        name: name.to_owned(),
        value: value.to_owned(),
    }
}

fn path_condition(path: &str) -> Condition {
    Condition {
        field: ConditionField::Path,
        header_name: None,
        match_mode: MatchMode::Exact,
        value: path.to_owned(),
        case_sensitive: true,
        negate: false,
    }
}

fn gzip_encode(data: &[u8]) -> Vec<u8> {
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(data).expect("write gzip input");
    encoder.finish().expect("finish gzip output")
}

fn gzip_decode(data: &[u8]) -> Vec<u8> {
    let mut decoder = flate2::read::GzDecoder::new(data);
    let mut output = Vec::new();
    decoder.read_to_end(&mut output).expect("decode gzip");
    output
}

async fn start_proxy_with_config(
    data_dir: &Path,
    config: ProxyConfig,
    storage: Storage,
) -> (ProxyService, SocketAddr) {
    let proxy = ProxyService::new_with_config(data_dir, storage, config).expect("create proxy");
    let status = proxy.start().await.expect("start proxy");
    assert!(status.running);

    let addr = SocketAddr::from(([127, 0, 0, 1], status.listen_port));
    (proxy, addr)
}

async fn start_default_proxy() -> (ProxyService, SocketAddr, PathBuf) {
    let data_dir = unique_temp_dir("proxy");
    let storage = Storage::open_in_memory().expect("open in-memory storage");
    let config = ProxyConfig {
        listen_host: "127.0.0.1".to_owned(),
        listen_port: 0,
        ..ProxyConfig::default()
    };

    let (proxy, addr) = start_proxy_with_config(&data_dir, config, storage).await;
    (proxy, addr, data_dir)
}

fn captured_from_parts(parts: &http::request::Parts, body: Vec<u8>) -> CapturedHttpRequest {
    CapturedHttpRequest {
        method: parts.method.to_string(),
        path: parts.uri.path().to_owned(),
        query: parts.uri.query().map(str::to_owned),
        headers: parts
            .headers
            .iter()
            .map(|(name, value)| {
                (
                    name.as_str().to_owned(),
                    String::from_utf8_lossy(value.as_bytes()).into_owned(),
                )
            })
            .collect(),
        body,
    }
}

async fn spawn_http_server(handler: TestHandler) -> (SocketAddr, JoinHandle<()>) {
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind http test server");
    let addr = listener.local_addr().expect("http test server addr");

    let task = tokio::spawn(async move {
        loop {
            let (stream, _) = match listener.accept().await {
                Ok(value) => value,
                Err(_) => break,
            };
            let handler = handler.clone();

            tokio::spawn(async move {
                let io = TokioIo::new(stream);
                let service = service_fn(move |req: Request<Incoming>| {
                    let handler = handler.clone();
                    async move {
                        let (parts, body) = req.into_parts();
                        let body_bytes = body
                            .collect()
                            .await
                            .map(|collected| collected.to_bytes().to_vec())
                            .unwrap_or_default();
                        let captured = captured_from_parts(&parts, body_bytes);
                        let spec = handler(captured);

                        let mut builder = Response::builder()
                            .status(StatusCode::from_u16(spec.status).unwrap_or(StatusCode::OK));
                        for (name, value) in spec.headers {
                            builder = builder.header(name, value);
                        }

                        let response = builder
                            .body(Full::new(Bytes::from(spec.body)))
                            .expect("build http test response");
                        Ok::<_, std::convert::Infallible>(response)
                    }
                });

                let _ = hyper::server::conn::http1::Builder::new()
                    .serve_connection(io, service)
                    .await;
            });
        }
    });

    (addr, task)
}

fn self_signed_localhost_certificate() -> (
    rustls::pki_types::CertificateDer<'static>,
    rustls::pki_types::PrivateKeyDer<'static>,
) {
    let key_pair = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256)
        .expect("generate https test key");
    let mut params =
        rcgen::CertificateParams::new(vec!["127.0.0.1".to_owned(), "localhost".to_owned()])
            .expect("https test cert params");
    params.key_usages = vec![rcgen::KeyUsagePurpose::DigitalSignature];
    params.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ServerAuth];
    let certificate = params
        .self_signed(&key_pair)
        .expect("self-sign https test cert");

    let private_key = rustls::pki_types::PrivateKeyDer::from(
        rustls::pki_types::PrivatePkcs8KeyDer::from(key_pair.serialize_der()),
    );
    (certificate.der().clone(), private_key)
}

async fn spawn_https_server(handler: TestHandler) -> (SocketAddr, JoinHandle<()>) {
    let (certificate, private_key) = self_signed_localhost_certificate();
    let server_config = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(vec![certificate], private_key)
        .expect("build https test server config");

    let tls_acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(server_config));
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind https test server");
    let addr = listener.local_addr().expect("https test server addr");

    let task = tokio::spawn(async move {
        loop {
            let (tcp_stream, _) = match listener.accept().await {
                Ok(value) => value,
                Err(_) => break,
            };
            let acceptor = tls_acceptor.clone();
            let handler = handler.clone();

            tokio::spawn(async move {
                let tls_stream = match acceptor.accept(tcp_stream).await {
                    Ok(stream) => stream,
                    Err(_) => return,
                };
                let io = TokioIo::new(tls_stream);
                let service = service_fn(move |req: Request<Incoming>| {
                    let handler = handler.clone();
                    async move {
                        let (parts, body) = req.into_parts();
                        let body_bytes = body
                            .collect()
                            .await
                            .map(|collected| collected.to_bytes().to_vec())
                            .unwrap_or_default();
                        let captured = captured_from_parts(&parts, body_bytes);
                        let spec = handler(captured);

                        let mut builder = Response::builder()
                            .status(StatusCode::from_u16(spec.status).unwrap_or(StatusCode::OK));
                        for (name, value) in spec.headers {
                            builder = builder.header(name, value);
                        }

                        let response = builder
                            .body(Full::new(Bytes::from(spec.body)))
                            .expect("build https test response");
                        Ok::<_, std::convert::Infallible>(response)
                    }
                });

                let _ = hyper::server::conn::http1::Builder::new()
                    .serve_connection(io, service)
                    .await;
            });
        }
    });

    (addr, task)
}

async fn open_mitm_tunnel(
    proxy: &ProxyService,
    proxy_addr: SocketAddr,
    data_dir: &Path,
    upstream_port: u16,
) -> tokio_rustls::client::TlsStream<TcpStream> {
    let ca_der_path = data_dir.join("trusted-ca.der");
    proxy
        .export_ca_cert(&ca_der_path, CaExportFormat::Der)
        .await
        .expect("export ca der");
    let ca_der = std::fs::read(&ca_der_path).expect("read ca der");

    let mut root_store = rustls::RootCertStore::empty();
    root_store
        .add(rustls::pki_types::CertificateDer::from(ca_der))
        .expect("add proxy root ca");
    let client_config = rustls::ClientConfig::builder()
        .with_root_certificates(root_store)
        .with_no_client_auth();

    let mut tcp_stream = TcpStream::connect(proxy_addr)
        .await
        .expect("connect to proxy for CONNECT");
    let connect_request = format!(
        "CONNECT 127.0.0.1:{upstream_port} HTTP/1.1\r\nHost: 127.0.0.1:{upstream_port}\r\n\r\n"
    );
    tcp_stream
        .write_all(connect_request.as_bytes())
        .await
        .expect("write CONNECT request");

    let mut connect_response_bytes = Vec::new();
    let mut single_byte = [0_u8; 1];
    loop {
        let bytes_read = tcp_stream
            .read(&mut single_byte)
            .await
            .expect("read CONNECT response");
        assert!(bytes_read > 0, "proxy closed before CONNECT response");
        connect_response_bytes.push(single_byte[0]);
        if connect_response_bytes.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    let connect_response = String::from_utf8_lossy(&connect_response_bytes);
    assert!(
        connect_response.starts_with("HTTP/1.1 200"),
        "CONNECT failed: {connect_response}"
    );

    let tls_connector = tokio_rustls::TlsConnector::from(Arc::new(client_config));
    let server_name =
        rustls::pki_types::ServerName::IpAddress(IpAddr::V4(Ipv4Addr::LOCALHOST).into());
    tls_connector
        .connect(server_name, tcp_stream)
        .await
        .expect("TLS handshake through MITM proxy")
}

async fn send_proxy_http(
    proxy_addr: SocketAddr,
    method: &str,
    target_url: &str,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
) -> ClientResponse {
    let stream = TcpStream::connect(proxy_addr)
        .await
        .expect("connect to proxy");
    let io = TokioIo::new(stream);
    let (mut sender, connection) = hyper::client::conn::http1::handshake(io)
        .await
        .expect("proxy http handshake");
    tokio::spawn(async move {
        let _ = connection.await;
    });

    let mut builder = Request::builder().method(method).uri(target_url);
    for (name, value) in headers {
        builder = builder.header(name, value);
    }

    let request = builder
        .body(Full::new(Bytes::from(body)))
        .expect("build proxy request");
    let response = sender
        .send_request(request)
        .await
        .expect("send proxy request");

    let status = response.status().as_u16();
    let response_headers = response
        .headers()
        .iter()
        .map(|(name, value)| {
            (
                name.as_str().to_owned(),
                String::from_utf8_lossy(value.as_bytes()).into_owned(),
            )
        })
        .collect();
    let response_body = response
        .into_body()
        .collect()
        .await
        .expect("collect proxy response body")
        .to_bytes()
        .to_vec();

    ClientResponse {
        status,
        headers: response_headers,
        body: response_body,
    }
}

async fn wait_for_flow<F>(proxy: &ProxyService, predicate: F) -> FlowDetail
where
    F: Fn(&FlowSummary) -> bool,
{
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let flows = proxy
            .query_flows(FlowQuery::default())
            .await
            .expect("query flows");
        if let Some(summary) = flows.into_iter().find(|flow| predicate(flow)) {
            return proxy
                .get_flow_detail(summary.id)
                .await
                .expect("get flow detail")
                .expect("flow detail exists");
        }

        if tokio::time::Instant::now() >= deadline {
            panic!("timed out waiting for flow");
        }
        tokio::time::sleep(Duration::from_millis(15)).await;
    }
}

async fn wait_for_pending_intercept<F>(proxy: &ProxyService, predicate: F) -> PendingIntercept
where
    F: Fn(&PendingIntercept) -> bool,
{
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let pending = proxy.list_pending_intercepts();
        if let Some(found) = pending.into_iter().find(|item| predicate(item)) {
            return found;
        }

        if tokio::time::Instant::now() >= deadline {
            panic!(
                "timed out waiting for pending intercept; current: {:?}",
                proxy.list_pending_intercepts()
            );
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn http_proxy_captures_flow_and_serves_magic_cert_endpoint() {
    let (proxy, proxy_addr, data_dir) = start_default_proxy().await;

    let upstream_json = serde_json::to_vec(&json!({"ok": true, "greeting": "hello"}))
        .expect("serialize upstream json");
    let upstream_json_for_handler = upstream_json.clone();
    let (upstream_addr, _upstream_task) =
        spawn_http_server(Arc::new(move |_req| HttpResponseSpec {
            status: 200,
            headers: vec![("Content-Type".to_owned(), "application/json".to_owned())],
            body: upstream_json_for_handler.clone(),
        }))
        .await;

    let mut flow_events = proxy.subscribe_flows();

    let response = send_proxy_http(
        proxy_addr,
        "GET",
        &format!("http://{upstream_addr}/hello?name=world"),
        vec![("X-Demo".to_owned(), "yes".to_owned())],
        Vec::new(),
    )
    .await;

    assert_eq!(response.status, 200);
    assert_eq!(response.body, upstream_json);

    let flow = wait_for_flow(&proxy, |summary| summary.path == "/hello").await;
    assert_eq!(flow.summary.method, "GET");
    assert_eq!(flow.summary.scheme, "http");
    assert_eq!(flow.summary.host, "127.0.0.1");
    assert_eq!(flow.summary.port, upstream_addr.port());
    assert_eq!(flow.summary.query.as_deref(), Some("name=world"));
    assert_eq!(flow.summary.status, Some(200));
    assert_eq!(flow.summary.mime_type.as_deref(), Some("application/json"));
    assert!(!flow.summary.auto_modified);
    assert!(!flow.summary.manual_modified);
    assert!(!flow.summary.dropped);
    assert!(flow.summary.ttfb_ms.is_some());
    assert!(flow.summary.total_ms.is_some());

    assert!(flow
        .request_original
        .headers
        .iter()
        .any(|item| item.name.eq_ignore_ascii_case("x-demo") && item.value == "yes"));
    assert_eq!(
        flow.response_original
            .as_ref()
            .expect("response original")
            .body_text
            .as_deref(),
        Some(std::str::from_utf8(&upstream_json).expect("upstream json utf8"))
    );
    assert!(flow.request_modified.is_none());
    assert!(flow.response_modified.is_none());

    let batch_event = tokio::time::timeout(Duration::from_secs(2), flow_events.recv())
        .await
        .expect("flow batch event timeout")
        .expect("flow batch event");
    assert!(batch_event
        .flows
        .iter()
        .any(|summary| summary.id == flow.summary.id));

    let pem_path = data_dir.join("exported-ca.pem");
    let exported_pem_path = proxy
        .export_ca_cert(&pem_path, CaExportFormat::Pem)
        .await
        .expect("export pem cert");
    assert_eq!(exported_pem_path, pem_path.to_string_lossy());
    let pem_bytes = std::fs::read(&pem_path).expect("read exported pem");

    let der_path = data_dir.join("exported-ca.der");
    let exported_der_path = proxy
        .export_ca_cert(&der_path, CaExportFormat::Der)
        .await
        .expect("export der cert");
    assert_eq!(exported_der_path, der_path.to_string_lossy());
    let der_bytes = std::fs::read(&der_path).expect("read exported der");

    let cert_response = send_proxy_http(
        proxy_addr,
        "GET",
        "http://mandar.local/cert",
        Vec::new(),
        Vec::new(),
    )
    .await;
    assert_eq!(cert_response.status, 200);
    assert_eq!(cert_response.body, pem_bytes);

    let pem_response = send_proxy_http(
        proxy_addr,
        "GET",
        "http://mandar.local/cert.pem",
        Vec::new(),
        Vec::new(),
    )
    .await;
    assert_eq!(pem_response.status, 200);
    assert_eq!(pem_response.body, pem_bytes);

    let der_response = send_proxy_http(
        proxy_addr,
        "GET",
        "http://mandar.local/cert.der",
        Vec::new(),
        Vec::new(),
    )
    .await;
    assert_eq!(der_response.status, 200);
    assert_eq!(der_response.body, der_bytes);

    let flows_after_magic = proxy
        .query_flows(FlowQuery::default())
        .await
        .expect("query flows after magic");
    assert_eq!(flows_after_magic.len(), 1);
    assert_eq!(flows_after_magic[0].id, flow.summary.id);

    let ca_info = proxy.ca_info();
    assert_eq!(ca_info.common_name, "Mandar Root CA");
    assert_eq!(ca_info.fingerprint_sha256.len(), 95);
    assert!(ca_info
        .fingerprint_sha256
        .chars()
        .all(|character| character.is_ascii_hexdigit() || character == ':'));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn auto_rewrite_rules_modify_request_response_json_and_gzip() {
    let (proxy, proxy_addr, _data_dir) = start_default_proxy().await;

    let captured_requests: Arc<Mutex<Option<CapturedHttpRequest>>> = Arc::new(Mutex::new(None));
    let captured_for_handler = captured_requests.clone();
    let original_payload = json!({"name": "origin", "items": [1, 2], "removeMe": true});
    let gzipped_payload = gzip_encode(&serde_json::to_vec(&original_payload).expect("json bytes"));

    let (upstream_addr, _upstream_task) = spawn_http_server(Arc::new(move |req| {
        *captured_for_handler.lock().expect("lock captured") = Some(req);
        HttpResponseSpec {
            status: 200,
            headers: vec![
                ("Content-Type".to_owned(), "application/json".to_owned()),
                ("Content-Encoding".to_owned(), "gzip".to_owned()),
            ],
            body: gzipped_payload.clone(),
        }
    }))
    .await;

    proxy
        .save_rewrite_rule(RewriteRule {
            id: RuleId("req-rewrite".to_owned()),
            name: "Rewrite request path and header".to_owned(),
            enabled: true,
            sort_order: 0,
            direction: Direction::Request,
            stop_on_match: false,
            combinator: Combinator::All,
            conditions: vec![path_condition("/api/items")],
            actions: vec![
                RewriteAction::RewritePath {
                    pattern: "/api/".to_owned(),
                    replacement: "/v2/api/".to_owned(),
                    is_regex: false,
                },
                RewriteAction::AddHeader {
                    name: "X-Injected".to_owned(),
                    value: "yes".to_owned(),
                },
            ],
        })
        .await
        .expect("save request rewrite rule");

    proxy
        .save_rewrite_rule(RewriteRule {
            id: RuleId("res-rewrite".to_owned()),
            name: "Rewrite gzip json response".to_owned(),
            enabled: true,
            sort_order: 1,
            direction: Direction::Response,
            stop_on_match: false,
            combinator: Combinator::All,
            conditions: vec![path_condition("/v2/api/items")],
            actions: vec![
                RewriteAction::PatchJson {
                    pointer: "/name".to_owned(),
                    op: JsonPatchOp::Set,
                    value_json: Some("\"rewritten\"".to_owned()),
                },
                RewriteAction::PatchJson {
                    pointer: "/items/1".to_owned(),
                    op: JsonPatchOp::Set,
                    value_json: Some("99".to_owned()),
                },
                RewriteAction::PatchJson {
                    pointer: "/removeMe".to_owned(),
                    op: JsonPatchOp::Remove,
                    value_json: None,
                },
            ],
        })
        .await
        .expect("save response rewrite rule");

    let response = send_proxy_http(
        proxy_addr,
        "GET",
        &format!("http://{upstream_addr}/api/items"),
        Vec::new(),
        Vec::new(),
    )
    .await;

    assert_eq!(response.status, 200);
    let content_encoding = response
        .headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("content-encoding"))
        .map(|(_, value)| value.as_str());
    assert_eq!(content_encoding, Some("gzip"));

    let decoded_response: Value =
        serde_json::from_slice(&gzip_decode(&response.body)).expect("decode rewritten json");
    assert_eq!(decoded_response["name"], "rewritten");
    assert_eq!(decoded_response["items"][1], 99);
    assert!(decoded_response.get("removeMe").is_none());

    let captured = captured_requests
        .lock()
        .expect("lock captured")
        .clone()
        .expect("captured upstream request");
    assert_eq!(captured.path, "/v2/api/items");
    assert!(captured
        .headers
        .iter()
        .any(|(name, value)| name.eq_ignore_ascii_case("x-injected") && value == "yes"));

    let flow = wait_for_flow(&proxy, |summary| summary.path == "/v2/api/items").await;
    assert!(flow.summary.auto_modified);
    assert!(!flow.summary.manual_modified);
    assert_eq!(flow.summary.status, Some(200));
    assert!(flow
        .matched_rule_ids
        .contains(&RuleId("req-rewrite".to_owned())));
    assert!(flow
        .matched_rule_ids
        .contains(&RuleId("res-rewrite".to_owned())));

    assert!(flow.request_modified.is_some());
    assert!(!flow
        .request_original
        .headers
        .iter()
        .any(|item| item.name.eq_ignore_ascii_case("x-injected")));

    let original_response = flow
        .response_original
        .as_ref()
        .expect("response original snapshot");
    let original_response_json: Value = serde_json::from_slice(&gzip_decode(
        &original_response.body_bytes().expect("original body bytes"),
    ))
    .expect("decode original gzip json");
    assert_eq!(original_response_json["name"], "origin");

    let modified_response = flow
        .response_modified
        .as_ref()
        .expect("response modified snapshot");
    let modified_response_json: Value = serde_json::from_slice(&gzip_decode(
        &modified_response.body_bytes().expect("modified body bytes"),
    ))
    .expect("decode modified gzip json");
    assert_eq!(modified_response_json["name"], "rewritten");
    assert_eq!(modified_response_json["items"][1], 99);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn mock_response_rule_short_circuits_upstream() {
    let (proxy, proxy_addr, _data_dir) = start_default_proxy().await;

    let upstream_hits = Arc::new(AtomicUsize::new(0));
    let upstream_hits_for_handler = upstream_hits.clone();
    let (upstream_addr, _upstream_task) = spawn_http_server(Arc::new(move |_req| {
        upstream_hits_for_handler.fetch_add(1, Ordering::SeqCst);
        HttpResponseSpec {
            status: 200,
            headers: vec![("Content-Type".to_owned(), "text/plain".to_owned())],
            body: b"upstream".to_vec(),
        }
    }))
    .await;

    proxy
        .save_rewrite_rule(RewriteRule {
            id: RuleId("mock-rule".to_owned()),
            name: "Mock response".to_owned(),
            enabled: true,
            sort_order: 0,
            direction: Direction::Request,
            stop_on_match: false,
            combinator: Combinator::All,
            conditions: vec![path_condition("/mock")],
            actions: vec![RewriteAction::MockResponse {
                status: 201,
                headers: vec![
                    header("Content-Type", "application/json"),
                    header("X-Mock", "yes"),
                ],
                body: r#"{"mocked":true}"#.to_owned(),
            }],
        })
        .await
        .expect("save mock rule");

    let response = send_proxy_http(
        proxy_addr,
        "GET",
        &format!("http://{upstream_addr}/mock"),
        Vec::new(),
        Vec::new(),
    )
    .await;

    assert_eq!(response.status, 201);
    assert!(response
        .headers
        .iter()
        .any(|(name, value)| name.eq_ignore_ascii_case("x-mock") && value == "yes"));
    assert_eq!(
        serde_json::from_slice::<Value>(&response.body).expect("mock json"),
        json!({"mocked": true})
    );
    assert_eq!(upstream_hits.load(Ordering::SeqCst), 0);

    let flow = wait_for_flow(&proxy, |summary| summary.path == "/mock").await;
    assert_eq!(flow.summary.status, Some(201));
    assert!(flow.summary.auto_modified);
    assert!(!flow.summary.manual_modified);
    assert_eq!(flow.summary.mime_type.as_deref(), Some("application/json"));
    assert_eq!(
        flow.response_original
            .as_ref()
            .expect("mock response original")
            .body_text
            .as_deref(),
        Some(r#"{"mocked":true}"#)
    );
    assert!(flow.response_modified.is_none());
    assert!(flow.request_modified.is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn manual_request_intercept_forward_modified_and_drop() {
    let (proxy, proxy_addr, _data_dir) = start_default_proxy().await;
    proxy
        .set_intercept_enabled(true)
        .await
        .expect("enable intercept");
    let mut intercept_events = proxy.subscribe_intercepts();

    let upstream_hits = Arc::new(AtomicUsize::new(0));
    let upstream_hits_for_handler = upstream_hits.clone();
    let (upstream_addr, _upstream_task) = spawn_http_server(Arc::new(move |req| {
        upstream_hits_for_handler.fetch_add(1, Ordering::SeqCst);
        let manual_header = req
            .headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("x-manual"))
            .map(|(_, value)| value.clone());
        let body = json!({
            "method": req.method,
            "path": req.path,
            "query": req.query,
            "xManual": manual_header,
            "body": String::from_utf8_lossy(&req.body),
        });
        HttpResponseSpec::json(200, &body)
    }))
    .await;

    let request_proxy_addr = proxy_addr;
    let request_url = format!("http://{upstream_addr}/original");
    let request_task = tokio::spawn(async move {
        send_proxy_http(
            request_proxy_addr,
            "POST",
            &request_url,
            vec![
                ("Content-Type".to_owned(), "text/plain".to_owned()),
                ("X-Manual".to_owned(), "old".to_owned()),
            ],
            b"before".to_vec(),
        )
        .await
    });

    let pending_request =
        wait_for_pending_intercept(&proxy, |item| item.direction == Direction::Request).await;
    let queued_event = tokio::time::timeout(Duration::from_secs(1), intercept_events.recv())
        .await
        .expect("queued event timeout")
        .expect("queued event");
    match queued_event {
        InterceptEvent::Queued { intercept } => {
            assert_eq!(intercept.flow_id, pending_request.flow_id);
            assert_eq!(intercept.direction, Direction::Request);
        }
        other => panic!("expected queued event, got {other:?}"),
    }

    let modified_decision = InterceptDecision::ForwardModified {
        method: Some("PUT".to_owned()),
        url: Some(format!("http://{upstream_addr}/modified?from=intercept")),
        status: None,
        headers: vec![
            header("Content-Type", "text/plain"),
            header("X-Manual", "new"),
        ],
        body_text: Some("after".to_owned()),
        body_base64: None,
    };
    proxy
        .resolve_intercept(pending_request.flow_id, modified_decision)
        .expect("resolve modified request");

    let resolved_event = tokio::time::timeout(Duration::from_secs(1), intercept_events.recv())
        .await
        .expect("resolved event timeout")
        .expect("resolved event");
    match resolved_event {
        InterceptEvent::Resolved { flow_id, direction } => {
            assert_eq!(flow_id, pending_request.flow_id);
            assert_eq!(direction, Direction::Request);
        }
        other => panic!("expected resolved event, got {other:?}"),
    }

    let pending_response =
        wait_for_pending_intercept(&proxy, |item| item.direction == Direction::Response).await;
    assert!(pending_response
        .body_text
        .as_deref()
        .unwrap_or_default()
        .contains("\"method\":\"PUT\""));
    proxy
        .resolve_intercept(pending_response.flow_id, InterceptDecision::ForwardOriginal)
        .expect("resolve response original");

    let client_response = request_task.await.expect("request task");
    assert_eq!(client_response.status, 200);
    let echoed: Value =
        serde_json::from_slice(&client_response.body).expect("echoed modified json");
    assert_eq!(echoed["method"], "PUT");
    assert_eq!(echoed["path"], "/modified");
    assert_eq!(echoed["query"], "from=intercept");
    assert_eq!(echoed["xManual"], "new");
    assert_eq!(echoed["body"], "after");

    let modified_flow = wait_for_flow(&proxy, |summary| summary.path == "/modified").await;
    assert!(modified_flow.summary.manual_modified);
    assert!(!modified_flow.summary.auto_modified);
    assert_eq!(modified_flow.summary.status, Some(200));
    let modified_request = modified_flow
        .request_modified
        .as_ref()
        .expect("modified request snapshot");
    assert_eq!(modified_request.body_text.as_deref(), Some("after"));
    assert!(modified_request
        .headers
        .iter()
        .any(|item| item.name.eq_ignore_ascii_case("x-manual") && item.value == "new"));

    let drop_url = format!("http://{upstream_addr}/drop");
    let drop_task = tokio::spawn(async move {
        send_proxy_http(request_proxy_addr, "GET", &drop_url, Vec::new(), Vec::new()).await
    });

    let pending_drop =
        wait_for_pending_intercept(&proxy, |item| item.direction == Direction::Request).await;
    proxy
        .resolve_intercept(pending_drop.flow_id, InterceptDecision::Drop)
        .expect("resolve drop");

    let dropped_response = drop_task.await.expect("drop task");
    assert_eq!(dropped_response.status, 502);
    assert_eq!(upstream_hits.load(Ordering::SeqCst), 1);

    let dropped_flow = wait_for_flow(&proxy, |summary| summary.path == "/drop").await;
    assert!(dropped_flow.summary.dropped);
    assert_eq!(dropped_flow.summary.status, None);
    assert!(dropped_flow.response_original.is_none());
    assert!(proxy.list_pending_intercepts().is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn manual_forward_and_intercept_response_modifies_response() {
    let (proxy, proxy_addr, _data_dir) = start_default_proxy().await;
    proxy
        .set_intercept_enabled(true)
        .await
        .expect("enable intercept");

    let (upstream_addr, _upstream_task) = spawn_http_server(Arc::new(|req| {
        let body = format!("upstream saw: {}", String::from_utf8_lossy(&req.body));
        HttpResponseSpec {
            status: 200,
            headers: vec![("Content-Type".to_owned(), "text/plain".to_owned())],
            body: body.into_bytes(),
        }
    }))
    .await;

    let request_proxy_addr = proxy_addr;
    let request_url = format!("http://{upstream_addr}/echo");
    let request_task = tokio::spawn(async move {
        send_proxy_http(
            request_proxy_addr,
            "POST",
            &request_url,
            vec![("Content-Type".to_owned(), "text/plain".to_owned())],
            b"original request".to_vec(),
        )
        .await
    });

    let pending_request =
        wait_for_pending_intercept(&proxy, |item| item.direction == Direction::Request).await;
    proxy
        .resolve_intercept(
            pending_request.flow_id,
            InterceptDecision::ForwardAndInterceptResponse {
                method: None,
                url: None,
                headers: vec![header("Content-Type", "text/plain")],
                body_text: Some("modified request".to_owned()),
                body_base64: None,
            },
        )
        .expect("resolve forward and intercept response");

    let pending_response =
        wait_for_pending_intercept(&proxy, |item| item.direction == Direction::Response).await;
    assert_eq!(pending_response.status, Some(200));
    assert_eq!(
        pending_response.body_text.as_deref(),
        Some("upstream saw: modified request")
    );

    proxy
        .resolve_intercept(
            pending_response.flow_id,
            InterceptDecision::ForwardModified {
                method: None,
                url: None,
                status: Some(201),
                headers: vec![
                    header("Content-Type", "text/plain"),
                    header("X-Intercepted", "yes"),
                ],
                body_text: Some("manual response".to_owned()),
                body_base64: None,
            },
        )
        .expect("resolve modified response");

    let client_response = request_task.await.expect("request task");
    assert_eq!(client_response.status, 201);
    assert!(client_response
        .headers
        .iter()
        .any(|(name, value)| name.eq_ignore_ascii_case("x-intercepted") && value == "yes"));
    assert_eq!(client_response.body, b"manual response");

    let flow = wait_for_flow(&proxy, |summary| summary.path == "/echo").await;
    assert!(flow.summary.manual_modified);
    assert!(!flow.summary.auto_modified);
    assert_eq!(flow.summary.status, Some(201));
    assert_eq!(
        flow.request_modified
            .as_ref()
            .and_then(|snapshot| snapshot.body_text.as_deref()),
        Some("modified request")
    );
    assert_eq!(
        flow.response_original
            .as_ref()
            .and_then(|snapshot| snapshot.body_text.as_deref()),
        Some("upstream saw: modified request")
    );
    assert_eq!(
        flow.response_modified
            .as_ref()
            .and_then(|snapshot| snapshot.body_text.as_deref()),
        Some("manual response")
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn https_connect_mitm_decrypts_rewrites_and_records_plaintext() {
    let data_dir = unique_temp_dir("https-mitm");
    let database_path = data_dir.join("session.db");
    let storage = Storage::open_file(&database_path).expect("open file storage");
    let config = ProxyConfig {
        listen_host: "127.0.0.1".to_owned(),
        listen_port: 0,
        allow_insecure_upstream_tls: true,
        ..ProxyConfig::default()
    };
    let (proxy, proxy_addr) = start_proxy_with_config(&data_dir, config, storage).await;

    let upstream_captured: Arc<Mutex<Option<CapturedHttpRequest>>> = Arc::new(Mutex::new(None));
    let upstream_captured_for_handler = upstream_captured.clone();
    let (upstream_addr, _upstream_task) = spawn_https_server(Arc::new(move |req| {
        *upstream_captured_for_handler
            .lock()
            .expect("lock https captured") = Some(req);
        HttpResponseSpec::json(
            200,
            &json!({"secret": "plain-upstream-value", "transport": "tls"}),
        )
    }))
    .await;
    let upstream_port = upstream_addr.port();

    proxy
        .save_rewrite_rule(RewriteRule {
            id: RuleId("https-req-rewrite".to_owned()),
            name: "Rewrite decrypted https request".to_owned(),
            enabled: true,
            sort_order: 0,
            direction: Direction::Request,
            stop_on_match: false,
            combinator: Combinator::All,
            conditions: vec![path_condition("/secure")],
            actions: vec![
                RewriteAction::RewritePath {
                    pattern: "/secure".to_owned(),
                    replacement: "/v2/secure".to_owned(),
                    is_regex: false,
                },
                RewriteAction::AddHeader {
                    name: "X-Mitm".to_owned(),
                    value: "decrypted".to_owned(),
                },
            ],
        })
        .await
        .expect("save https request rule");

    proxy
        .save_rewrite_rule(RewriteRule {
            id: RuleId("https-res-rewrite".to_owned()),
            name: "Rewrite decrypted https response".to_owned(),
            enabled: true,
            sort_order: 1,
            direction: Direction::Response,
            stop_on_match: false,
            combinator: Combinator::All,
            conditions: vec![path_condition("/v2/secure")],
            actions: vec![RewriteAction::PatchJson {
                pointer: "/secret".to_owned(),
                op: JsonPatchOp::Set,
                value_json: Some("\"rewritten-value\"".to_owned()),
            }],
        })
        .await
        .expect("save https response rule");

    let tls_stream = open_mitm_tunnel(&proxy, proxy_addr, &data_dir, upstream_port).await;

    let io = TokioIo::new(tls_stream);
    let (mut sender, connection) = hyper::client::conn::http1::handshake(io)
        .await
        .expect("https client handshake over mitm tunnel");
    tokio::spawn(async move {
        let _ = connection.await;
    });

    let request = Request::builder()
        .method("GET")
        .uri(format!("https://127.0.0.1:{upstream_port}/secure"))
        .header("Host", format!("127.0.0.1:{upstream_port}"))
        .body(Full::new(Bytes::new()))
        .expect("build https request");
    let response = sender
        .send_request(request)
        .await
        .expect("send https request through mitm");
    let status = response.status().as_u16();
    let response_body = response
        .into_body()
        .collect()
        .await
        .expect("collect https response")
        .to_bytes()
        .to_vec();

    assert_eq!(status, 200);
    let decrypted_response: Value =
        serde_json::from_slice(&response_body).expect("decrypted rewritten json");
    assert_eq!(decrypted_response["secret"], "rewritten-value");
    assert_eq!(decrypted_response["transport"], "tls");

    let captured = upstream_captured
        .lock()
        .expect("lock https captured")
        .clone()
        .expect("captured upstream https request");
    assert_eq!(captured.path, "/v2/secure");
    assert!(captured
        .headers
        .iter()
        .any(|(name, value)| name.eq_ignore_ascii_case("x-mitm") && value == "decrypted"));

    let flow = wait_for_flow(&proxy, |summary| {
        summary.scheme == "https" && summary.path == "/v2/secure" && summary.port == upstream_port
    })
    .await;
    assert_eq!(flow.summary.host, "127.0.0.1");
    assert_eq!(flow.summary.status, Some(200));
    assert!(flow.summary.auto_modified);
    assert!(flow.response_original.is_some());
    assert!(flow.response_modified.is_some());

    let original_body = flow
        .response_original
        .as_ref()
        .and_then(|snapshot| snapshot.body_text.as_deref())
        .expect("plaintext original https response");
    assert!(original_body.contains("plain-upstream-value"));
    let modified_body = flow
        .response_modified
        .as_ref()
        .and_then(|snapshot| snapshot.body_text.as_deref())
        .expect("plaintext modified https response");
    assert!(modified_body.contains("rewritten-value"));

    let reopened_storage = Storage::open_file(&database_path).expect("reopen sqlite session file");
    let persisted_flow = reopened_storage
        .get_flow_detail(flow.summary.id)
        .expect("read persisted flow from sqlite")
        .expect("persisted flow exists");
    assert!(persisted_flow
        .request_modified
        .as_ref()
        .expect("persisted modified request")
        .body_text
        .as_deref()
        .unwrap_or_default()
        .is_empty());
    assert!(persisted_flow
        .response_modified
        .as_ref()
        .and_then(|snapshot| snapshot.body_text.as_deref())
        .unwrap_or_default()
        .contains("rewritten-value"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn flusher_starts_when_service_is_created_outside_runtime() {
    let data_dir = unique_temp_dir("flusher");
    let startup_dir = data_dir.clone();
    let proxy = std::thread::spawn(move || {
        let storage = Storage::open_in_memory().expect("open in-memory storage");
        let config = ProxyConfig {
            listen_host: "127.0.0.1".to_owned(),
            listen_port: 0,
            ..ProxyConfig::default()
        };
        ProxyService::new_with_config(&startup_dir, storage, config)
            .expect("create proxy outside runtime")
    })
    .join()
    .expect("proxy startup thread");

    let status = proxy.start().await.expect("start proxy inside runtime");
    let proxy_addr = SocketAddr::from(([127, 0, 0, 1], status.listen_port));
    let mut flow_events = proxy.subscribe_flows();

    let (upstream_addr, _upstream_task) = spawn_http_server(Arc::new(|_req| HttpResponseSpec {
        status: 200,
        headers: vec![("Content-Type".to_owned(), "text/plain".to_owned())],
        body: b"flushed".to_vec(),
    }))
    .await;

    let response = send_proxy_http(
        proxy_addr,
        "GET",
        &format!("http://{upstream_addr}/flusher"),
        Vec::new(),
        Vec::new(),
    )
    .await;
    assert_eq!(response.status, 200);

    let flow = wait_for_flow(&proxy, |summary| summary.path == "/flusher").await;
    let batch_event = tokio::time::timeout(Duration::from_secs(2), flow_events.recv())
        .await
        .expect("flow batch event timeout")
        .expect("flow batch event");
    assert!(batch_event
        .flows
        .iter()
        .any(|summary| summary.id == flow.summary.id));

    proxy.stop().await.expect("stop proxy");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn compressed_response_is_readable_editable_and_forwarded_untouched() {
    let (proxy, proxy_addr, _data_dir) = start_default_proxy().await;
    let compressed_body = gzip_encode(br#"{"token":"compressed-marker"}"#);
    let upstream_body = compressed_body.clone();
    let (upstream_addr, _upstream_task) = spawn_http_server(Arc::new(move |_| HttpResponseSpec {
        status: 200,
        headers: vec![
            ("Content-Type".to_owned(), "application/json".to_owned()),
            ("Content-Encoding".to_owned(), "gzip".to_owned()),
        ],
        body: upstream_body.clone(),
    }))
    .await;

    let untouched_url = format!("http://{upstream_addr}/untouched");
    let untouched_response =
        send_proxy_http(proxy_addr, "GET", &untouched_url, Vec::new(), Vec::new()).await;
    assert_eq!(untouched_response.body, compressed_body);
    assert!(untouched_response
        .headers
        .iter()
        .any(|(name, value)| name.eq_ignore_ascii_case("content-encoding") && value == "gzip"));

    let untouched_flow = wait_for_flow(&proxy, |summary| {
        summary.path == "/untouched" && summary.status == Some(200)
    })
    .await;
    let captured_response = untouched_flow.response_original.expect("captured response");
    assert!(!captured_response.is_binary);
    assert_eq!(
        captured_response.body_text.as_deref(),
        Some(r#"{"token":"compressed-marker"}"#)
    );
    assert_eq!(
        captured_response.body_bytes().expect("captured bytes"),
        compressed_body
    );

    let search_results = proxy
        .query_flows(FlowQuery {
            search: Some("compressed-marker".to_owned()),
            ..FlowQuery::default()
        })
        .await
        .expect("search compressed body");
    assert_eq!(search_results.len(), 1);

    proxy
        .set_intercept_enabled(true)
        .await
        .expect("enable intercept");
    let edited_url = format!("http://{upstream_addr}/edited");
    let edited_task = tokio::spawn(async move {
        send_proxy_http(proxy_addr, "GET", &edited_url, Vec::new(), Vec::new()).await
    });

    let pending_request =
        wait_for_pending_intercept(&proxy, |item| item.direction == Direction::Request).await;
    proxy
        .resolve_intercept(pending_request.flow_id, InterceptDecision::ForwardOriginal)
        .expect("forward request");

    let pending_response =
        wait_for_pending_intercept(&proxy, |item| item.direction == Direction::Response).await;
    assert!(!pending_response.is_binary);
    let readable_body = pending_response.body_text.expect("readable body");
    proxy
        .resolve_intercept(
            pending_response.flow_id,
            InterceptDecision::ForwardModified {
                method: None,
                url: None,
                status: None,
                headers: pending_response.headers,
                body_text: Some(readable_body.replace("compressed-marker", "edited-marker")),
                body_base64: None,
            },
        )
        .expect("forward edited response");

    let edited_response = edited_task.await.expect("edited task");
    assert_eq!(edited_response.body, br#"{"token":"edited-marker"}"#);
    assert!(!edited_response
        .headers
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("content-encoding")));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn header_edits_keep_content_encoding_on_compressed_binary_bodies() {
    let (proxy, proxy_addr, _data_dir) = start_default_proxy().await;
    proxy
        .set_intercept_enabled(true)
        .await
        .expect("enable intercept");

    let compressed_body = gzip_encode(&[8, 150, 1, 0, 255, 254]);
    let received_requests = Arc::new(Mutex::new(Vec::new()));
    let received_requests_for_handler = received_requests.clone();
    let upstream_body = compressed_body.clone();
    let (upstream_addr, _upstream_task) = spawn_http_server(Arc::new(move |request| {
        received_requests_for_handler
            .lock()
            .expect("lock received requests")
            .push(request);
        HttpResponseSpec {
            status: 200,
            headers: vec![
                (
                    "Content-Type".to_owned(),
                    "application/x-protobuf".to_owned(),
                ),
                ("Content-Encoding".to_owned(), "gzip".to_owned()),
            ],
            body: upstream_body.clone(),
        }
    }))
    .await;

    for intercept_response_explicitly in [true, false] {
        let request_url = format!("http://{upstream_addr}/protobuf");
        let request_body = compressed_body.clone();
        let request_task = tokio::spawn(async move {
            send_proxy_http(
                proxy_addr,
                "POST",
                &request_url,
                vec![("Content-Encoding".to_owned(), "gzip".to_owned())],
                request_body,
            )
            .await
        });

        let pending_request =
            wait_for_pending_intercept(&proxy, |item| item.direction == Direction::Request).await;
        assert!(pending_request.is_binary);
        let request_decision = if intercept_response_explicitly {
            InterceptDecision::ForwardAndInterceptResponse {
                method: None,
                url: None,
                headers: pending_request.headers,
                body_text: None,
                body_base64: Some(pending_request.body_base64),
            }
        } else {
            let mut edited_headers = pending_request.headers;
            edited_headers.push(header("X-Edited", "yes"));
            InterceptDecision::ForwardModified {
                method: None,
                url: None,
                status: None,
                headers: edited_headers,
                body_text: None,
                body_base64: Some(pending_request.body_base64),
            }
        };
        proxy
            .resolve_intercept(pending_request.flow_id, request_decision)
            .expect("forward request");

        let pending_response =
            wait_for_pending_intercept(&proxy, |item| item.direction == Direction::Response).await;
        assert!(pending_response.is_binary);
        let mut edited_headers = pending_response.headers;
        edited_headers.push(header("X-Edited", "yes"));
        proxy
            .resolve_intercept(
                pending_response.flow_id,
                InterceptDecision::ForwardModified {
                    method: None,
                    url: None,
                    status: None,
                    headers: edited_headers,
                    body_text: None,
                    body_base64: Some(pending_response.body_base64),
                },
            )
            .expect("forward response");

        let client_response = request_task.await.expect("request task");
        let received_request = received_requests
            .lock()
            .expect("lock received requests")
            .pop()
            .expect("upstream received request");

        for (label, headers, body) in [
            ("request", received_request.headers, received_request.body),
            ("response", client_response.headers, client_response.body),
        ] {
            assert_eq!(body, compressed_body, "{label} body");
            let content_encodings: Vec<&str> = headers
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("content-encoding"))
                .map(|(_, value)| value.as_str())
                .collect();
            assert_eq!(content_encodings, ["gzip"], "{label} encoding");
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn header_edits_forward_the_full_body_past_the_capture_limit() {
    const CAPTURE_LIMIT_BYTES: usize = 64;
    let data_dir = unique_temp_dir("large-body");
    let storage = Storage::open_in_memory().expect("open in-memory storage");
    let config = ProxyConfig {
        listen_host: "127.0.0.1".to_owned(),
        listen_port: 0,
        intercept_enabled: true,
        max_body_capture_bytes: CAPTURE_LIMIT_BYTES,
        ..ProxyConfig::default()
    };
    let (proxy, proxy_addr) = start_proxy_with_config(&data_dir, config, storage).await;
    let (upstream_addr, _upstream_task) = spawn_http_server(Arc::new(|request| HttpResponseSpec {
        status: 200,
        headers: vec![("Content-Type".to_owned(), "text/plain".to_owned())],
        body: request.body,
    }))
    .await;

    let full_body = "large-body ".repeat(100).into_bytes();
    let request_url = format!("http://{upstream_addr}/large");
    let request_body = full_body.clone();
    let request_task = tokio::spawn(async move {
        send_proxy_http(proxy_addr, "POST", &request_url, Vec::new(), request_body).await
    });

    let pending_request =
        wait_for_pending_intercept(&proxy, |item| item.direction == Direction::Request).await;
    assert!(pending_request.body_truncated);
    let truncated_text = pending_request.body_text.expect("truncated text");
    assert_eq!(truncated_text.len(), CAPTURE_LIMIT_BYTES);

    let truncated_body_error = proxy
        .resolve_intercept(
            pending_request.flow_id,
            InterceptDecision::ForwardAndInterceptResponse {
                method: None,
                url: None,
                headers: pending_request.headers.clone(),
                body_text: Some(truncated_text),
                body_base64: None,
            },
        )
        .expect_err("reject truncated body");
    assert!(matches!(truncated_body_error, ProxyError::Validation(_)));
    assert_eq!(proxy.list_pending_intercepts().len(), 1);

    proxy
        .resolve_intercept(
            pending_request.flow_id,
            InterceptDecision::ForwardAndInterceptResponse {
                method: None,
                url: None,
                headers: pending_request.headers,
                body_text: None,
                body_base64: None,
            },
        )
        .expect("forward request");

    let pending_response =
        wait_for_pending_intercept(&proxy, |item| item.direction == Direction::Response).await;
    assert!(pending_response.body_truncated);
    let mut edited_headers = pending_response.headers;
    edited_headers.push(header("X-Edited", "yes"));
    proxy
        .resolve_intercept(
            pending_response.flow_id,
            InterceptDecision::ForwardModified {
                method: None,
                url: None,
                status: None,
                headers: edited_headers,
                body_text: None,
                body_base64: None,
            },
        )
        .expect("forward response");

    let client_response = request_task.await.expect("request task");
    assert_eq!(client_response.body, full_body);
    assert!(client_response
        .headers
        .iter()
        .any(|(name, value)| name.eq_ignore_ascii_case("x-edited") && value == "yes"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn unreachable_upstream_is_reported_once() {
    let (_proxy, proxy_addr, _data_dir) = start_default_proxy().await;
    let unused_listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("reserve port");
    let unused_addr = unused_listener.local_addr().expect("reserved address");
    drop(unused_listener);

    let response = send_proxy_http(
        proxy_addr,
        "GET",
        &format!("http://{unused_addr}/"),
        Vec::new(),
        Vec::new(),
    )
    .await;

    assert_eq!(response.status, 502);
    let message = String::from_utf8_lossy(&response.body);
    assert!(
        message.starts_with("proxy error: upstream request failed: "),
        "{message}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn importing_a_session_loses_no_new_or_waiting_flows() {
    let (upstream_addr, _upstream_task) =
        spawn_http_server(Arc::new(|_| HttpResponseSpec::json(200, &json!({})))).await;
    let send = |proxy_addr: SocketAddr, path: &str| {
        let url = format!("http://{upstream_addr}{path}");
        async move { send_proxy_http(proxy_addr, "GET", &url, Vec::new(), Vec::new()).await }
    };

    let (source, source_addr, source_dir) = start_default_proxy().await;
    for path in ["/imported-1", "/imported-2", "/imported-3"] {
        send(source_addr, path).await;
    }
    let session_path = source_dir.join("session.mandar");
    source
        .export_session(&session_path)
        .await
        .expect("export session");

    let (proxy, proxy_addr, _data_dir) = start_default_proxy().await;
    proxy
        .set_intercept_enabled(true)
        .await
        .expect("enable intercept");
    let waiting_request = tokio::spawn(send(proxy_addr, "/waiting"));
    wait_for_pending_intercept(&proxy, |_| true).await;

    proxy
        .import_session(&session_path)
        .await
        .expect("import session");
    // Turning Intercept off releases the request and its response.
    proxy
        .set_intercept_enabled(false)
        .await
        .expect("disable intercept");
    tokio::time::timeout(Duration::from_secs(5), waiting_request)
        .await
        .expect("waiting request finishes in time")
        .expect("waiting request");
    send(proxy_addr, "/new").await;

    let flows = proxy
        .query_flows(FlowQuery::default())
        .await
        .expect("query flows");
    let paths: Vec<&str> = flows.iter().map(|flow| flow.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "/new",
            "/waiting",
            "/imported-3",
            "/imported-2",
            "/imported-1"
        ]
    );
}

async fn spawn_echoing_websocket_server() -> (SocketAddr, JoinHandle<()>) {
    let (certificate, private_key) = self_signed_localhost_certificate();
    let server_config = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(vec![certificate], private_key)
        .expect("build websocket server config");
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(server_config));
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind websocket server");
    let addr = listener.local_addr().expect("websocket server addr");

    let task = tokio::spawn(async move {
        while let Ok((tcp_stream, _)) = listener.accept().await {
            let acceptor = acceptor.clone();
            tokio::spawn(async move {
                let mut stream = acceptor.accept(tcp_stream).await.expect("accept tls");
                let handshake = read_until_blank_line(&mut stream).await;
                if handshake.starts_with("GET /refused ") {
                    let refusal =
                        b"HTTP/1.1 403 Forbidden\r\nX-Reason: no\r\nContent-Length: 0\r\n\r\n";
                    stream.write_all(refusal).await.expect("refuse websocket");
                    stream.flush().await.expect("flush refusal");
                    return;
                }
                let accepted = b"HTTP/1.1 101 Switching Protocols\r\n\
                    Connection: Upgrade\r\nUpgrade: websocket\r\n\
                    Sec-WebSocket-Protocol: chat\r\n\r\n\x81\x05early";
                stream.write_all(accepted).await.expect("accept websocket");
                stream.flush().await.expect("flush acceptance");
                let (mut reader, mut writer) = tokio::io::split(stream);
                let _ = tokio::io::copy(&mut reader, &mut writer).await;
            });
        }
    });
    (addr, task)
}

async fn read_until_blank_line<S: tokio::io::AsyncRead + Unpin>(stream: &mut S) -> String {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        head.push(stream.read_u8().await.expect("read message head"));
    }
    String::from_utf8(head).expect("message head is text")
}

async fn check_websocket_relay(impersonation: ImpersonationConfig) {
    let data_dir = unique_temp_dir("websocket");
    let config = ProxyConfig {
        listen_port: 0,
        allow_insecure_upstream_tls: true,
        impersonation,
        ..ProxyConfig::default()
    };
    let storage = Storage::open_in_memory().expect("open storage");
    let (proxy, proxy_addr) = start_proxy_with_config(&data_dir, config, storage).await;
    let (upstream_addr, _upstream_task) = spawn_echoing_websocket_server().await;
    let port = upstream_addr.port();
    let handshake = |path: &str| {
        format!(
            "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\
             User-Agent: Mozilla/5.0 (X11) Chrome/154.0.0.0 Safari/537.36\r\n\
             Connection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\n\
             Sec-WebSocket-Protocol: chat\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n"
        )
    };

    let mut refused = open_mitm_tunnel(&proxy, proxy_addr, &data_dir, port).await;
    refused
        .write_all(handshake("/refused").as_bytes())
        .await
        .expect("send handshake");
    let refusal = read_until_blank_line(&mut refused).await.to_lowercase();
    assert!(refusal.starts_with("http/1.1 403"), "{refusal}");
    assert!(refusal.contains("x-reason: no"), "{refusal}");

    let mut websocket = open_mitm_tunnel(&proxy, proxy_addr, &data_dir, port).await;
    websocket
        .write_all(handshake("/chat").as_bytes())
        .await
        .expect("send handshake");
    let acceptance = read_until_blank_line(&mut websocket).await.to_lowercase();
    assert!(acceptance.starts_with("http/1.1 101"), "{acceptance}");
    assert!(
        acceptance.contains("sec-websocket-protocol: chat"),
        "{acceptance}"
    );

    let masked_text_frame = [
        0x81,
        0x84,
        1,
        2,
        3,
        4,
        b'p' ^ 1,
        b'o' ^ 2,
        b'n' ^ 3,
        b'g' ^ 4,
    ];
    websocket
        .write_all(&masked_text_frame)
        .await
        .expect("send frame");
    let mut echoed = [0; 17];
    tokio::time::timeout(Duration::from_secs(5), websocket.read_exact(&mut echoed))
        .await
        .expect("echo arrives in time")
        .expect("read echo");
    assert_eq!(&echoed[..7], b"\x81\x05early");
    assert_eq!(echoed[7..], masked_text_frame);

    let refused_flow = wait_for_flow(&proxy, |flow| flow.path == "/refused").await;
    assert_eq!(refused_flow.summary.scheme, "wss");
    assert_eq!(refused_flow.summary.status, Some(403));
    assert!(refused_flow.summary.total_ms.is_some());

    let open_flow = wait_for_flow(&proxy, |flow| flow.response_bytes == 9).await;
    assert_eq!(open_flow.summary.path, "/chat");
    assert_eq!(open_flow.summary.status, Some(101));
    assert_eq!(open_flow.summary.request_bytes, 4);
    assert_eq!(open_flow.summary.total_ms, None);
    let page = proxy
        .list_websocket_messages(open_flow.summary.id, None)
        .await
        .expect("list messages");
    let mut conversation: Vec<(WebSocketSender, &str)> = page
        .messages
        .iter()
        .map(|message| (message.sender, message.preview.as_str()))
        .collect();
    conversation.sort_by_key(|(_, preview)| *preview == "pong");
    assert_eq!(conversation[0], (WebSocketSender::Server, "early"));
    assert_eq!(conversation.len(), 3);
    assert!(conversation.contains(&(WebSocketSender::Client, "pong")));
    assert!(conversation.contains(&(WebSocketSender::Server, "pong")));

    proxy.stop().await.expect("stop proxy");
    let closed_flow = proxy
        .get_flow_detail(open_flow.summary.id)
        .await
        .expect("get flow")
        .expect("flow exists");
    assert!(closed_flow.summary.total_ms.is_some());
    assert_eq!(closed_flow.summary.error, None);
    let mut leftover = Vec::new();
    // Closing without a TLS goodbye is an error here, and either way the tunnel has ended.
    let _ = tokio::time::timeout(Duration::from_secs(5), websocket.read_to_end(&mut leftover))
        .await
        .expect("stopping the proxy ends open websockets");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn failed_websockets_are_recorded_except_for_passthrough_hosts() {
    for is_passthrough in [false, true] {
        let mut config = ProxyConfig {
            listen_port: 0,
            ..ProxyConfig::default()
        };
        if is_passthrough {
            config.tls_passthrough_hosts = vec!["127.0.0.1".to_owned()];
        }
        let storage = Storage::open_in_memory().expect("open storage");
        let data_dir = unique_temp_dir("websocket-failure");
        let (proxy, proxy_addr) = start_proxy_with_config(&data_dir, config, storage).await;

        let response = send_proxy_http(
            proxy_addr,
            "GET",
            "http://127.0.0.1:1/socket",
            vec![
                ("Connection".to_owned(), "Upgrade".to_owned()),
                ("Upgrade".to_owned(), "websocket".to_owned()),
            ],
            Vec::new(),
        )
        .await;
        assert_eq!(response.status, 502);
        let message = String::from_utf8_lossy(&response.body);
        assert_eq!(message.matches("proxy error").count(), 1, "{message}");

        let flows = proxy
            .query_flows(FlowQuery::default())
            .await
            .expect("query flows");
        if is_passthrough {
            assert!(flows.is_empty());
        } else {
            assert_eq!(flows.len(), 1);
            assert_eq!(flows[0].scheme, "ws");
            assert!(flows[0].error.is_some());
        }
        proxy.stop().await.expect("stop proxy");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn secure_websockets_are_relayed() {
    check_websocket_relay(ImpersonationConfig::default()).await;
}

#[cfg(feature = "impersonate")]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn secure_websockets_are_relayed_while_impersonating() {
    check_websocket_relay(ImpersonationConfig {
        enabled: true,
        ..ImpersonationConfig::default()
    })
    .await;
}

fn stopped_proxy(config: ProxyConfig) -> ProxyService {
    let storage = Storage::open_in_memory().expect("open in-memory storage");
    ProxyService::new_with_config(&unique_temp_dir("repeater"), storage, config)
        .expect("create proxy")
}

fn repeater_send_id(id: &str) -> RepeaterSendId {
    RepeaterSendId(id.to_owned())
}

fn find_captured_header<'a>(request: &'a CapturedHttpRequest, name: &str) -> Option<&'a str> {
    request
        .headers
        .iter()
        .find(|(header_name, _)| header_name.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

async fn spawn_recording_server(
    response: fn() -> HttpResponseSpec,
) -> (SocketAddr, Arc<Mutex<Vec<CapturedHttpRequest>>>) {
    let received_requests = Arc::new(Mutex::new(Vec::new()));
    let requests_for_handler = received_requests.clone();
    let (address, _server_task) = spawn_http_server(Arc::new(move |request| {
        requests_for_handler
            .lock()
            .expect("lock received requests")
            .push(request);
        response()
    }))
    .await;
    (address, received_requests)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn repeater_sends_the_request_as_written_while_the_proxy_is_off() {
    let (address, received_requests) = spawn_recording_server(|| HttpResponseSpec {
        status: 404,
        headers: vec![("Content-Encoding".to_owned(), "gzip".to_owned())],
        body: gzip_encode(b"nothing here"),
    })
    .await;
    let proxy = stopped_proxy(ProxyConfig::default());

    let response = proxy
        .send_repeater_request(
            repeater_send_id("first"),
            RepeaterRequest {
                method: "PATCH".to_owned(),
                url: format!("http://{address}/a/../b?c=1"),
                headers: vec![
                    header("Host", "internal.example"),
                    header("X-Token", "abc"),
                    header("Content-Length", "9999"),
                ],
                body: RepeaterBody::Text {
                    text: "one\r\ntwo".to_owned(),
                },
            },
        )
        .await
        .expect("repeater response");

    assert_eq!(response.status, 404);
    assert_eq!(response.message.body_text.as_deref(), Some("nothing here"));
    assert!(!response.body_truncated);

    let received = received_requests.lock().expect("lock received requests")[0].clone();
    assert_eq!(received.method, "PATCH");
    assert_eq!(received.path, "/a/../b");
    assert_eq!(received.query.as_deref(), Some("c=1"));
    assert_eq!(received.body, b"one\r\ntwo");
    assert_eq!(
        find_captured_header(&received, "host"),
        Some("internal.example")
    );
    assert_eq!(find_captured_header(&received, "x-token"), Some("abc"));
    assert_eq!(find_captured_header(&received, "content-length"), Some("8"));

    let recorded_flows = proxy
        .query_flows(FlowQuery::default())
        .await
        .expect("query flows");
    assert!(recorded_flows.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn repeater_sends_binary_bodies_and_cuts_off_large_responses() {
    let (address, received_requests) = spawn_recording_server(|| HttpResponseSpec {
        status: 200,
        headers: Vec::new(),
        body: vec![b'a'; 100],
    })
    .await;
    let proxy = stopped_proxy(ProxyConfig {
        max_body_capture_bytes: 64,
        ..ProxyConfig::default()
    });

    let response = proxy
        .send_repeater_request(
            repeater_send_id("binary"),
            RepeaterRequest {
                method: "POST".to_owned(),
                url: format!("http://{address}/upload"),
                headers: Vec::new(),
                body: RepeaterBody::Binary {
                    base64: "AAH/".to_owned(),
                },
            },
        )
        .await
        .expect("repeater response");

    assert_eq!(response.message.size_bytes, 64);
    assert!(response.body_truncated);

    let received = received_requests.lock().expect("lock received requests")[0].clone();
    assert_eq!(received.body, [0x00, 0x01, 0xff]);
    assert_eq!(
        find_captured_header(&received, "host"),
        Some(address.to_string().as_str())
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn repeater_requests_can_be_cancelled() {
    let silent_listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind silent server");
    let address = silent_listener.local_addr().expect("silent server address");
    let proxy = stopped_proxy(ProxyConfig::default());

    let sending_proxy = proxy.clone();
    let send_task = tokio::spawn(async move {
        sending_proxy
            .send_repeater_request(
                repeater_send_id("slow"),
                RepeaterRequest {
                    method: "GET".to_owned(),
                    url: format!("http://{address}/"),
                    headers: Vec::new(),
                    body: RepeaterBody::Text {
                        text: String::new(),
                    },
                },
            )
            .await
    });
    let _connection = silent_listener.accept().await.expect("accept connection");
    proxy.cancel_repeater_request(&repeater_send_id("slow"));

    let result = tokio::time::timeout(Duration::from_secs(5), send_task)
        .await
        .expect("cancelled in time")
        .expect("join send task");
    assert!(matches!(result, Err(ProxyError::RepeaterCancelled)));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn repeater_explains_why_a_connection_failed() {
    let unused_listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind unused port");
    let address = unused_listener.local_addr().expect("unused address");
    drop(unused_listener);

    let error = stopped_proxy(ProxyConfig::default())
        .send_repeater_request(
            repeater_send_id("refused"),
            RepeaterRequest {
                method: "GET".to_owned(),
                url: format!("http://{address}/"),
                headers: Vec::new(),
                body: RepeaterBody::Text {
                    text: String::new(),
                },
            },
        )
        .await
        .expect_err("connection is refused");

    assert!(
        error.to_string().contains("refused"),
        "unhelpful error: {error}"
    );
}
