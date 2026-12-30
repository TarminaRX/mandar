use std::time::Instant;

use bytes::Bytes;
use tokio::sync::mpsc;

use crate::error::ProxyError;
use crate::pipeline::{run_storage_blocking, Pipeline};
use crate::storage::{Storage, WebSocketFlowKey};
use crate::types::{CapturedWebSocketMessage, FlowSummary, HttpHeader, WebSocketSender};

use super::decoder::MessageDecoder;

const MAX_CHUNKS_PER_BATCH: usize = 64;

pub(super) struct TrafficChunk {
    pub(super) sender: WebSocketSender,
    pub(super) captured_at_ms: i64,
    pub(super) bytes: Bytes,
}

pub(crate) struct WebSocketRecorder {
    pipeline: Pipeline,
    flow_key: WebSocketFlowKey,
    started_instant: Instant,
    decoders: TrafficDecoders,
}

impl WebSocketRecorder {
    pub(crate) fn new(
        pipeline: Pipeline,
        flow: &FlowSummary,
        response_headers: &[HttpHeader],
        started_instant: Instant,
    ) -> Self {
        let max_payload_bytes = pipeline.read_config().max_body_capture_bytes;
        Self {
            pipeline,
            flow_key: WebSocketFlowKey::from(flow),
            started_instant,
            decoders: TrafficDecoders::new(
                accepts_compression(response_headers),
                max_payload_bytes,
            ),
        }
    }

    /// Runs until the tunnel ends, or until the user deletes the flow.
    pub(super) async fn record(self, mut traffic: mpsc::Receiver<TrafficChunk>) {
        let Self {
            pipeline,
            flow_key,
            started_instant,
            mut decoders,
        } = self;
        let mut chunks = Vec::with_capacity(MAX_CHUNKS_PER_BATCH);

        while traffic.recv_many(&mut chunks, MAX_CHUNKS_PER_BATCH).await > 0 {
            let batch = std::mem::take(&mut chunks);
            let stored_batch = run_storage_blocking(pipeline.storage(), move |storage| {
                let progress = decoders.store_batch(&storage, flow_key, batch)?;
                Ok((decoders, progress))
            })
            .await;

            let progress = match stored_batch {
                Ok((returned_decoders, progress)) => {
                    decoders = returned_decoders;
                    progress
                }
                Err(error) => {
                    tracing::warn!(error = %error, "failed to persist WebSocket messages");
                    return;
                }
            };
            match progress {
                BatchProgress::NothingToStore => {}
                BatchProgress::Stored(flow) => pipeline.publish_flow(*flow),
                BatchProgress::FlowDeleted => return,
            }
        }

        let total_ms = u64::try_from(started_instant.elapsed().as_millis()).unwrap_or(u64::MAX);
        let finished_flow = run_storage_blocking(pipeline.storage(), move |storage| {
            storage.finish_websocket_flow(flow_key, total_ms)
        })
        .await;
        match finished_flow {
            Ok(Some(flow)) => pipeline.publish_flow(flow),
            Ok(None) => {}
            Err(error) => tracing::warn!(error = %error, "failed to finish WebSocket flow"),
        }
    }
}

enum BatchProgress {
    NothingToStore,
    Stored(Box<FlowSummary>),
    FlowDeleted,
}

struct TrafficDecoders {
    client: MessageDecoder,
    server: MessageDecoder,
}

impl TrafficDecoders {
    fn new(is_compressed: bool, max_payload_bytes: usize) -> Self {
        Self {
            client: MessageDecoder::new(is_compressed, max_payload_bytes),
            server: MessageDecoder::new(is_compressed, max_payload_bytes),
        }
    }

    /// Stores after every chunk, so a burst of highly compressed messages never piles up in memory.
    fn store_batch(
        &mut self,
        storage: &Storage,
        flow_key: WebSocketFlowKey,
        batch: Vec<TrafficChunk>,
    ) -> Result<BatchProgress, ProxyError> {
        let mut progress = BatchProgress::NothingToStore;
        for chunk in batch {
            let decoder = match chunk.sender {
                WebSocketSender::Client => &mut self.client,
                WebSocketSender::Server => &mut self.server,
            };
            let mut decoded_messages = Vec::new();
            let decode_result = decoder.decode(&chunk.bytes, &mut decoded_messages);

            if !decoded_messages.is_empty() {
                let messages: Vec<CapturedWebSocketMessage> = decoded_messages
                    .into_iter()
                    .map(|message| CapturedWebSocketMessage {
                        sender: chunk.sender,
                        kind: message.kind,
                        captured_at_ms: chunk.captured_at_ms,
                        payload: message.payload,
                        size_bytes: message.size_bytes,
                    })
                    .collect();
                match storage.append_websocket_messages(flow_key, &messages)? {
                    Some(flow) => progress = BatchProgress::Stored(Box::new(flow)),
                    None => return Ok(BatchProgress::FlowDeleted),
                }
            }

            if let Err(error) = decode_result {
                let reason = format!("{} {error}", unreadable_sender_label(chunk.sender));
                match storage.set_websocket_flow_error(flow_key, &reason)? {
                    Some(flow) => progress = BatchProgress::Stored(Box::new(flow)),
                    None => return Ok(BatchProgress::FlowDeleted),
                }
            }
        }
        Ok(progress)
    }
}

fn unreadable_sender_label(sender: WebSocketSender) -> &'static str {
    match sender {
        WebSocketSender::Client => "Stopped reading sent messages:",
        WebSocketSender::Server => "Stopped reading received messages:",
    }
}

fn accepts_compression(response_headers: &[HttpHeader]) -> bool {
    response_headers.iter().any(|header| {
        header.name.eq_ignore_ascii_case("sec-websocket-extensions")
            && header
                .value
                .to_ascii_lowercase()
                .contains("permessage-deflate")
    })
}
