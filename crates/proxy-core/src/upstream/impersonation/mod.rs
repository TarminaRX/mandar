mod connection;
mod curl;
mod profiles;
mod request;
#[cfg(test)]
mod tests;
mod websocket;
mod worker;

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use bytes::Bytes;
use futures_util::stream;
use hudsucker::Body;
use tokio::sync::{mpsc, oneshot};

use crate::error::ProxyError;
use crate::types::{HttpHeader, ImpersonatedBrowser, ImpersonationProfile, ProxyConfig};

use super::{UpstreamRequest, UpstreamResponse, WebSocketResponse};
use curl::CurlMulti;
pub(super) use profiles::profile_catalog;
use profiles::profile_for_user_agent;
use request::CurlRequest;

const QUEUED_TRANSFER_CAPACITY: usize = 512;
// curl hands over at most 16 KiB at a time, so this holds back about 1 MiB per response.
const RESPONSE_CHUNK_CAPACITY: usize = 64;

/// Sends HTTPS requests through curl-impersonate, which shakes hands the way a chosen browser does.
#[derive(Clone)]
pub(super) struct Impersonator {
    browser: ImpersonatedBrowser,
    verifies_certificates: bool,
    worker: Arc<WorkerHandle>,
}

struct WorkerHandle {
    transfer_sender: Option<mpsc::Sender<Transfer>>,
    multi: Arc<CurlMulti>,
}

// The worker thread exits once it wakes up to a closed queue and has no transfers left.
impl Drop for WorkerHandle {
    fn drop(&mut self) {
        self.transfer_sender = None;
        self.multi.wake();
    }
}

struct Transfer {
    request: CurlRequest,
    profile: ImpersonationProfile,
    response: ResponseWriter,
}

struct ResponseWriter {
    head_sender: Option<oneshot::Sender<Result<ResponseHead, String>>>,
    chunk_sender: mpsc::Sender<Bytes>,
    progress: Arc<TransferProgress>,
}

struct ResponseHead {
    status: u16,
    headers: Vec<HttpHeader>,
}

#[derive(Default)]
struct TransferProgress {
    paused: AtomicBool,
    failure: OnceLock<String>,
}

impl Impersonator {
    pub(super) fn from_config(config: &ProxyConfig) -> Result<Option<Self>, ProxyError> {
        if !config.impersonation.enabled {
            return Ok(None);
        }

        let multi = CurlMulti::new().map_err(|error| {
            ProxyError::Proxy(format!("failed to start browser impersonation: {error}"))
        })?;
        let multi = Arc::new(multi);
        let verifies_certificates = !config.allow_insecure_upstream_tls;
        let (transfer_sender, transfer_receiver) = mpsc::channel(QUEUED_TRANSFER_CAPACITY);
        worker::spawn(multi.clone(), transfer_receiver, verifies_certificates)?;

        Ok(Some(Self {
            browser: config.impersonation.browser,
            verifies_certificates,
            worker: Arc::new(WorkerHandle {
                transfer_sender: Some(transfer_sender),
                multi,
            }),
        }))
    }

    /// Plain HTTP has no handshake to imitate, so only HTTPS requests get a profile.
    pub(super) fn profile_for(&self, request: &UpstreamRequest) -> Option<ImpersonationProfile> {
        let (scheme, _) = request.url.split_once("://")?;
        if !scheme.eq_ignore_ascii_case("https") {
            return None;
        }

        match self.browser {
            ImpersonatedBrowser::Profile { profile } => Some(profile),
            ImpersonatedBrowser::MatchClient => {
                let user_agent = request
                    .headers
                    .iter()
                    .find(|header| header.name.eq_ignore_ascii_case("user-agent"))?;
                profile_for_user_agent(&user_agent.value)
            }
        }
    }

    pub(super) async fn send(
        &self,
        request: UpstreamRequest,
        profile: ImpersonationProfile,
    ) -> Result<UpstreamResponse, ProxyError> {
        let request = CurlRequest::prepare(request).await?;
        let (head_sender, head_receiver) = oneshot::channel();
        let (chunk_sender, chunk_receiver) = mpsc::channel(RESPONSE_CHUNK_CAPACITY);
        let progress = Arc::new(TransferProgress::default());

        // Held from here on so that dropping this future also cancels the transfer.
        let body_reader = ResponseBodyReader {
            chunk_receiver,
            progress: progress.clone(),
            multi: self.worker.multi.clone(),
        };
        let transfer = Transfer {
            request,
            profile,
            response: ResponseWriter {
                head_sender: Some(head_sender),
                chunk_sender,
                progress,
            },
        };

        let Some(transfer_sender) = &self.worker.transfer_sender else {
            return Err(worker_stopped_error());
        };
        if transfer_sender.send(transfer).await.is_err() {
            return Err(worker_stopped_error());
        }
        self.worker.multi.wake();

        let head = head_receiver
            .await
            .map_err(|_| worker_stopped_error())?
            .map_err(|error| ProxyError::Proxy(format!("upstream request failed: {error}")))?;

        Ok(UpstreamResponse {
            status: head.status,
            headers: head.headers,
            body: body_reader.into_body(),
        })
    }
}

impl Impersonator {
    pub(super) async fn open_websocket(
        &self,
        handshake: UpstreamRequest,
        profile: ImpersonationProfile,
    ) -> Result<WebSocketResponse, ProxyError> {
        websocket::open(handshake, profile, self.verifies_certificates).await
    }
}

fn worker_stopped_error() -> ProxyError {
    ProxyError::Proxy("upstream request failed: impersonation worker stopped".to_owned())
}

struct ResponseBodyReader {
    chunk_receiver: mpsc::Receiver<Bytes>,
    progress: Arc<TransferProgress>,
    multi: Arc<CurlMulti>,
}

impl ResponseBodyReader {
    fn into_body(self) -> Body {
        Body::from_stream(stream::try_unfold(self, |mut reader| async move {
            let next_chunk = reader.next_chunk().await?;
            Ok::<_, io::Error>(next_chunk.map(|chunk| (chunk, reader)))
        }))
    }

    async fn next_chunk(&mut self) -> io::Result<Option<Bytes>> {
        if let Some(chunk) = self.chunk_receiver.recv().await {
            if self.progress.paused.load(Ordering::SeqCst) {
                self.multi.wake();
            }
            return Ok(Some(chunk));
        }

        match self.progress.failure.get() {
            Some(message) => Err(io::Error::other(message.clone())),
            None => Ok(None),
        }
    }
}

impl Drop for ResponseBodyReader {
    fn drop(&mut self) {
        self.chunk_receiver.close();
        self.multi.wake();
    }
}
