use std::io::Cursor;

use flate2::{Compress, Compression, FlushCompress};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::mpsc;
use tungstenite::protocol::frame::coding::{Control, Data, OpCode};
use tungstenite::protocol::frame::{Frame, FrameHeader};

use crate::types::{WebSocketMessageKind, WebSocketSender};

use super::decoder::{DecodedMessage, MessageDecoder, WebSocketDecodeError};
use super::tunnel::relay_both_ways;

const PAYLOAD_LIMIT: usize = 1024 * 1024;
const MASK: [u8; 4] = [0x12, 0x34, 0x56, 0x78];

fn frame(opcode: OpCode, payload: &[u8], is_final: bool, is_compressed: bool) -> Vec<u8> {
    let header = FrameHeader {
        is_final,
        rsv1: is_compressed,
        opcode,
        mask: Some(MASK),
        ..FrameHeader::default()
    };
    let mut bytes = Vec::new();
    Frame::from_payload(header, payload.to_vec().into())
        .format(&mut bytes)
        .expect("format frame");
    bytes
}

fn text_frame(payload: &str) -> Vec<u8> {
    frame(OpCode::Data(Data::Text), payload.as_bytes(), true, false)
}

fn compress_message(compressor: &mut Compress, payload: &[u8]) -> Vec<u8> {
    let mut compressed = Vec::with_capacity(payload.len() + 256);
    compressor
        .compress_vec(payload, &mut compressed, FlushCompress::Sync)
        .expect("compress message");
    assert!(compressed.ends_with(&[0x00, 0x00, 0xff, 0xff]));
    compressed.truncate(compressed.len() - 4);
    compressed
}

fn decode_in_chunks(
    decoder: &mut MessageDecoder,
    bytes: &[u8],
    chunk_length: usize,
) -> Vec<DecodedMessage> {
    let mut messages = Vec::new();
    for chunk in bytes.chunks(chunk_length) {
        decoder
            .decode(chunk, &mut messages)
            .expect("decode WebSocket bytes");
    }
    messages
}

fn message(kind: WebSocketMessageKind, payload: &[u8]) -> DecodedMessage {
    DecodedMessage {
        kind,
        payload: payload.to_vec(),
        size_bytes: payload.len(),
    }
}

#[test]
fn messages_survive_any_chunking_fragmentation_and_interleaved_pings() {
    let large_payload = "large ".repeat(20_000);
    let traffic = [
        text_frame("hello"),
        text_frame(""),
        frame(OpCode::Data(Data::Binary), b"first ", false, false),
        frame(OpCode::Control(Control::Ping), b"still there?", true, false),
        frame(OpCode::Data(Data::Continue), b"second", true, false),
        text_frame(&large_payload),
        frame(OpCode::Control(Control::Close), b"\x03\xe8bye", true, false),
    ]
    .concat();
    let expected_messages = vec![
        message(WebSocketMessageKind::Text, b"hello"),
        message(WebSocketMessageKind::Text, b""),
        message(WebSocketMessageKind::Binary, b"first second"),
        message(WebSocketMessageKind::Text, large_payload.as_bytes()),
        DecodedMessage {
            kind: WebSocketMessageKind::Close,
            payload: b"1000 bye".to_vec(),
            size_bytes: 5,
        },
    ];

    for chunk_length in [1, 2, 3, 7, 1000, traffic.len()] {
        let mut decoder = MessageDecoder::new(false, PAYLOAD_LIMIT);
        assert_eq!(
            decode_in_chunks(&mut decoder, &traffic, chunk_length),
            expected_messages,
            "chunk length {chunk_length}"
        );
    }
}

#[test]
fn compressed_messages_reuse_earlier_history_even_past_the_capture_limit() {
    let first_payload = "a sentence worth repeating ".repeat(3000);
    let mut compressor = Compress::new(Compression::default(), false);
    let first_compressed = compress_message(&mut compressor, first_payload.as_bytes());
    let second_compressed = compress_message(&mut compressor, &first_payload.as_bytes()[..200]);
    assert!(second_compressed.len() < 20, "second message uses history");

    let (first_half, second_half) = first_compressed.split_at(first_compressed.len() / 2);
    let traffic = [
        frame(OpCode::Data(Data::Text), first_half, false, true),
        frame(OpCode::Data(Data::Continue), second_half, true, false),
        frame(OpCode::Data(Data::Text), &second_compressed, true, true),
        text_frame("sent uncompressed"),
    ]
    .concat();

    let capture_limit = 300;
    for chunk_length in [1, 64, traffic.len()] {
        let mut decoder = MessageDecoder::new(true, capture_limit);
        let messages = decode_in_chunks(&mut decoder, &traffic, chunk_length);
        assert_eq!(messages.len(), 3);
        assert_eq!(
            messages[0].payload,
            first_payload.as_bytes()[..capture_limit]
        );
        assert_eq!(messages[0].size_bytes, first_payload.len());
        assert_eq!(messages[1].payload, first_payload.as_bytes()[..200]);
        assert_eq!(messages[2].payload, b"sent uncompressed");
    }
}

#[test]
fn a_deflate_stream_may_end_with_each_message() {
    let mut traffic = Vec::new();
    for payload in ["one", "two"] {
        let mut compressed = Vec::with_capacity(64);
        Compress::new(Compression::default(), false)
            .compress_vec(payload.as_bytes(), &mut compressed, FlushCompress::Finish)
            .expect("compress message");
        compressed.push(0);
        traffic.extend(frame(OpCode::Data(Data::Text), &compressed, true, true));
    }

    let mut decoder = MessageDecoder::new(true, PAYLOAD_LIMIT);
    assert_eq!(
        decode_in_chunks(&mut decoder, &traffic, 5),
        vec![
            message(WebSocketMessageKind::Text, b"one"),
            message(WebSocketMessageKind::Text, b"two"),
        ]
    );
}

#[test]
fn unreadable_traffic_is_reported_once_and_keeps_earlier_messages() {
    let compressed_without_agreement = frame(OpCode::Data(Data::Text), b"x", true, true);
    let stray_continuation = frame(OpCode::Data(Data::Continue), b"x", true, false);
    let huge_ping = frame(OpCode::Control(Control::Ping), &[0; 126], true, false);

    for broken_frame in [compressed_without_agreement, stray_continuation, huge_ping] {
        let mut decoder = MessageDecoder::new(false, PAYLOAD_LIMIT);
        let mut messages = Vec::new();
        let traffic = [text_frame("fine"), broken_frame, text_frame("lost")].concat();

        let error: Result<(), WebSocketDecodeError> = decoder.decode(&traffic, &mut messages);
        assert!(error.is_err());
        assert_eq!(messages, vec![message(WebSocketMessageKind::Text, b"fine")]);
        assert!(decoder
            .decode(&text_frame("ignored"), &mut messages)
            .is_ok());
        assert_eq!(messages.len(), 1);
    }
}

#[test]
fn a_huge_declared_length_allocates_nothing() {
    let header = FrameHeader {
        opcode: OpCode::Data(Data::Binary),
        ..FrameHeader::default()
    };
    let mut bytes = Cursor::new(Vec::new());
    header
        .format(u64::MAX >> 1, &mut bytes)
        .expect("format header");
    let mut decoder = MessageDecoder::new(false, PAYLOAD_LIMIT);
    let mut messages = Vec::new();
    decoder
        .decode(bytes.get_ref(), &mut messages)
        .expect("decode header");
    decoder
        .decode(&[1; 100], &mut messages)
        .expect("decode payload");
    assert!(messages.is_empty());
}

#[tokio::test]
async fn the_relay_keeps_working_after_the_recorder_stops() {
    let (mut client, client_side) = tokio::io::duplex(64);
    let (mut server, server_side) = tokio::io::duplex(64);
    let (traffic_sender, mut traffic) = mpsc::channel(4);
    let relay = tokio::spawn(relay_both_ways(
        client_side,
        server_side,
        Some(traffic_sender),
    ));

    let mut received = [0; 3];
    client.write_all(b"one").await.expect("send");
    server.read_exact(&mut received).await.expect("receive");
    assert_eq!(&received, b"one");
    let chunk = traffic.recv().await.expect("recorded chunk");
    assert_eq!(chunk.sender, WebSocketSender::Client);
    assert_eq!(&chunk.bytes[..], b"one");

    drop(traffic);
    client.write_all(b"two").await.expect("send");
    server.read_exact(&mut received).await.expect("receive");
    assert_eq!(&received, b"two");

    client.shutdown().await.expect("client stops sending");
    let mut rest = Vec::new();
    server.read_to_end(&mut rest).await.expect("server sees it");
    server
        .write_all(b"bye")
        .await
        .expect("server may still send");
    client.read_exact(&mut received).await.expect("receive");
    assert_eq!(&received, b"bye");
    drop(server);
    relay
        .await
        .expect("relay task")
        .expect("relay ends cleanly");
}
