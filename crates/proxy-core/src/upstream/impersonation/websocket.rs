//! A WebSocket gets its own connection, outside the shared worker: curl connects and shakes hands
//! like the browser, then Mandar speaks HTTP/1.1 and raw WebSocket bytes over it.

use std::io;
use std::os::fd::{AsRawFd, RawFd};
use std::pin::Pin;
use std::task::{ready, Context, Poll};

use bytes::{Buf, BytesMut};
use curl_impersonate_sys as sys;
use hudsucker::Body;
use tokio::io::unix::AsyncFd;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};

use crate::error::ProxyError;
use crate::types::{HttpHeader, ImpersonationProfile};
use crate::upstream::{websocket_headers, UpstreamRequest, UpstreamResponse, WebSocketResponse};

use super::connection::{configure_connection, ConnectionOptions};
use super::curl::{
    describe_error, finish_sending, CurlEasy, CurlList, ErrorBuffer, SharedWithCurl,
};
use super::request::{c_string, wire_header_name, UpstreamTarget};

const SWITCHING_PROTOCOLS: u16 = 101;
const MAX_RESPONSE_HEAD_BYTES: usize = 64 * 1024;
const MAX_RESPONSE_HEADERS: usize = 128;

pub(super) async fn open(
    handshake: UpstreamRequest,
    profile: ImpersonationProfile,
    verifies_certificates: bool,
) -> Result<WebSocketResponse, ProxyError> {
    let target = UpstreamTarget::parse(&handshake.url)?;
    let request_head = handshake_request_head(&target, &handshake.headers);
    let connection_url = c_string(format!("wss://{}/", target.authority()))?;
    let resolved_host = target.resolve().await?;

    let connect = move || {
        let resolve_list = CurlList::from_lines(resolved_host.as_slice())?;
        BrowserConnection::connect(
            profile,
            &connection_url,
            resolve_list,
            verifies_certificates,
        )
    };
    let connection = tokio::task::spawn_blocking(connect)
        .await
        .map_err(|error| ProxyError::Proxy(format!("upstream request failed: {error}")))?
        .map_err(|error| ProxyError::Proxy(format!("upstream request failed: {error}")))?;

    let mut stream = BrowserStream::new(connection)?;
    stream.write_all(&request_head).await?;
    let response_head = read_response_head(&mut stream).await?;

    if response_head.status != SWITCHING_PROTOCOLS {
        // Browsers never show a page the body of a refused WebSocket, so it is not read.
        return Ok(WebSocketResponse::Refused(UpstreamResponse {
            status: response_head.status,
            headers: response_head.headers,
            body: Body::empty(),
        }));
    }
    Ok(WebSocketResponse::Accepted {
        headers: response_head.headers,
        connection: Box::new(stream),
    })
}

fn handshake_request_head(target: &UpstreamTarget, headers: &[HttpHeader]) -> Vec<u8> {
    let mut head = format!("GET {} HTTP/1.1\r\n", target.path_and_query()).into_bytes();
    append_header(&mut head, "Host", target.authority().as_bytes());
    for (name, value) in websocket_headers(headers) {
        append_header(
            &mut head,
            &wire_header_name(name.as_str()),
            value.as_bytes(),
        );
    }
    head.extend_from_slice(b"\r\n");
    head
}

fn append_header(head: &mut Vec<u8>, name: &str, value: &[u8]) {
    head.extend_from_slice(name.as_bytes());
    head.extend_from_slice(b": ");
    head.extend_from_slice(value);
    head.extend_from_slice(b"\r\n");
}

struct ResponseHead {
    status: u16,
    headers: Vec<HttpHeader>,
}

/// Leaves everything after the head in `stream`, because servers may send frames right away.
async fn read_response_head(stream: &mut BrowserStream) -> Result<ResponseHead, ProxyError> {
    let mut received = BytesMut::new();
    loop {
        if let Some((response_head, head_length)) = parse_response_head(&received)? {
            received.advance(head_length);
            let is_interim_response = (100..200).contains(&response_head.status)
                && response_head.status != SWITCHING_PROTOCOLS;
            if is_interim_response {
                continue;
            }
            stream.unread_bytes = received;
            return Ok(response_head);
        }

        if received.len() > MAX_RESPONSE_HEAD_BYTES {
            return Err(ProxyError::Proxy(
                "upstream WebSocket response headers are too large".to_owned(),
            ));
        }
        if stream.read_buf(&mut received).await? == 0 {
            return Err(ProxyError::Proxy(
                "upstream closed the connection during the WebSocket handshake".to_owned(),
            ));
        }
    }
}

fn parse_response_head(received: &[u8]) -> Result<Option<(ResponseHead, usize)>, ProxyError> {
    let mut header_slots = [httparse::EMPTY_HEADER; MAX_RESPONSE_HEADERS];
    let mut response = httparse::Response::new(&mut header_slots);
    let parse_status = response.parse(received).map_err(|error| {
        ProxyError::Proxy(format!("invalid upstream WebSocket response: {error}"))
    })?;

    let (httparse::Status::Complete(head_length), Some(status)) = (parse_status, response.code)
    else {
        return Ok(None);
    };
    let headers = response
        .headers
        .iter()
        .map(|header| HttpHeader {
            name: header.name.to_owned(),
            value: String::from_utf8_lossy(header.value).into_owned(),
        })
        .collect();
    Ok(Some((ResponseHead { status, headers }, head_length)))
}

/// `easy` is declared first so it is dropped first: curl points into the fields after it.
struct BrowserConnection {
    easy: CurlEasy,
    socket: RawFd,
    _resolve_list: CurlList,
    _error_buffer: SharedWithCurl<ErrorBuffer>,
}

impl BrowserConnection {
    fn connect(
        profile: ImpersonationProfile,
        url: &std::ffi::CStr,
        resolve_list: CurlList,
        verifies_certificates: bool,
    ) -> Result<Self, String> {
        let easy = CurlEasy::new()?;
        let mut error_buffer = SharedWithCurl::new([0; sys::CURL_ERROR_SIZE]);

        // The `wss` scheme makes the profile use the browser's WebSocket variant of its handshake.
        configure_connection(
            &easy,
            ConnectionOptions {
                profile,
                url,
                protocol: c"wss",
                http_version: sys::CURL_HTTP_VERSION_1_1,
                resolve_list: &resolve_list,
                error_buffer: &error_buffer,
                verifies_certificates,
            },
        )?;
        easy.set_long(sys::CURLOPT_CONNECT_ONLY, 1)?;
        easy.perform()
            .map_err(|code| describe_error(code, error_buffer.get_mut()))?;

        Ok(Self {
            socket: easy.active_socket()?,
            easy,
            _resolve_list: resolve_list,
            _error_buffer: error_buffer,
        })
    }
}

impl AsRawFd for BrowserConnection {
    fn as_raw_fd(&self) -> RawFd {
        self.socket
    }
}

struct BrowserStream {
    connection: AsyncFd<BrowserConnection>,
    unread_bytes: BytesMut,
}

impl BrowserStream {
    fn new(connection: BrowserConnection) -> io::Result<Self> {
        // SAFETY: curl closes the socket only when `easy` is dropped, and `AsyncFd` owns `easy`.
        let connection = unsafe { AsyncFd::register(connection) }?;
        Ok(Self {
            connection,
            unread_bytes: BytesMut::new(),
        })
    }
}

impl AsyncRead for BrowserStream {
    fn poll_read(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let stream = self.get_mut();
        if !stream.unread_bytes.is_empty() {
            let length = stream.unread_bytes.len().min(buffer.remaining());
            buffer.put_slice(&stream.unread_bytes.split_to(length));
            return Poll::Ready(Ok(()));
        }

        loop {
            let mut ready_guard = ready!(stream.connection.poll_read_ready(context))?;
            match ready_guard
                .get_inner()
                .easy
                .receive(buffer.initialize_unfilled())
            {
                Ok(length) => {
                    buffer.advance(length);
                    return Poll::Ready(Ok(()));
                }
                // Only now is curl's own buffer empty too, so waiting for the socket is safe.
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    ready_guard.clear_ready()
                }
                Err(error) => return Poll::Ready(Err(error)),
            }
        }
    }
}

impl AsyncWrite for BrowserStream {
    fn poll_write(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        loop {
            let mut ready_guard = ready!(self.connection.poll_write_ready(context))?;
            match ready_guard.get_inner().easy.send(bytes) {
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    ready_guard.clear_ready()
                }
                result => return Poll::Ready(result),
            }
        }
    }

    fn poll_flush(self: Pin<&mut Self>, _context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(finish_sending(self.connection.get_ref().socket))
    }
}
