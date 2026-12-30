//! Turns one direction of a WebSocket's raw bytes back into messages.

use std::io::Cursor;

use flate2::{Decompress, FlushDecompress, Status};
use thiserror::Error;
use tungstenite::protocol::frame::coding::{Control, Data, OpCode};
use tungstenite::protocol::frame::FrameHeader;

use crate::types::WebSocketMessageKind;

const MAX_CONTROL_PAYLOAD_BYTES: u64 = 125;
const INFLATE_BUFFER_BYTES: usize = 16 * 1024;
// Senders strip these bytes from every compressed message (RFC 7692, section 7.2.1).
const DEFLATE_MESSAGE_TAIL: [u8; 4] = [0x00, 0x00, 0xff, 0xff];

#[derive(Debug, Error)]
pub(super) enum WebSocketDecodeError {
    #[error("invalid frame header: {0}")]
    InvalidHeader(#[from] tungstenite::Error),
    #[error("unsupported extension")]
    UnsupportedExtension,
    #[error("frames arrived out of order")]
    UnexpectedFrame,
    #[error("control frame is too large")]
    OversizedControlFrame,
    #[error("invalid compressed data: {0}")]
    InvalidCompression(#[from] flate2::DecompressError),
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct DecodedMessage {
    pub(super) kind: WebSocketMessageKind,
    pub(super) payload: Vec<u8>,
    pub(super) size_bytes: usize,
}

struct CurrentFrame {
    opcode: OpCode,
    is_final: bool,
    mask: Option<[u8; 4]>,
    received_bytes: usize,
    remaining_bytes: u64,
}

impl CurrentFrame {
    fn unmask(&self, bytes: &[u8]) -> Vec<u8> {
        let Some(mask) = self.mask else {
            return bytes.to_vec();
        };
        let mask_offset = self.received_bytes % mask.len();
        bytes
            .iter()
            .zip(mask.iter().cycle().skip(mask_offset))
            .map(|(byte, mask_byte)| byte ^ mask_byte)
            .collect()
    }
}

struct PartialMessage {
    kind: WebSocketMessageKind,
    is_compressed: bool,
    payload: Vec<u8>,
    size_bytes: usize,
}

impl PartialMessage {
    fn append(&mut self, bytes: &[u8], max_payload_bytes: usize) {
        self.size_bytes = self.size_bytes.saturating_add(bytes.len());
        let free_bytes = max_payload_bytes.saturating_sub(self.payload.len());
        self.payload
            .extend_from_slice(&bytes[..bytes.len().min(free_bytes)]);
    }
}

pub(super) struct MessageDecoder {
    max_payload_bytes: usize,
    inflater: Option<MessageInflater>,
    header_bytes: Vec<u8>,
    current_frame: Option<CurrentFrame>,
    control_payload: Vec<u8>,
    partial_message: Option<PartialMessage>,
    has_failed: bool,
}

impl MessageDecoder {
    pub(super) fn new(is_compressed: bool, max_payload_bytes: usize) -> Self {
        Self {
            max_payload_bytes,
            inflater: is_compressed.then(MessageInflater::new),
            header_bytes: Vec::new(),
            current_frame: None,
            control_payload: Vec::new(),
            partial_message: None,
            has_failed: false,
        }
    }

    /// Frame boundaries are lost after an error, so later calls ignore their input.
    pub(super) fn decode(
        &mut self,
        bytes: &[u8],
        messages: &mut Vec<DecodedMessage>,
    ) -> Result<(), WebSocketDecodeError> {
        if self.has_failed {
            return Ok(());
        }
        let result = self.decode_frames(bytes, messages);
        self.has_failed = result.is_err();
        result
    }

    fn decode_frames(
        &mut self,
        mut bytes: &[u8],
        messages: &mut Vec<DecodedMessage>,
    ) -> Result<(), WebSocketDecodeError> {
        loop {
            let mut frame = match self.current_frame.take() {
                Some(frame) => frame,
                None => match self.read_frame_header(&mut bytes)? {
                    Some(frame) => frame,
                    None => return Ok(()),
                },
            };

            let remaining_bytes = usize::try_from(frame.remaining_bytes).unwrap_or(usize::MAX);
            let (frame_bytes, following_bytes) = bytes.split_at(bytes.len().min(remaining_bytes));
            bytes = following_bytes;
            self.append_payload(&frame, &frame.unmask(frame_bytes))?;
            frame.received_bytes += frame_bytes.len();
            frame.remaining_bytes -= frame_bytes.len() as u64;

            if frame.remaining_bytes > 0 {
                self.current_frame = Some(frame);
                return Ok(());
            }
            self.finish_frame(&frame, messages)?;
        }
    }

    fn read_frame_header(
        &mut self,
        bytes: &mut &[u8],
    ) -> Result<Option<CurrentFrame>, WebSocketDecodeError> {
        while let Some((next_byte, following_bytes)) = bytes.split_first() {
            self.header_bytes.push(*next_byte);
            *bytes = following_bytes;

            let parsed_header = FrameHeader::parse(&mut Cursor::new(&self.header_bytes))?;
            if let Some((header, payload_length)) = parsed_header {
                self.header_bytes.clear();
                return self.begin_frame(&header, payload_length).map(Some);
            }
        }
        Ok(None)
    }

    fn begin_frame(
        &mut self,
        header: &FrameHeader,
        payload_length: u64,
    ) -> Result<CurrentFrame, WebSocketDecodeError> {
        if header.rsv2 || header.rsv3 || (header.rsv1 && self.inflater.is_none()) {
            return Err(WebSocketDecodeError::UnsupportedExtension);
        }

        match header.opcode {
            OpCode::Data(Data::Text) => {
                self.begin_message(WebSocketMessageKind::Text, header.rsv1)?;
            }
            OpCode::Data(Data::Binary) => {
                self.begin_message(WebSocketMessageKind::Binary, header.rsv1)?;
            }
            OpCode::Data(Data::Continue) => {
                if self.partial_message.is_none() {
                    return Err(WebSocketDecodeError::UnexpectedFrame);
                }
            }
            OpCode::Control(Control::Close | Control::Ping | Control::Pong) => {
                if payload_length > MAX_CONTROL_PAYLOAD_BYTES {
                    return Err(WebSocketDecodeError::OversizedControlFrame);
                }
                self.control_payload.clear();
            }
            OpCode::Data(Data::Reserved(_)) | OpCode::Control(Control::Reserved(_)) => {
                return Err(WebSocketDecodeError::UnsupportedExtension);
            }
        }

        Ok(CurrentFrame {
            opcode: header.opcode,
            is_final: header.is_final,
            mask: header.mask,
            received_bytes: 0,
            remaining_bytes: payload_length,
        })
    }

    fn begin_message(
        &mut self,
        kind: WebSocketMessageKind,
        is_compressed: bool,
    ) -> Result<(), WebSocketDecodeError> {
        if self.partial_message.is_some() {
            return Err(WebSocketDecodeError::UnexpectedFrame);
        }
        self.partial_message = Some(PartialMessage {
            kind,
            is_compressed,
            payload: Vec::new(),
            size_bytes: 0,
        });
        Ok(())
    }

    fn append_payload(
        &mut self,
        frame: &CurrentFrame,
        payload: &[u8],
    ) -> Result<(), WebSocketDecodeError> {
        if matches!(frame.opcode, OpCode::Control(_)) {
            self.control_payload.extend_from_slice(payload);
            return Ok(());
        }

        let Some(message) = &mut self.partial_message else {
            return Err(WebSocketDecodeError::UnexpectedFrame);
        };
        match &mut self.inflater {
            Some(inflater) if message.is_compressed => {
                inflater.inflate(payload, message, self.max_payload_bytes)
            }
            _ => {
                message.append(payload, self.max_payload_bytes);
                Ok(())
            }
        }
    }

    fn finish_frame(
        &mut self,
        frame: &CurrentFrame,
        messages: &mut Vec<DecodedMessage>,
    ) -> Result<(), WebSocketDecodeError> {
        match frame.opcode {
            OpCode::Control(Control::Close) => {
                messages.push(DecodedMessage {
                    kind: WebSocketMessageKind::Close,
                    payload: describe_close_payload(&self.control_payload).into_bytes(),
                    size_bytes: self.control_payload.len(),
                });
            }
            // Pings and pongs only keep the connection alive.
            OpCode::Control(_) => {}
            OpCode::Data(_) => {
                if frame.is_final {
                    self.finish_message(messages)?;
                }
            }
        }
        Ok(())
    }

    fn finish_message(
        &mut self,
        messages: &mut Vec<DecodedMessage>,
    ) -> Result<(), WebSocketDecodeError> {
        let Some(mut message) = self.partial_message.take() else {
            return Err(WebSocketDecodeError::UnexpectedFrame);
        };
        if let Some(inflater) = &mut self.inflater {
            if message.is_compressed {
                inflater.inflate(&DEFLATE_MESSAGE_TAIL, &mut message, self.max_payload_bytes)?;
                inflater.finish_message();
            }
        }
        messages.push(DecodedMessage {
            kind: message.kind,
            payload: message.payload,
            size_bytes: message.size_bytes,
        });
        Ok(())
    }
}

fn describe_close_payload(payload: &[u8]) -> String {
    let Some((code_bytes, reason)) = payload.split_first_chunk::<2>() else {
        return "No close code".to_owned();
    };
    let code = u16::from_be_bytes(*code_bytes);
    if reason.is_empty() {
        return code.to_string();
    }
    format!("{code} {}", String::from_utf8_lossy(reason))
}

/// Keeps its history between messages. That also suits senders that start fresh for each message.
struct MessageInflater {
    decompressor: Decompress,
    output_buffer: Vec<u8>,
    reached_stream_end: bool,
}

impl MessageInflater {
    fn new() -> Self {
        Self {
            decompressor: Decompress::new(false),
            output_buffer: vec![0; INFLATE_BUFFER_BYTES],
            reached_stream_end: false,
        }
    }

    fn inflate(
        &mut self,
        mut input: &[u8],
        message: &mut PartialMessage,
        max_payload_bytes: usize,
    ) -> Result<(), WebSocketDecodeError> {
        while !self.reached_stream_end {
            let consumed_before = self.decompressor.total_in();
            let produced_before = self.decompressor.total_out();
            let status = self.decompressor.decompress(
                input,
                &mut self.output_buffer,
                FlushDecompress::Sync,
            )?;
            let consumed_bytes = (self.decompressor.total_in() - consumed_before) as usize;
            let produced_bytes = (self.decompressor.total_out() - produced_before) as usize;

            input = &input[consumed_bytes..];
            message.append(&self.output_buffer[..produced_bytes], max_payload_bytes);
            self.reached_stream_end = status == Status::StreamEnd;

            let output_has_room = produced_bytes < self.output_buffer.len();
            let made_no_progress = consumed_bytes == 0 && produced_bytes == 0;
            if made_no_progress || (input.is_empty() && output_has_room) {
                break;
            }
        }
        Ok(())
    }

    /// Some senders end the deflate stream with each message, and then the next one starts anew.
    fn finish_message(&mut self) {
        if self.reached_stream_end {
            self.decompressor.reset(false);
            self.reached_stream_end = false;
        }
    }
}
