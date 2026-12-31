use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use http_body_util::BodyExt;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_rustls::server::TlsStream;

use super::*;
use crate::types::ImpersonationConfig;

const TEST_TIMEOUT: Duration = Duration::from_secs(10);
const EMPTY_RESPONSE: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n";

struct TlsServer {
    address: SocketAddr,
    connections: mpsc::Receiver<TlsStream<TcpStream>>,
}

impl TlsServer {
    async fn start() -> Self {
        let key_pair = rcgen::KeyPair::generate().expect("generate key");
        let certificate = rcgen::CertificateParams::new(vec!["localhost".to_owned()])
            .expect("certificate params")
            .self_signed(&key_pair)
            .expect("self-sign certificate");
        let private_key = rustls::pki_types::PrivatePkcs8KeyDer::from(key_pair.serialize_der());
        let provider = Arc::new(crate::ca::ring_crypto_provider());
        let server_config = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .expect("protocol versions")
            .with_no_client_auth()
            .with_single_cert(vec![certificate.der().clone()], private_key.into())
            .expect("server config");
        let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(server_config));

        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let address = listener.local_addr().expect("local address");
        let (connection_sender, connections) = mpsc::channel(16);
        tokio::spawn(async move {
            while let Ok((tcp_stream, _)) = listener.accept().await {
                if let Ok(tls_stream) = acceptor.accept(tcp_stream).await {
                    if connection_sender.send(tls_stream).await.is_err() {
                        return;
                    }
                }
            }
        });
        Self {
            address,
            connections,
        }
    }

    fn url(&self, path: &str) -> String {
        format!("https://{}{path}", self.address)
    }

    async fn next_connection(&mut self) -> TlsStream<TcpStream> {
        within_timeout(self.connections.recv())
            .await
            .expect("server connection")
    }

    async fn answer_with(&mut self, response: &[u8]) -> String {
        let mut connection = self.next_connection().await;
        let request = read_request(&mut connection).await;
        connection
            .write_all(response)
            .await
            .expect("write response");
        connection.shutdown().await.expect("close connection");
        request
    }
}

async fn read_request(connection: &mut TlsStream<TcpStream>) -> String {
    let mut request = Vec::new();
    while !request.ends_with(b"\r\n\r\n") {
        request.push(connection.read_u8().await.expect("read request head"));
    }

    let head = String::from_utf8(request.clone()).expect("request head is text");
    let body_length = head
        .lines()
        .find_map(|line| line.strip_prefix("Content-Length: "))
        .map_or(0, |length| length.parse().expect("content length"));
    let mut body = vec![0; body_length];
    connection
        .read_exact(&mut body)
        .await
        .expect("read request body");
    head + &String::from_utf8(body).expect("request body is text")
}

async fn within_timeout<F: std::future::Future>(future: F) -> F::Output {
    tokio::time::timeout(TEST_TIMEOUT, future)
        .await
        .expect("finished in time")
}

fn impersonator(allow_insecure_upstream_tls: bool) -> Impersonator {
    let config = ProxyConfig {
        allow_insecure_upstream_tls,
        impersonation: ImpersonationConfig {
            enabled: true,
            browser: ImpersonatedBrowser::MatchClient,
        },
        ..ProxyConfig::default()
    };
    Impersonator::from_config(&config)
        .expect("start impersonator")
        .expect("impersonation is enabled")
}

fn request(method: &str, url: String, headers: &[(&str, &str)], body: &str) -> UpstreamRequest {
    UpstreamRequest {
        method: method.to_owned(),
        url,
        headers: headers
            .iter()
            .map(|(name, value)| HttpHeader {
                name: (*name).to_owned(),
                value: (*value).to_owned(),
            })
            .collect(),
        host_override: None,
        body: body.as_bytes().to_vec(),
    }
}

async fn send(
    impersonator: &Impersonator,
    request: UpstreamRequest,
) -> Result<UpstreamResponse, ProxyError> {
    within_timeout(impersonator.send(request, ImpersonationProfile::Chrome154)).await
}

async fn exchange(
    request: UpstreamRequest,
    server: &mut TlsServer,
    response: &[u8],
) -> (String, UpstreamResponse) {
    let impersonator = impersonator(true);
    let (received_request, response) =
        tokio::join!(server.answer_with(response), send(&impersonator, request));
    (received_request, response.expect("upstream response"))
}

async fn read_body(response: UpstreamResponse) -> Vec<u8> {
    within_timeout(response.body.collect())
        .await
        .expect("read body")
        .to_bytes()
        .to_vec()
}

#[tokio::test]
async fn request_reaches_the_server_exactly_as_the_client_wrote_it() {
    let mut server = TlsServer::start().await;
    let request = request(
        "GET",
        server.url("/a/../b/./c?q=x|y{z}"),
        &[
            ("host", "ignored.example"),
            ("proxy-connection", "keep-alive"),
            ("x-last", "9"),
            ("sec-ch-ua", "\"Chromium\";v=\"154\""),
            ("x-empty", ""),
            ("cookie", "a=1; b=2"),
            ("x-repeated", "one"),
            ("x-repeated", "two"),
        ],
        "",
    );

    let (received_request, response) = exchange(request, &mut server, EMPTY_RESPONSE).await;

    assert_eq!(response.status, 200);
    let expected_request = format!(
        "GET /a/../b/./c?q=x|y{{z}} HTTP/1.1\r\n\
         Host: {}\r\n\
         X-Last: 9\r\n\
         sec-ch-ua: \"Chromium\";v=\"154\"\r\n\
         X-Empty:\r\n\
         Cookie: a=1; b=2\r\n\
         X-Repeated: one\r\n\
         X-Repeated: two\r\n\r\n",
        server.address
    );
    assert_eq!(received_request, expected_request);
}

#[tokio::test]
async fn host_override_replaces_the_host_from_the_url() {
    let mut server = TlsServer::start().await;
    let mut request = request(
        "GET",
        server.url("/"),
        &[("host", "internal.example"), ("x-last", "9")],
        "",
    );
    request.host_override = Some("internal.example".to_owned());

    let (received_request, _) = exchange(request, &mut server, EMPTY_RESPONSE).await;

    assert_eq!(
        received_request,
        "GET / HTTP/1.1\r\nHost: internal.example\r\nX-Last: 9\r\n\r\n"
    );
}

#[tokio::test]
async fn request_bodies_are_sent_without_invented_headers() {
    let mut server = TlsServer::start().await;
    let post = request("POST", server.url("/"), &[("content-length", "999")], "hi");
    let (received_post, _) = exchange(post, &mut server, EMPTY_RESPONSE).await;
    assert_eq!(
        received_post,
        format!(
            "POST / HTTP/1.1\r\nHost: {}\r\nContent-Length: 2\r\n\r\nhi",
            server.address
        )
    );

    let empty_put = request("PUT", server.url("/"), &[], "");
    let (received_put, _) = exchange(empty_put, &mut server, EMPTY_RESPONSE).await;
    assert!(received_put.starts_with("PUT / HTTP/1.1\r\n"));
    assert!(received_put.contains("\r\nContent-Length: 0\r\n"));

    let get_with_body = request("GET", server.url("/"), &[], "query");
    let (received_get, _) = exchange(get_with_body, &mut server, EMPTY_RESPONSE).await;
    assert!(received_get.starts_with("GET / HTTP/1.1\r\n"));
    assert!(received_get.ends_with("\r\n\r\nquery"));
}

#[tokio::test]
async fn response_is_returned_untouched() {
    let mut server = TlsServer::start().await;
    let raw_response = b"HTTP/1.1 103 Early Hints\r\nLink: </a.css>\r\n\r\n\
        HTTP/1.1 302 Found\r\n\
        Location: https://127.0.0.1:1/elsewhere\r\n\
        Set-Cookie: a=1\r\n\
        Set-Cookie: b=2\r\n\
        Content-Encoding: gzip\r\n\
        Content-Length: 8\r\n\r\n\
        not gzip";

    let request = request("GET", server.url("/"), &[], "");
    let (_, response) = exchange(request, &mut server, raw_response).await;

    assert_eq!(response.status, 302);
    let received_headers: Vec<(&str, &str)> = response
        .headers
        .iter()
        .map(|header| (header.name.as_str(), header.value.as_str()))
        .collect();
    assert_eq!(
        received_headers,
        [
            ("Location", "https://127.0.0.1:1/elsewhere"),
            ("Set-Cookie", "a=1"),
            ("Set-Cookie", "b=2"),
            ("Content-Encoding", "gzip"),
            ("Content-Length", "8"),
        ]
    );
    assert_eq!(read_body(response).await, b"not gzip");
}

#[tokio::test]
async fn head_response_does_not_wait_for_a_body() {
    let mut server = TlsServer::start().await;
    let request = request("HEAD", server.url("/"), &[], "");
    let raw_response = b"HTTP/1.1 200 OK\r\nContent-Length: 500\r\n\r\n";

    let (received_request, response) = exchange(request, &mut server, raw_response).await;

    assert!(received_request.starts_with("HEAD / HTTP/1.1\r\n"));
    assert!(read_body(response).await.is_empty());
}

#[tokio::test]
async fn slow_reader_gets_the_whole_body_without_blocking_other_requests() {
    let mut server = TlsServer::start().await;
    let impersonator = impersonator(true);
    let large_body: Vec<u8> = (0..8 * 1024 * 1024_u32).map(|index| index as u8).collect();

    let large_request = request("GET", server.url("/large"), &[], "");
    let small_request = request("GET", server.url("/small"), &[], "");
    let (mut connection, large_response) = tokio::join!(
        async {
            let mut connection = server.next_connection().await;
            read_request(&mut connection).await;
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
                large_body.len()
            );
            connection
                .write_all(head.as_bytes())
                .await
                .expect("write head");
            connection.flush().await.expect("flush head");
            connection
        },
        send(&impersonator, large_request)
    );
    let large_response = large_response.expect("large response");
    let sent_body = large_body.clone();
    let mut upload = tokio::spawn(async move {
        connection.write_all(&sent_body).await.expect("write body");
        connection.shutdown().await.expect("close connection");
    });

    let stalled = tokio::time::timeout(Duration::from_millis(500), &mut upload).await;
    assert!(stalled.is_err(), "an unread body must hold the server back");

    let (_, small_response) = tokio::join!(
        server.answer_with(EMPTY_RESPONSE),
        send(&impersonator, small_request)
    );
    assert_eq!(small_response.expect("small response").status, 200);

    assert!(read_body(large_response).await == large_body);
    within_timeout(upload).await.expect("upload finished");
}

#[tokio::test]
async fn cut_off_body_is_reported_as_an_error() {
    let mut server = TlsServer::start().await;
    let request = request("GET", server.url("/"), &[], "");
    let raw_response = b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\npartial";

    let (_, response) = exchange(request, &mut server, raw_response).await;

    assert!(within_timeout(response.body.collect()).await.is_err());
}

#[tokio::test]
async fn giving_up_on_a_request_closes_its_connection() {
    let mut server = TlsServer::start().await;
    let impersonator = impersonator(true);
    let request = request("GET", server.url("/"), &[], "");
    let pending = tokio::spawn({
        let impersonator = impersonator.clone();
        async move { send(&impersonator, request).await.map(|_| ()) }
    });

    let mut connection = server.next_connection().await;
    read_request(&mut connection).await;
    pending.abort();

    let mut remaining = Vec::new();
    // rustls reports a missing close_notify as an error, and either way the peer has gone.
    let _ = within_timeout(connection.read_to_end(&mut remaining)).await;
    assert!(remaining.is_empty());
}

#[tokio::test]
async fn dropping_the_impersonator_stops_its_worker() {
    let impersonator = impersonator(true);
    let multi = Arc::downgrade(&impersonator.worker.multi);

    drop(impersonator);

    within_timeout(async {
        while multi.strong_count() > 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;
}

#[tokio::test]
async fn untrusted_certificates_are_refused_by_default() {
    let server = TlsServer::start().await;
    let request = request("GET", server.url("/"), &[], "");

    let error = send(&impersonator(false), request)
        .await
        .err()
        .expect("self-signed certificate must be refused");

    assert!(error.to_string().contains("certificate"), "{error}");
}

#[tokio::test]
async fn host_names_are_looked_up_by_the_system() {
    let mut server = TlsServer::start().await;
    let url = format!("https://localhost:{}/", server.address.port());

    let (received_request, response) =
        exchange(request("GET", url, &[], ""), &mut server, EMPTY_RESPONSE).await;

    assert_eq!(response.status, 200);
    assert!(received_request.contains(&format!("Host: localhost:{}", server.address.port())));

    let unknown_host = request("GET", "https://mandar.invalid/".to_owned(), &[], "");
    let error = send(&impersonator(true), unknown_host)
        .await
        .err()
        .expect("unknown host must fail");
    assert!(error.to_string().contains("could not resolve"), "{error}");
}

const WEBSOCKET_HEADERS: [(&str, &str); 9] = [
    ("host", "ignored.example"),
    ("connection", "keep-alive, Upgrade"),
    ("user-agent", "Browser"),
    ("upgrade", "websocket"),
    ("sec-websocket-version", "13"),
    ("proxy-authorization", "secret"),
    ("cookie", "sid=1"),
    ("sec-websocket-key", "dGhlIHNhbXBsZSBub25jZQ=="),
    ("sec-websocket-extensions", "permessage-deflate"),
];

async fn open_websocket(url: String) -> Result<WebSocketResponse, ProxyError> {
    let handshake = request("GET", url, &WEBSOCKET_HEADERS, "");
    let impersonator = impersonator(true);
    within_timeout(impersonator.open_websocket(handshake, ImpersonationProfile::Chrome154)).await
}

/// Returns the server's end of the connection, the handshake it received and Mandar's result.
async fn websocket_exchange(
    server: &mut TlsServer,
    response: &[u8],
) -> (TlsStream<TcpStream>, String, WebSocketResponse) {
    let url = server.url("/a/../chat?x=|");
    let answer_handshake = async {
        let mut connection = server.next_connection().await;
        let handshake = read_request(&mut connection).await;
        connection
            .write_all(response)
            .await
            .expect("write response");
        connection.flush().await.expect("flush response");
        (connection, handshake)
    };
    let ((connection, handshake), response) = tokio::join!(answer_handshake, open_websocket(url));
    (connection, handshake, response.expect("websocket response"))
}

#[tokio::test]
async fn websocket_handshake_keeps_the_browsers_spelling_and_order() {
    let mut server = TlsServer::start().await;
    let (_, handshake, _) = websocket_exchange(&mut server, EMPTY_RESPONSE).await;

    let expected_handshake = format!(
        "GET /a/../chat?x=| HTTP/1.1\r\n\
         Host: {}\r\n\
         Connection: keep-alive, Upgrade\r\n\
         User-Agent: Browser\r\n\
         Upgrade: websocket\r\n\
         Sec-WebSocket-Version: 13\r\n\
         Cookie: sid=1\r\n\
         Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\
         Sec-WebSocket-Extensions: permessage-deflate\r\n\r\n",
        server.address
    );
    assert_eq!(handshake, expected_handshake);
}

#[tokio::test]
async fn websocket_carries_raw_bytes_both_ways() {
    let mut server = TlsServer::start().await;
    let accepted = b"HTTP/1.1 101 Switching Protocols\r\n\
        Sec-WebSocket-Protocol: chat\r\n\r\nearly";
    let (server_side, _, response) = websocket_exchange(&mut server, accepted).await;
    let WebSocketResponse::Accepted {
        headers,
        mut connection,
    } = response
    else {
        panic!("the handshake was accepted");
    };
    assert_eq!(headers.len(), 1);
    assert_eq!(headers[0].value, "chat");

    let mut early_bytes = [0; 5];
    within_timeout(connection.read_exact(&mut early_bytes))
        .await
        .expect("read bytes sent with the handshake");
    assert_eq!(&early_bytes, b"early");

    let payload: Vec<u8> = (0..4 * 1024 * 1024_u32).map(|index| index as u8).collect();
    let echo_server = tokio::spawn(async move {
        let (mut reader, mut writer) = tokio::io::split(server_side);
        tokio::io::copy(&mut reader, &mut writer).await
    });
    let (mut reader, mut writer) = tokio::io::split(connection);
    let sent_payload = payload.clone();
    let sender = tokio::spawn(async move {
        writer.write_all(&sent_payload).await.expect("send payload");
        writer.shutdown().await.expect("finish sending");
    });
    let mut echoed_payload = vec![0; payload.len()];
    within_timeout(reader.read_exact(&mut echoed_payload))
        .await
        .expect("read echo");

    assert!(echoed_payload == payload);
    within_timeout(sender).await.expect("sender finished");
    // The server only stops echoing once it has seen that Mandar finished sending.
    let _ = within_timeout(echo_server)
        .await
        .expect("server saw the end");
}

#[tokio::test]
async fn refused_websocket_reports_the_servers_answer() {
    let mut server = TlsServer::start().await;
    let refusal = b"HTTP/1.1 403 Forbidden\r\nX-Reason: no\r\nContent-Length: 6\r\n\r\ndenied";
    let (_, _, response) = websocket_exchange(&mut server, refusal).await;

    let WebSocketResponse::Refused(refusal) = response else {
        panic!("the handshake was refused");
    };
    assert_eq!(refusal.status, 403);
    assert_eq!(refusal.headers[0].value, "no");
}

#[tokio::test]
async fn websocket_to_an_untrusted_server_is_refused_by_default() {
    let server = TlsServer::start().await;
    let handshake = request("GET", server.url("/"), &WEBSOCKET_HEADERS, "");

    let result = within_timeout(
        impersonator(false).open_websocket(handshake, ImpersonationProfile::Chrome154),
    )
    .await;

    let error = result.err().expect("self-signed certificate");
    assert!(error.to_string().contains("certificate"), "{error}");
}

#[test]
fn only_https_browser_requests_are_impersonated() {
    let impersonator = impersonator(true);
    let chrome = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) \
        Chrome/154.0.0.0 Safari/537.36";
    let profile_for = |url: &str, user_agent: &str| {
        let headers = [("user-agent", user_agent)];
        impersonator.profile_for(&request("GET", url.to_owned(), &headers, ""))
    };

    assert_eq!(
        profile_for("https://example.com/", chrome),
        Some(ImpersonationProfile::Chrome154)
    );
    assert_eq!(profile_for("http://example.com/", chrome), None);
    assert_eq!(profile_for("https://example.com/", "curl/8.7.1"), None);
}

#[test]
fn every_profile_is_known_to_the_library() {
    CurlMulti::new().expect("initialize curl");
    for info in profile_catalog() {
        let easy = curl::CurlEasy::new().expect("easy handle");
        easy.impersonate_without_headers(profiles::curl_target(info.profile))
            .unwrap_or_else(|error| panic!("{}: {error}", info.label));
    }
}
