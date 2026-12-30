use std::io::{Read, Write};

use flate2::read::{DeflateDecoder, GzDecoder, ZlibDecoder};
use flate2::write::{GzEncoder, ZlibEncoder};
use flate2::Compression;

use crate::error::ProxyError;
use crate::types::HttpHeader;

const READ_CHUNK_BYTES: usize = 8 * 1024;
const BROTLI_BUFFER_BYTES: usize = 4096;
const BROTLI_QUALITY: u32 = 5;
const BROTLI_LGWIN: u32 = 22;
const ZSTD_COMPRESSION_LEVEL: i32 = 3;

enum BoundedReadError {
    Io(std::io::Error),
    LimitExceeded(usize),
}

impl From<BoundedReadError> for ProxyError {
    fn from(error: BoundedReadError) -> Self {
        match error {
            BoundedReadError::Io(io_error) => Self::Codec(io_error.to_string()),
            BoundedReadError::LimitExceeded(maximum_bytes) => Self::Codec(format!(
                "decoded body exceeds maximum allowed size of {maximum_bytes} bytes"
            )),
        }
    }
}

fn read_bounded<R: Read>(
    mut reader: R,
    max_output_bytes: usize,
) -> Result<Vec<u8>, BoundedReadError> {
    let mut output = Vec::new();
    let mut buffer = [0_u8; READ_CHUNK_BYTES];

    loop {
        let bytes_read = reader.read(&mut buffer).map_err(BoundedReadError::Io)?;
        if bytes_read == 0 {
            break;
        }

        let new_length = output.len().saturating_add(bytes_read);
        if new_length > max_output_bytes {
            return Err(BoundedReadError::LimitExceeded(max_output_bytes));
        }

        output.extend_from_slice(&buffer[..bytes_read]);
    }

    Ok(output)
}

fn parse_content_encodings(content_encoding: Option<&str>) -> Vec<String> {
    let Some(raw_list) = content_encoding else {
        return Vec::new();
    };

    raw_list
        .split(',')
        .map(|token| token.trim().to_ascii_lowercase())
        .filter(|token| !token.is_empty())
        .collect()
}

pub fn extract_content_encoding(headers: &[HttpHeader]) -> Option<&str> {
    let header = headers
        .iter()
        .find(|header| header.name.eq_ignore_ascii_case("content-encoding"))?;

    let trimmed = header.value.trim();
    if trimmed.is_empty() {
        return None;
    }

    Some(trimmed)
}

pub fn decode_body(
    content_encoding: Option<&str>,
    bytes: &[u8],
    max_output_bytes: usize,
) -> Result<Vec<u8>, ProxyError> {
    let codings = parse_content_encodings(content_encoding);
    if codings.is_empty() {
        if bytes.len() > max_output_bytes {
            return Err(ProxyError::Codec(format!(
                "decoded body exceeds maximum allowed size of {max_output_bytes} bytes"
            )));
        }

        return Ok(bytes.to_vec());
    }

    let mut current = bytes.to_vec();
    for coding in codings.iter().rev() {
        current = decode_single_coding(coding, &current, max_output_bytes)?;
    }

    if current.len() > max_output_bytes {
        return Err(ProxyError::Codec(format!(
            "decoded body exceeds maximum allowed size of {max_output_bytes} bytes"
        )));
    }

    Ok(current)
}

fn decode_single_coding(
    coding: &str,
    bytes: &[u8],
    max_output_bytes: usize,
) -> Result<Vec<u8>, ProxyError> {
    match coding {
        "identity" => {
            if bytes.len() > max_output_bytes {
                return Err(ProxyError::Codec(format!(
                    "decoded body exceeds maximum allowed size of {max_output_bytes} bytes"
                )));
            }

            Ok(bytes.to_vec())
        }
        "gzip" | "x-gzip" => {
            let decoder = GzDecoder::new(bytes);
            Ok(read_bounded(decoder, max_output_bytes)?)
        }
        "deflate" => {
            // Prefer RFC 1950 zlib framing and fall back to raw RFC 1951 deflate sent by some servers.
            match read_bounded(ZlibDecoder::new(bytes), max_output_bytes) {
                Ok(decoded) => Ok(decoded),
                Err(BoundedReadError::LimitExceeded(maximum_bytes)) => {
                    Err(BoundedReadError::LimitExceeded(maximum_bytes).into())
                }
                Err(BoundedReadError::Io(_)) => {
                    let decoder = DeflateDecoder::new(bytes);
                    Ok(read_bounded(decoder, max_output_bytes)?)
                }
            }
        }
        "br" => {
            let decoder = brotli::Decompressor::new(bytes, BROTLI_BUFFER_BYTES);
            Ok(read_bounded(decoder, max_output_bytes)?)
        }
        "zstd" => {
            let decoder = zstd::stream::read::Decoder::new(bytes).map_err(|error| {
                ProxyError::Codec(format!("failed to start zstd decoder: {error}"))
            })?;
            Ok(read_bounded(decoder, max_output_bytes)?)
        }
        other => Err(ProxyError::Codec(format!(
            "unsupported content encoding: {other}"
        ))),
    }
}

pub fn encode_body(content_encoding: Option<&str>, bytes: &[u8]) -> Result<Vec<u8>, ProxyError> {
    let codings = parse_content_encodings(content_encoding);
    let mut current = bytes.to_vec();

    for coding in &codings {
        current = encode_single_coding(coding, &current)?;
    }

    Ok(current)
}

fn encode_single_coding(coding: &str, bytes: &[u8]) -> Result<Vec<u8>, ProxyError> {
    match coding {
        "identity" => Ok(bytes.to_vec()),
        "gzip" | "x-gzip" => {
            let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
            encoder
                .write_all(bytes)
                .map_err(|error| ProxyError::Codec(error.to_string()))?;
            encoder
                .finish()
                .map_err(|error| ProxyError::Codec(error.to_string()))
        }
        "deflate" => {
            let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
            encoder
                .write_all(bytes)
                .map_err(|error| ProxyError::Codec(error.to_string()))?;
            encoder
                .finish()
                .map_err(|error| ProxyError::Codec(error.to_string()))
        }
        "br" => {
            let mut reader = brotli::CompressorReader::new(
                bytes,
                BROTLI_BUFFER_BYTES,
                BROTLI_QUALITY,
                BROTLI_LGWIN,
            );
            let mut output = Vec::new();
            reader
                .read_to_end(&mut output)
                .map_err(|error| ProxyError::Codec(error.to_string()))?;
            Ok(output)
        }
        "zstd" => zstd::stream::encode_all(bytes, ZSTD_COMPRESSION_LEVEL)
            .map_err(|error| ProxyError::Codec(format!("failed to encode zstd body: {error}"))),
        other => Err(ProxyError::Codec(format!(
            "unsupported content encoding: {other}"
        ))),
    }
}

pub fn update_content_length_and_encoding(
    headers: &mut Vec<HttpHeader>,
    body_len: usize,
    content_encoding: Option<&str>,
) {
    headers.retain(|header| {
        !header.name.eq_ignore_ascii_case("content-length")
            && !header.name.eq_ignore_ascii_case("transfer-encoding")
            && !header.name.eq_ignore_ascii_case("content-encoding")
    });

    if let Some(encoding) = content_encoding {
        let trimmed = encoding.trim();
        if !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("identity") {
            headers.push(HttpHeader {
                name: "Content-Encoding".to_owned(),
                value: trimmed.to_owned(),
            });
        }
    }

    headers.push(HttpHeader {
        name: "Content-Length".to_owned(),
        value: body_len.to_string(),
    });
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use flate2::write::{DeflateEncoder, GzEncoder};
    use flate2::Compression;

    use super::*;

    const SAMPLE_TEXT: &[u8] =
        br#"{"message":"hello brpsuite","items":[1,2,3],"nested":{"flag":true}}"#;

    #[test]
    fn gzip_round_trip() {
        let encoded = encode_body(Some("gzip"), SAMPLE_TEXT).expect("encode gzip");
        assert_ne!(encoded, SAMPLE_TEXT);

        let decoded = decode_body(Some("gzip"), &encoded, 1024 * 1024).expect("decode gzip");
        assert_eq!(decoded, SAMPLE_TEXT);
    }

    #[test]
    fn x_gzip_alias_decodes_gzip_body() {
        let encoded = encode_body(Some("gzip"), SAMPLE_TEXT).expect("encode gzip");
        let decoded = decode_body(Some("x-gzip"), &encoded, 1024 * 1024).expect("decode x-gzip");
        assert_eq!(decoded, SAMPLE_TEXT);
    }

    #[test]
    fn deflate_round_trip() {
        let encoded = encode_body(Some("deflate"), SAMPLE_TEXT).expect("encode deflate");
        let decoded = decode_body(Some("deflate"), &encoded, 1024 * 1024).expect("decode deflate");
        assert_eq!(decoded, SAMPLE_TEXT);
    }

    #[test]
    fn deflate_accepts_raw_rfc1951_stream() {
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
        encoder
            .write_all(SAMPLE_TEXT)
            .expect("write raw deflate input");
        let raw_encoded = encoder.finish().expect("finish raw deflate");

        let decoded =
            decode_body(Some("deflate"), &raw_encoded, 1024 * 1024).expect("decode raw deflate");
        assert_eq!(decoded, SAMPLE_TEXT);
    }

    #[test]
    fn brotli_round_trip() {
        let encoded = encode_body(Some("br"), SAMPLE_TEXT).expect("encode brotli");
        assert_ne!(encoded, SAMPLE_TEXT);

        let decoded = decode_body(Some("br"), &encoded, 1024 * 1024).expect("decode brotli");
        assert_eq!(decoded, SAMPLE_TEXT);
    }

    #[test]
    fn zstd_round_trip() {
        let encoded = encode_body(Some("zstd"), SAMPLE_TEXT).expect("encode zstd");
        assert_ne!(encoded, SAMPLE_TEXT);

        let decoded = decode_body(Some("zstd"), &encoded, 1024 * 1024).expect("decode zstd");
        assert_eq!(decoded, SAMPLE_TEXT);
    }

    #[test]
    fn identity_and_none_pass_through() {
        let identity = decode_body(Some("identity"), SAMPLE_TEXT, 1024).expect("decode identity");
        assert_eq!(identity, SAMPLE_TEXT);

        let missing = decode_body(None, SAMPLE_TEXT, 1024).expect("decode no encoding");
        assert_eq!(missing, SAMPLE_TEXT);

        let encoded_identity = encode_body(Some("identity"), SAMPLE_TEXT).expect("encode identity");
        assert_eq!(encoded_identity, SAMPLE_TEXT);

        let encoded_missing = encode_body(None, SAMPLE_TEXT).expect("encode no encoding");
        assert_eq!(encoded_missing, SAMPLE_TEXT);
    }

    #[test]
    fn chained_content_encoding_round_trip() {
        let encoded = encode_body(Some("gzip, br"), SAMPLE_TEXT).expect("encode chained");
        let decoded = decode_body(Some("gzip, br"), &encoded, 1024 * 1024).expect("decode chained");
        assert_eq!(decoded, SAMPLE_TEXT);
    }

    #[test]
    fn decode_enforces_max_output_bytes_for_all_codecs() {
        let large_payload = vec![b'a'; 64 * 1024];

        for encoding in ["gzip", "deflate", "br", "zstd"] {
            let encoded = encode_body(Some(encoding), &large_payload).expect("encode payload");
            let error = decode_body(Some(encoding), &encoded, 1024)
                .expect_err("oversized decode should fail");
            assert!(
                matches!(error, ProxyError::Codec(_)),
                "expected codec error for {encoding}"
            );
        }
    }

    #[test]
    fn decode_enforces_limit_exactly() {
        let payload = vec![b'b'; 512];
        let encoded = encode_body(Some("gzip"), &payload).expect("encode payload");

        let decoded =
            decode_body(Some("gzip"), &encoded, payload.len()).expect("exact limit allowed");
        assert_eq!(decoded, payload);

        let error =
            decode_body(Some("gzip"), &encoded, payload.len() - 1).expect_err("limit exceeded");
        assert!(matches!(error, ProxyError::Codec(_)));
    }

    #[test]
    fn identity_decode_enforces_limit() {
        let error = decode_body(Some("identity"), b"0123456789", 5).expect_err("oversized");
        assert!(matches!(error, ProxyError::Codec(_)));
    }

    #[test]
    fn unsupported_encoding_returns_error() {
        let decode_error =
            decode_body(Some("compress"), b"data", 1024).expect_err("unsupported decode");
        assert!(matches!(decode_error, ProxyError::Codec(_)));

        let encode_error = encode_body(Some("compress"), b"data").expect_err("unsupported encode");
        assert!(matches!(encode_error, ProxyError::Codec(_)));
    }

    #[test]
    fn gzip_encoder_output_is_compatible_with_standard_gzip() {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(b"plain").expect("write gzip");
        let standard_gzip = encoder.finish().expect("finish gzip");

        let decoded = decode_body(Some("gzip"), &standard_gzip, 1024).expect("decode gzip");
        assert_eq!(decoded, b"plain");
    }

    #[test]
    fn update_content_length_and_encoding_replaces_existing_headers() {
        let mut headers = vec![
            HttpHeader {
                name: "content-length".to_owned(),
                value: "5".to_owned(),
            },
            HttpHeader {
                name: "Transfer-Encoding".to_owned(),
                value: "chunked".to_owned(),
            },
            HttpHeader {
                name: "content-encoding".to_owned(),
                value: "gzip".to_owned(),
            },
            HttpHeader {
                name: "x-keep".to_owned(),
                value: "yes".to_owned(),
            },
        ];

        update_content_length_and_encoding(&mut headers, 12, Some("gzip"));

        let names: Vec<String> = headers
            .iter()
            .map(|header| header.name.to_ascii_lowercase())
            .collect();
        assert!(!names.contains(&"transfer-encoding".to_owned()));
        assert_eq!(
            names
                .iter()
                .filter(|name| name.as_str() == "content-length")
                .count(),
            1
        );
        assert_eq!(
            names
                .iter()
                .filter(|name| name.as_str() == "content-encoding")
                .count(),
            1
        );
        assert_eq!(
            headers
                .iter()
                .find(|header| header.name.eq_ignore_ascii_case("content-length"))
                .map(|header| header.value.as_str()),
            Some("12")
        );
        assert_eq!(
            headers
                .iter()
                .find(|header| header.name.eq_ignore_ascii_case("content-encoding"))
                .map(|header| header.value.as_str()),
            Some("gzip")
        );
        assert!(headers
            .iter()
            .any(|header| header.name == "x-keep" && header.value == "yes"));
    }

    #[test]
    fn update_content_length_removes_encoding_when_none() {
        let mut headers = vec![HttpHeader {
            name: "Content-Encoding".to_owned(),
            value: "br".to_owned(),
        }];

        update_content_length_and_encoding(&mut headers, 4, None);

        assert!(!headers
            .iter()
            .any(|header| header.name.eq_ignore_ascii_case("content-encoding")));
        assert_eq!(
            headers
                .iter()
                .find(|header| header.name.eq_ignore_ascii_case("content-length"))
                .map(|header| header.value.as_str()),
            Some("4")
        );
    }
}
