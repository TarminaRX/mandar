use std::io;

use bytes::Bytes;
use hyper::upgrade::OnUpgrade;
use hyper_util::rt::TokioIo;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::pipeline::current_time_ms;
use crate::types::WebSocketSender;
use crate::upstream::WebSocketConnection;

use super::recorder::{TrafficChunk, WebSocketRecorder};

const READ_BUFFER_BYTES: usize = 16 * 1024;
const TRAFFIC_QUEUE_CAPACITY: usize = 64;

/// Relays the raw bytes untouched. The recorder only ever sees a copy of them.
pub(crate) async fn run_websocket_tunnel(
    client_upgrade: OnUpgrade,
    upstream_connection: Box<dyn WebSocketConnection>,
    recorder: Option<WebSocketRecorder>,
    shutdown_token: CancellationToken,
) {
    let (traffic_sender, traffic_receiver) = mpsc::channel(TRAFFIC_QUEUE_CAPACITY);
    let traffic_copy = recorder.is_some().then_some(traffic_sender);

    let relay = async move {
        let tunnel = async move {
            let client_connection = client_upgrade.await.map_err(io::Error::other)?;
            let client_connection = TokioIo::new(client_connection);
            relay_both_ways(client_connection, upstream_connection, traffic_copy).await
        };
        tokio::select! {
            () = shutdown_token.cancelled() => {}
            result = tunnel => {
                if let Err(error) = result {
                    tracing::debug!(error = %error, "WebSocket tunnel ended early");
                }
            }
        }
    };

    match recorder {
        Some(recorder) => {
            tokio::join!(relay, recorder.record(traffic_receiver));
        }
        None => relay.await,
    }
}

pub(super) async fn relay_both_ways(
    client_connection: impl AsyncRead + AsyncWrite,
    upstream_connection: impl AsyncRead + AsyncWrite,
    traffic_copy: Option<mpsc::Sender<TrafficChunk>>,
) -> io::Result<()> {
    let (client_reader, client_writer) = tokio::io::split(client_connection);
    let (upstream_reader, upstream_writer) = tokio::io::split(upstream_connection);

    tokio::try_join!(
        relay_one_way(
            client_reader,
            upstream_writer,
            WebSocketSender::Client,
            traffic_copy.clone(),
        ),
        relay_one_way(
            upstream_reader,
            client_writer,
            WebSocketSender::Server,
            traffic_copy,
        ),
    )?;
    Ok(())
}

async fn relay_one_way(
    mut reader: impl AsyncRead + Unpin,
    mut writer: impl AsyncWrite + Unpin,
    sender: WebSocketSender,
    mut traffic_copy: Option<mpsc::Sender<TrafficChunk>>,
) -> io::Result<()> {
    let mut buffer = vec![0; READ_BUFFER_BYTES];
    loop {
        let length = reader.read(&mut buffer).await?;
        if length == 0 {
            return writer.shutdown().await;
        }
        let bytes = &buffer[..length];

        if let Some(queue) = &traffic_copy {
            let chunk = TrafficChunk {
                sender,
                captured_at_ms: current_time_ms(),
                bytes: Bytes::copy_from_slice(bytes),
            };
            let recorder_stopped = queue.send(chunk).await.is_err();
            if recorder_stopped {
                traffic_copy = None;
            }
        }

        writer.write_all(bytes).await?;
        writer.flush().await?;
    }
}
