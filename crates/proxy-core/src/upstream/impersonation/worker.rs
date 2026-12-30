use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_void};
use std::slice;
use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock};
use std::thread;

use bytes::Bytes;
use curl_impersonate_sys as sys;
use tokio::sync::mpsc;

use crate::error::ProxyError;
use crate::types::{HttpHeader, ImpersonationProfile};

use super::curl::{
    describe_error, CurlEasy, CurlList, CurlMulti, ErrorBuffer, FinishedTransfer, SharedWithCurl,
    TransferId,
};
use super::{curl_target, CurlRequest, ResponseHead, ResponseWriter, Transfer};

const WORKER_THREAD_NAME: &str = "mandar-impersonate";
// Only an upper bound: curl shortens it for its own timers and `CurlMulti::wake` ends it early.
const MAX_WAIT_MS: c_int = 60_000;
const CONNECT_TIMEOUT_SECONDS: i64 = 30;

pub(super) fn spawn(
    multi: Arc<CurlMulti>,
    transfer_receiver: mpsc::Receiver<Transfer>,
    verifies_certificates: bool,
) -> Result<(), ProxyError> {
    // Built inside the thread because curl handles must stay on the thread that uses them.
    let run_worker = move || {
        let worker = Worker {
            active_transfers: HashMap::new(),
            multi,
            transfer_receiver,
            verifies_certificates,
        };
        worker.run();
    };
    thread::Builder::new()
        .name(WORKER_THREAD_NAME.to_owned())
        .spawn(run_worker)?;
    Ok(())
}

struct Worker {
    active_transfers: HashMap<TransferId, ActiveTransfer>,
    multi: Arc<CurlMulti>,
    transfer_receiver: mpsc::Receiver<Transfer>,
    verifies_certificates: bool,
}

impl Worker {
    fn run(mut self) {
        loop {
            let queue_open = self.accept_queued_transfers();
            self.cancel_abandoned_transfers();
            if let Err(error) = self.multi.perform() {
                self.fail_all_transfers(&error);
            }
            self.resume_drained_transfers();
            self.complete_finished_transfers();

            if !queue_open && self.active_transfers.is_empty() {
                return;
            }
            if let Err(error) = self.multi.wait(MAX_WAIT_MS) {
                self.fail_all_transfers(&error);
            }
        }
    }

    fn accept_queued_transfers(&mut self) -> bool {
        loop {
            match self.transfer_receiver.try_recv() {
                Ok(transfer) => self.start_transfer(transfer),
                Err(mpsc::error::TryRecvError::Empty) => return true,
                Err(mpsc::error::TryRecvError::Disconnected) => return false,
            }
        }
    }

    fn start_transfer(&mut self, transfer: Transfer) {
        let mut active_transfer = match ActiveTransfer::allocate(transfer) {
            Ok(active_transfer) => active_transfer,
            Err((mut response, error)) => {
                response.fail(error);
                return;
            }
        };

        let started = active_transfer
            .configure(self.verifies_certificates)
            .and_then(|()| self.multi.add(&active_transfer.easy));
        if let Err(error) = started {
            active_transfer.response.get_mut().writer.fail(error);
            return;
        }
        self.active_transfers
            .insert(active_transfer.easy.id(), active_transfer);
    }

    fn cancel_abandoned_transfers(&mut self) {
        let multi = &self.multi;
        self.active_transfers.retain(|_, transfer| {
            let abandoned = transfer.response.get_mut().writer.chunk_sender.is_closed();
            if abandoned {
                multi.remove(&transfer.easy);
            }
            !abandoned
        });
    }

    fn resume_drained_transfers(&mut self) {
        for transfer in self.active_transfers.values_mut() {
            let writer = &transfer.response.get_mut().writer;
            let is_drained =
                writer.progress.paused.load(Ordering::SeqCst) && writer.chunk_sender.capacity() > 0;
            if !is_drained {
                continue;
            }

            writer.progress.paused.store(false, Ordering::SeqCst);
            if let Err(error) = transfer.easy.resume() {
                tracing::warn!(error = %error, "failed to resume impersonated transfer");
            }
        }
    }

    fn complete_finished_transfers(&mut self) {
        while let Some(FinishedTransfer { id, result }) = self.multi.next_finished() {
            let Some(mut transfer) = self.active_transfers.remove(&id) else {
                continue;
            };
            self.multi.remove(&transfer.easy);

            if let Err(code) = result {
                let message = describe_error(code, transfer.error_buffer.get_mut());
                transfer.response.get_mut().writer.fail(message);
            }
        }
    }

    fn fail_all_transfers(&mut self, error: &str) {
        for (_, mut transfer) in self.active_transfers.drain() {
            self.multi.remove(&transfer.easy);
            transfer.response.get_mut().writer.fail(error.to_owned());
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.fail_all_transfers("impersonation worker stopped");
    }
}

/// `easy` is declared first so it is dropped first: curl points into every field after it.
struct ActiveTransfer {
    easy: CurlEasy,
    request: CurlRequest,
    header_list: CurlList,
    resolve_list: CurlList,
    profile: ImpersonationProfile,
    response: SharedWithCurl<IncomingResponse>,
    error_buffer: SharedWithCurl<ErrorBuffer>,
}

impl ActiveTransfer {
    fn allocate(transfer: Transfer) -> Result<Self, (ResponseWriter, String)> {
        let Transfer {
            request,
            profile,
            response,
        } = transfer;

        let handles = CurlEasy::new().and_then(|easy| {
            let header_list = CurlList::from_lines(&request.header_lines)?;
            let resolve_list = CurlList::from_lines(request.resolved_host.as_slice())?;
            Ok((easy, header_list, resolve_list))
        });
        let (easy, header_list, resolve_list) = match handles {
            Ok(handles) => handles,
            Err(error) => return Err((response, error)),
        };

        Ok(Self {
            easy,
            request,
            header_list,
            resolve_list,
            profile,
            response: SharedWithCurl::new(IncomingResponse::new(response)),
            error_buffer: SharedWithCurl::new([0; sys::CURL_ERROR_SIZE]),
        })
    }

    fn configure(&self, verifies_certificates: bool) -> Result<(), String> {
        let easy = &self.easy;

        // The profile sets dozens of options, so everything Mandar needs its own way comes after it.
        easy.impersonate_without_headers(curl_target(self.profile))?;
        easy.set_long(sys::CURLOPT_HTTP_VERSION, sys::CURL_HTTP_VERSION_2TLS)?;

        easy.set_string(sys::CURLOPT_URL, &self.request.url)?;
        easy.set_string(sys::CURLOPT_PROTOCOLS_STR, c"https")?;
        easy.set_long(sys::CURLOPT_PATH_AS_IS, 1)?;
        easy.set_long(sys::CURLOPT_FOLLOWLOCATION, 0)?;
        easy.set_long(sys::CURLOPT_CONNECTTIMEOUT, CONNECT_TIMEOUT_SECONDS)?;
        easy.set_long(sys::CURLOPT_NOSIGNAL, 1)?;
        // An empty string also ignores `https_proxy`, which could point back at Mandar.
        easy.set_string(sys::CURLOPT_PROXY, c"")?;
        easy.set_list(sys::CURLOPT_RESOLVE, &self.resolve_list)?;

        easy.unset_string(sys::CURLOPT_ACCEPT_ENCODING)?;
        easy.set_long(sys::CURLOPT_HTTP_CONTENT_DECODING, 0)?;
        easy.set_list(sys::CURLOPT_HTTPHEADER, &self.header_list)?;
        easy.set_string(sys::CURLOPT_HTTPHEADER_ORDER, &self.request.header_order)?;

        if self.request.skips_response_body {
            easy.set_long(sys::CURLOPT_NOBODY, 1)?;
        }
        if self.request.sends_body {
            easy.set_request_body(&self.request.body)?;
        }
        easy.set_string(sys::CURLOPT_CUSTOMREQUEST, &self.request.method)?;

        if verifies_certificates {
            easy.set_long(sys::CURLOPT_SSL_VERIFYPEER, 1)?;
            easy.set_long(sys::CURLOPT_SSL_VERIFYHOST, 2)?;
            easy.set_root_certificates(root_certificates_pem())?;
        } else {
            easy.set_long(sys::CURLOPT_SSL_VERIFYPEER, 0)?;
            easy.set_long(sys::CURLOPT_SSL_VERIFYHOST, 0)?;
        }

        easy.set_error_buffer(&self.error_buffer)?;
        easy.set_callback(
            sys::CURLOPT_HEADERFUNCTION,
            receive_header_line,
            sys::CURLOPT_HEADERDATA,
            &self.response,
        )?;
        easy.set_callback(
            sys::CURLOPT_WRITEFUNCTION,
            receive_body_chunk,
            sys::CURLOPT_WRITEDATA,
            &self.response,
        )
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

impl ResponseWriter {
    fn fail(&mut self, error: String) {
        match self.head_sender.take() {
            Some(head_sender) => {
                // The caller may have given up already, and then nobody needs the error.
                let _ = head_sender.send(Err(error));
            }
            None => {
                let _ = self.progress.failure.set(error);
            }
        }
    }
}

struct IncomingResponse {
    writer: ResponseWriter,
    status: Option<u16>,
    headers: Vec<HttpHeader>,
}

impl IncomingResponse {
    fn new(writer: ResponseWriter) -> Self {
        Self {
            writer,
            status: None,
            headers: Vec::new(),
        }
    }

    fn receive_header_line(&mut self, line: &[u8]) {
        let trailers_only = self.writer.head_sender.is_none();
        if trailers_only {
            return;
        }

        let text = String::from_utf8_lossy(line);
        let text = text.trim_end_matches(['\r', '\n']);
        if text.is_empty() {
            self.finish_head();
            return;
        }
        if text.starts_with("HTTP/") {
            self.status = text
                .split_ascii_whitespace()
                .nth(1)
                .and_then(|status| status.parse().ok());
            self.headers.clear();
            return;
        }
        if let Some((name, value)) = text.split_once(':') {
            self.headers.push(HttpHeader {
                name: name.to_owned(),
                value: value.trim().to_owned(),
            });
        }
    }

    fn finish_head(&mut self) {
        let Some(status) = self.status else {
            return;
        };
        let is_interim_response = (100..200).contains(&status);
        if is_interim_response {
            return;
        }

        if let Some(head_sender) = self.writer.head_sender.take() {
            let headers = std::mem::take(&mut self.headers);
            // A caller that gave up is noticed through its closed chunk receiver.
            let _ = head_sender.send(Ok(ResponseHead { status, headers }));
        }
    }

    fn receive_body_chunk(&mut self, chunk: &[u8]) -> usize {
        match self
            .writer
            .chunk_sender
            .try_send(Bytes::copy_from_slice(chunk))
        {
            Ok(()) => chunk.len(),
            Err(mpsc::error::TrySendError::Full(_)) => {
                self.writer.progress.paused.store(true, Ordering::SeqCst);
                sys::CURL_WRITEFUNC_PAUSE
            }
            Err(mpsc::error::TrySendError::Closed(_)) => sys::CURL_WRITEFUNC_ERROR,
        }
    }
}

extern "C" fn receive_header_line(
    data: *mut c_char,
    size: usize,
    count: usize,
    user_data: *mut c_void,
) -> usize {
    let length = size * count;
    let (line, response) = unsafe { callback_arguments(data, length, user_data) };
    response.receive_header_line(line);
    length
}

extern "C" fn receive_body_chunk(
    data: *mut c_char,
    size: usize,
    count: usize,
    user_data: *mut c_void,
) -> usize {
    let (chunk, response) = unsafe { callback_arguments(data, size * count, user_data) };
    response.receive_body_chunk(chunk)
}

/// # Safety
/// Only for curl callbacks whose user data is the `IncomingResponse` set in `configure`.
unsafe fn callback_arguments<'a>(
    data: *mut c_char,
    length: usize,
    user_data: *mut c_void,
) -> (&'a [u8], &'a mut IncomingResponse) {
    let bytes: &[u8] = if length == 0 {
        &[]
    } else {
        slice::from_raw_parts(data.cast::<u8>(), length)
    };
    (bytes, &mut *user_data.cast::<IncomingResponse>())
}
