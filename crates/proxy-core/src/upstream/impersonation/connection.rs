use std::ffi::{c_long, CStr};
use std::sync::OnceLock;

use curl_impersonate_sys as sys;

use crate::types::ImpersonationProfile;

use super::curl::{CurlEasy, CurlList, ErrorBuffer, SharedWithCurl};
use super::profiles::curl_target;

const CONNECT_TIMEOUT_SECONDS: c_long = 30;

pub(super) struct ConnectionOptions<'a> {
    pub(super) profile: ImpersonationProfile,
    pub(super) url: &'a CStr,
    pub(super) protocol: &'static CStr,
    pub(super) http_version: c_long,
    pub(super) resolve_list: &'a CurlList,
    pub(super) error_buffer: &'a SharedWithCurl<ErrorBuffer>,
    pub(super) verifies_certificates: bool,
}

/// The lists and buffers in `options` must outlive `easy`.
pub(super) fn configure_connection(
    easy: &CurlEasy,
    options: ConnectionOptions<'_>,
) -> Result<(), String> {
    // The profile sets dozens of options, so everything Mandar needs its own way comes after it.
    easy.impersonate_without_headers(curl_target(options.profile))?;
    easy.set_long(sys::CURLOPT_HTTP_VERSION, options.http_version)?;

    easy.set_string(sys::CURLOPT_URL, options.url)?;
    easy.set_string(sys::CURLOPT_PROTOCOLS_STR, options.protocol)?;
    easy.set_long(sys::CURLOPT_CONNECTTIMEOUT, CONNECT_TIMEOUT_SECONDS)?;
    easy.set_long(sys::CURLOPT_NOSIGNAL, 1)?;
    // An empty string also ignores `https_proxy`, which could point back at Mandar.
    easy.set_string(sys::CURLOPT_PROXY, c"")?;
    easy.set_list(sys::CURLOPT_RESOLVE, options.resolve_list)?;
    easy.set_error_buffer(options.error_buffer)?;

    if options.verifies_certificates {
        easy.set_long(sys::CURLOPT_SSL_VERIFYPEER, 1)?;
        easy.set_long(sys::CURLOPT_SSL_VERIFYHOST, 2)?;
        easy.set_root_certificates(root_certificates_pem())
    } else {
        easy.set_long(sys::CURLOPT_SSL_VERIFYPEER, 0)?;
        easy.set_long(sys::CURLOPT_SSL_VERIFYHOST, 0)
    }
}

fn root_certificates_pem() -> &'static [u8] {
    static ROOT_CERTIFICATES_PEM: OnceLock<String> = OnceLock::new();
    let pem_text = ROOT_CERTIFICATES_PEM.get_or_init(|| {
        let certificates: Vec<pem::Pem> = webpki_root_certs::TLS_SERVER_ROOT_CERTS
            .iter()
            .map(|certificate| pem::Pem::new("CERTIFICATE", certificate.as_ref()))
            .collect();
        pem::encode_many(&certificates)
    });
    pem_text.as_bytes()
}
