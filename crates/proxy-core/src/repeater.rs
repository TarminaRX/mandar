use std::sync::{Mutex, MutexGuard};
use std::time::Instant;

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine;
use dashmap::DashMap;
use http::uri::Uri;
use http_body_util::BodyExt;
use hudsucker::Body;
use tokio_util::sync::CancellationToken;

use crate::error::ProxyError;
use crate::types::{
    FlowMessageSnapshot, HttpHeader, ImpersonationConfig, ProxyConfig, RepeaterBody,
    RepeaterRequest, RepeaterResponse, RepeaterSendId,
};
use crate::upstream::{
    build_upstream_https_connector, upstream_error_message, UpstreamRequest, UpstreamTransport,
};

/// Sends hand-written requests. Rules, intercept and History never see them, and the proxy may be off.
#[derive(Default)]
pub(crate) struct Repeater {
    active_sends: DashMap<RepeaterSendId, CancellationToken>,
    cached_transport: Mutex<Option<CachedTransport>>,
}

struct CachedTransport {
    settings: TransportSettings,
    transport: UpstreamTransport,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct TransportSettings {
    allow_insecure_upstream_tls: bool,
    impersonation: ImpersonationConfig,
}

struct ReceivedBody {
    bytes: Vec<u8>,
    is_truncated: bool,
}

impl Repeater {
    pub(crate) async fn send(
        &self,
        send_id: RepeaterSendId,
        request: RepeaterRequest,
        config: &ProxyConfig,
    ) -> Result<RepeaterResponse, ProxyError> {
        let upstream_request = build_upstream_request(request)?;
        let transport = self.transport_for(config)?;

        let cancellation = CancellationToken::new();
        self.active_sends
            .insert(send_id.clone(), cancellation.clone());
        let result = tokio::select! {
            () = cancellation.cancelled() => Err(ProxyError::RepeaterCancelled),
            result = exchange(&transport, upstream_request, config.max_body_capture_bytes) => result,
        };
        self.active_sends.remove(&send_id);

        result
    }

    pub(crate) fn cancel(&self, send_id: &RepeaterSendId) {
        if let Some(cancellation) = self.active_sends.get(send_id) {
            cancellation.cancel();
        }
    }

    fn transport_for(&self, config: &ProxyConfig) -> Result<UpstreamTransport, ProxyError> {
        let settings = TransportSettings {
            allow_insecure_upstream_tls: config.allow_insecure_upstream_tls,
            impersonation: config.impersonation,
        };

        let mut cached_transport = self.lock_cached_transport();
        if let Some(cached) = cached_transport.as_ref() {
            if cached.settings == settings {
                return Ok(cached.transport.clone());
            }
        }

        let connector = build_upstream_https_connector(config.allow_insecure_upstream_tls)?;
        let transport = UpstreamTransport::new(connector, config)?;
        *cached_transport = Some(CachedTransport {
            settings,
            transport: transport.clone(),
        });
        Ok(transport)
    }

    fn lock_cached_transport(&self) -> MutexGuard<'_, Option<CachedTransport>> {
        match self.cached_transport.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }
}

async fn exchange(
    transport: &UpstreamTransport,
    request: UpstreamRequest,
    max_body_bytes: usize,
) -> Result<RepeaterResponse, ProxyError> {
    let started_instant = Instant::now();
    let response = transport
        .send(request)
        .await
        .map_err(|error| ProxyError::RepeaterFailed(upstream_error_message(error)))?;
    let body = read_body(response.body, max_body_bytes).await?;
    let total_ms = u64::try_from(started_instant.elapsed().as_millis()).unwrap_or(u64::MAX);

    Ok(RepeaterResponse {
        status: response.status,
        message: FlowMessageSnapshot::from_parts(response.headers, &body.bytes),
        body_truncated: body.is_truncated,
        total_ms,
    })
}

async fn read_body(mut body: Body, max_body_bytes: usize) -> Result<ReceivedBody, ProxyError> {
    let mut bytes = Vec::new();
    while let Some(frame) = body.frame().await {
        let frame = frame.map_err(|error| {
            ProxyError::RepeaterFailed(format!("failed to read upstream response body: {error}"))
        })?;
        let Ok(chunk) = frame.into_data() else {
            continue;
        };

        let remaining_capacity = max_body_bytes - bytes.len();
        if chunk.len() > remaining_capacity {
            bytes.extend_from_slice(&chunk[..remaining_capacity]);
            return Ok(ReceivedBody {
                bytes,
                is_truncated: true,
            });
        }
        bytes.extend_from_slice(&chunk);
    }

    Ok(ReceivedBody {
        bytes,
        is_truncated: false,
    })
}

fn build_upstream_request(request: RepeaterRequest) -> Result<UpstreamRequest, ProxyError> {
    let body = match request.body {
        RepeaterBody::Text { text } => text.into_bytes(),
        RepeaterBody::Binary { base64 } => BASE64_STANDARD.decode(base64).map_err(|error| {
            ProxyError::Validation(format!("invalid base64 request body: {error}"))
        })?,
    };

    Ok(UpstreamRequest {
        host_override: find_host_override(&request.url, &request.headers),
        method: request.method,
        url: request.url,
        headers: request.headers,
        body,
    })
}

/// The `Host` to send when it differs from the one the URL implies.
pub(crate) fn find_host_override(url: &str, headers: &[HttpHeader]) -> Option<String> {
    let host_header = headers
        .iter()
        .find(|header| header.name.eq_ignore_ascii_case("host"))?;
    let uri: Uri = url.parse().ok()?;
    let authority = uri.authority()?;

    if authority.as_str().eq_ignore_ascii_case(&host_header.value) {
        return None;
    }
    Some(host_header.value.clone())
}
