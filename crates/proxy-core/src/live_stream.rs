//! Passes responses through while the server is still sending them, and saves a copy for History.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use http_body_util::{BodyExt, StreamBody};
use hudsucker::futures::stream;
use hudsucker::Body;
use hyper::body::{Bytes, Frame};
use tokio_util::sync::{CancellationToken, DropGuard};

use crate::error::ProxyError;
use crate::pipeline::{run_storage_blocking, Pipeline};
use crate::rules::extract_primary_mime_type;
use crate::types::{FlowDetail, FlowMessageSnapshot, FlowSummary, HttpHeader};

const SAVE_INTERVAL: Duration = Duration::from_secs(1);
// Every save stores the whole body again, so large ones wait longer to leave the database free.
const PAUSE_PER_SAVE_TIME: u32 = 20;

const LIVE_STREAM_MEDIA_TYPES: [&str; 4] = [
    "text/event-stream",
    "application/x-ndjson",
    "application/stream+json",
    "multipart/x-mixed-replace",
];

/// These responses may never end, so waiting for all of one could mean never answering.
pub(crate) fn is_live_stream(response_headers: &[HttpHeader]) -> bool {
    let Some(media_type) = extract_primary_mime_type(response_headers) else {
        return false;
    };
    LIVE_STREAM_MEDIA_TYPES
        .iter()
        .any(|live_type| media_type.eq_ignore_ascii_case(live_type))
}

#[derive(Default)]
struct CapturedStream {
    bytes: Vec<u8>,
    failure: Option<String>,
}

#[derive(Clone, Default)]
struct SharedCapture(Arc<Mutex<CapturedStream>>);

impl SharedCapture {
    fn lock(&self) -> MutexGuard<'_, CapturedStream> {
        match self.0.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }
}

struct StreamCapture {
    captured: SharedCapture,
    max_bytes: usize,
    // Dropped with the body, whether the server finished or the client hung up.
    _finished: DropGuard,
}

struct LiveStream {
    upstream: Body,
    shutdown_token: CancellationToken,
    capture: Option<StreamCapture>,
}

impl LiveStream {
    async fn next_frame(&mut self) -> Option<Result<Frame<Bytes>, hudsucker::Error>> {
        let frame = tokio::select! {
            () = self.shutdown_token.cancelled() => {
                return Some(Err(std::io::Error::other("the proxy was turned off").into()));
            }
            frame = self.upstream.frame() => frame?,
        };

        if let Some(capture) = &self.capture {
            let mut captured = capture.captured.lock();
            match &frame {
                Ok(frame) => {
                    if let Some(chunk) = frame.data_ref() {
                        let free_bytes = capture.max_bytes.saturating_sub(captured.bytes.len());
                        let kept_length = chunk.len().min(free_bytes);
                        captured.bytes.extend_from_slice(&chunk[..kept_length]);
                    }
                }
                Err(error) => {
                    captured.failure =
                        Some(format!("failed to read upstream response body: {error}"));
                }
            }
        }
        Some(frame)
    }

    fn into_body(self) -> Body {
        let frames = stream::unfold(Some(self), |live_stream| async move {
            let mut live_stream = live_stream?;
            let frame = live_stream.next_frame().await?;
            let remaining_stream = frame.is_ok().then_some(live_stream);
            Some((frame, remaining_stream))
        });
        Body::from(StreamBody::new(frames))
    }
}

/// Streams end with the proxy, because they would otherwise keep flowing after it is turned off.
pub(crate) fn pass_through(upstream: Body, shutdown_token: CancellationToken) -> Body {
    LiveStream {
        upstream,
        shutdown_token,
        capture: None,
    }
    .into_body()
}

pub(crate) fn pass_through_and_record(
    upstream: Body,
    shutdown_token: CancellationToken,
    pipeline: Pipeline,
    flow: FlowDetail,
    started_instant: Instant,
) -> (Body, LiveStreamRecorder) {
    let captured = SharedCapture::default();
    let finished = CancellationToken::new();
    let body = LiveStream {
        upstream,
        shutdown_token: shutdown_token.clone(),
        capture: Some(StreamCapture {
            captured: captured.clone(),
            max_bytes: pipeline.read_config().max_body_capture_bytes,
            _finished: finished.clone().drop_guard(),
        }),
    }
    .into_body();
    let recorder = LiveStreamRecorder {
        pipeline,
        flow,
        started_instant,
        captured,
        finished,
        shutdown_token,
    };
    (body, recorder)
}

pub(crate) struct LiveStreamRecorder {
    pipeline: Pipeline,
    flow: FlowDetail,
    started_instant: Instant,
    captured: SharedCapture,
    finished: CancellationToken,
    shutdown_token: CancellationToken,
}

impl LiveStreamRecorder {
    /// Runs until the stream ends, or until the user deletes the flow.
    pub(crate) async fn record(self) {
        let mut saved_length = 0;
        let mut pause = SAVE_INTERVAL;
        loop {
            let has_ended = tokio::select! {
                () = self.finished.cancelled() => true,
                () = self.shutdown_token.cancelled() => true,
                () = tokio::time::sleep(pause) => false,
            };

            let captured_length = self.captured.lock().bytes.len();
            if !has_ended && captured_length == saved_length {
                continue;
            }

            let save_started = Instant::now();
            match self.save(has_ended).await {
                Ok(Some(summary)) => self.pipeline.publish_flow(summary),
                Ok(None) => return,
                Err(error) => {
                    tracing::warn!(error = %error, "failed to persist live response");
                }
            }
            if has_ended {
                return;
            }
            saved_length = captured_length;
            pause = SAVE_INTERVAL.max(save_started.elapsed() * PAUSE_PER_SAVE_TIME);
        }
    }

    async fn save(&self, has_ended: bool) -> Result<Option<FlowSummary>, ProxyError> {
        let (body, failure) = {
            let captured = self.captured.lock();
            (captured.bytes.clone(), captured.failure.clone())
        };
        let mut flow = self.flow.clone();
        flow.summary.response_bytes = body.len();
        flow.summary.error = failure;
        if has_ended {
            let total_ms = self.started_instant.elapsed().as_millis();
            flow.summary.total_ms = Some(u64::try_from(total_ms).unwrap_or(u64::MAX));
        }

        run_storage_blocking(self.pipeline.storage(), move |storage| {
            let with_body = |snapshot: FlowMessageSnapshot| {
                FlowMessageSnapshot::from_parts(snapshot.headers, &body)
            };
            flow.response_original = flow.response_original.map(with_body);
            flow.response_modified = flow.response_modified.map(with_body);
            let is_stored = storage.update_flow_if_present(&flow)?;
            Ok(is_stored.then_some(flow.summary))
        })
        .await
    }
}
