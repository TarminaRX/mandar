//! Owning wrappers around the raw curl handles. All `unsafe` curl calls live here.

use std::ffi::{c_char, c_int, c_long, c_void, CStr, CString};
use std::io;
use std::mem::ManuallyDrop;
use std::net::{Shutdown, TcpStream};
use std::os::fd::{FromRawFd, RawFd};
use std::ptr::{self, NonNull};
use std::sync::OnceLock;

use curl_impersonate_sys as sys;

pub(super) struct CurlMulti {
    handle: NonNull<sys::CURLM>,
}

// SAFETY: `wake` is the one curl_multi call allowed from any thread. The rest take the handle only
// from the worker thread, and the last `Arc` owner runs `Drop` with no other user left.
unsafe impl Send for CurlMulti {}
unsafe impl Sync for CurlMulti {}

pub(super) struct FinishedTransfer {
    pub(super) id: TransferId,
    pub(super) result: Result<(), sys::CURLcode>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct TransferId(usize);

impl CurlMulti {
    pub(super) fn new() -> Result<Self, String> {
        initialize_curl()?;
        let handle = NonNull::new(unsafe { sys::curl_multi_init() })
            .ok_or_else(|| "curl_multi_init failed".to_owned())?;
        let multi = Self { handle };
        check_multi(unsafe {
            sys::curl_multi_setopt(
                multi.handle.as_ptr(),
                sys::CURLMOPT_PIPELINING,
                sys::CURLPIPE_MULTIPLEX,
            )
        })?;
        Ok(multi)
    }

    pub(super) fn wake(&self) {
        let code = unsafe { sys::curl_multi_wakeup(self.handle.as_ptr()) };
        if let Err(error) = check_multi(code) {
            tracing::warn!(error = %error, "failed to wake impersonation worker");
        }
    }

    pub(super) fn wait(&self, timeout_ms: c_int) -> Result<(), String> {
        check_multi(unsafe {
            sys::curl_multi_poll(
                self.handle.as_ptr(),
                ptr::null_mut(),
                0,
                timeout_ms,
                ptr::null_mut(),
            )
        })
    }

    pub(super) fn perform(&self) -> Result<(), String> {
        let mut running_transfers: c_int = 0;
        check_multi(unsafe {
            sys::curl_multi_perform(self.handle.as_ptr(), &mut running_transfers)
        })
    }

    pub(super) fn add(&self, easy: &CurlEasy) -> Result<(), String> {
        check_multi(unsafe {
            sys::curl_multi_add_handle(self.handle.as_ptr(), easy.handle.as_ptr())
        })
    }

    pub(super) fn remove(&self, easy: &CurlEasy) {
        let code =
            unsafe { sys::curl_multi_remove_handle(self.handle.as_ptr(), easy.handle.as_ptr()) };
        if let Err(error) = check_multi(code) {
            tracing::warn!(error = %error, "failed to detach impersonated transfer");
        }
    }

    pub(super) fn next_finished(&self) -> Option<FinishedTransfer> {
        loop {
            let mut remaining_messages: c_int = 0;
            let message_pointer =
                unsafe { sys::curl_multi_info_read(self.handle.as_ptr(), &mut remaining_messages) };
            let message = unsafe { message_pointer.as_ref() }?;
            if message.msg != sys::CURLMSG_DONE {
                continue;
            }

            let code = unsafe { message.data.result };
            let result = if code == sys::CURLE_OK {
                Ok(())
            } else {
                Err(code)
            };
            return Some(FinishedTransfer {
                id: TransferId(message.easy_handle as usize),
                result,
            });
        }
    }
}

impl Drop for CurlMulti {
    fn drop(&mut self) {
        unsafe { sys::curl_multi_cleanup(self.handle.as_ptr()) };
    }
}

pub(super) struct CurlEasy {
    handle: NonNull<sys::CURL>,
}

// SAFETY: curl lets a handle move between threads as long as only one uses it at a time, which
// ownership guarantees. `CURLOPT_NOSIGNAL` is always set.
unsafe impl Send for CurlEasy {}

impl CurlEasy {
    pub(super) fn new() -> Result<Self, String> {
        let handle = NonNull::new(unsafe { sys::curl_easy_init() })
            .ok_or_else(|| "curl_easy_init failed".to_owned())?;
        Ok(Self { handle })
    }

    pub(super) fn id(&self) -> TransferId {
        TransferId(self.handle.as_ptr() as usize)
    }

    pub(super) fn impersonate_without_headers(&self, target: &CStr) -> Result<(), String> {
        check_easy(unsafe { sys::curl_easy_impersonate(self.handle.as_ptr(), target.as_ptr(), 0) })
    }

    pub(super) fn set_long(&self, option: sys::CURLoption, value: c_long) -> Result<(), String> {
        check_easy(unsafe { sys::curl_easy_setopt(self.handle.as_ptr(), option, value) })
    }

    pub(super) fn set_string(&self, option: sys::CURLoption, value: &CStr) -> Result<(), String> {
        check_easy(unsafe { sys::curl_easy_setopt(self.handle.as_ptr(), option, value.as_ptr()) })
    }

    pub(super) fn unset_string(&self, option: sys::CURLoption) -> Result<(), String> {
        check_easy(unsafe {
            sys::curl_easy_setopt(self.handle.as_ptr(), option, ptr::null::<c_char>())
        })
    }

    /// The list must outlive this handle.
    pub(super) fn set_list(&self, option: sys::CURLoption, list: &CurlList) -> Result<(), String> {
        check_easy(unsafe { sys::curl_easy_setopt(self.handle.as_ptr(), option, list.head) })
    }

    /// The body must outlive this handle, because curl does not copy it.
    pub(super) fn set_request_body(&self, body: &[u8]) -> Result<(), String> {
        let body_length = i64::try_from(body.len()).map_err(|error| error.to_string())?;
        // curl reads the body from stdin when it gets no pointer, even for zero bytes.
        let body_pointer = if body.is_empty() {
            c"".as_ptr()
        } else {
            body.as_ptr().cast::<c_char>()
        };

        self.set_long(sys::CURLOPT_POST, 1)?;
        check_easy(unsafe {
            sys::curl_easy_setopt(
                self.handle.as_ptr(),
                sys::CURLOPT_POSTFIELDSIZE_LARGE,
                body_length,
            )
        })?;
        check_easy(unsafe {
            sys::curl_easy_setopt(self.handle.as_ptr(), sys::CURLOPT_POSTFIELDS, body_pointer)
        })
    }

    pub(super) fn set_root_certificates(&self, pem: &'static [u8]) -> Result<(), String> {
        let blob = sys::curl_blob {
            data: pem.as_ptr().cast_mut().cast::<c_void>(),
            len: pem.len(),
            flags: sys::CURL_BLOB_NOCOPY,
        };
        check_easy(unsafe {
            sys::curl_easy_setopt(self.handle.as_ptr(), sys::CURLOPT_CAINFO_BLOB, &blob)
        })
    }

    /// The user data must outlive this handle.
    pub(super) fn set_callback<T>(
        &self,
        function_option: sys::CURLoption,
        callback: sys::DataCallback,
        user_data_option: sys::CURLoption,
        user_data: &SharedWithCurl<T>,
    ) -> Result<(), String> {
        check_easy(unsafe {
            sys::curl_easy_setopt(self.handle.as_ptr(), function_option, callback)
        })?;
        check_easy(unsafe {
            sys::curl_easy_setopt(
                self.handle.as_ptr(),
                user_data_option,
                user_data.pointer.as_ptr().cast::<c_void>(),
            )
        })
    }

    /// The buffer must outlive this handle.
    pub(super) fn set_error_buffer(
        &self,
        buffer: &SharedWithCurl<ErrorBuffer>,
    ) -> Result<(), String> {
        check_easy(unsafe {
            sys::curl_easy_setopt(
                self.handle.as_ptr(),
                sys::CURLOPT_ERRORBUFFER,
                buffer.pointer.as_ptr().cast::<c_char>(),
            )
        })
    }

    /// Blocks until the transfer ends, or until connected with `CURLOPT_CONNECT_ONLY`.
    pub(super) fn perform(&self) -> Result<(), sys::CURLcode> {
        match unsafe { sys::curl_easy_perform(self.handle.as_ptr()) } {
            sys::CURLE_OK => Ok(()),
            code => Err(code),
        }
    }

    pub(super) fn active_socket(&self) -> Result<RawFd, String> {
        let mut socket: RawFd = -1;
        check_easy(unsafe {
            sys::curl_easy_getinfo(
                self.handle.as_ptr(),
                sys::CURLINFO_ACTIVESOCKET,
                &mut socket,
            )
        })?;
        if socket < 0 {
            return Err("the connection has already closed".to_owned());
        }
        Ok(socket)
    }

    /// Zero bytes means the server closed the connection.
    pub(super) fn receive(&self, buffer: &mut [u8]) -> io::Result<usize> {
        let mut received = 0;
        check_io(unsafe {
            sys::curl_easy_recv(
                self.handle.as_ptr(),
                buffer.as_mut_ptr().cast::<c_void>(),
                buffer.len(),
                &mut received,
            )
        })?;
        Ok(received)
    }

    pub(super) fn send(&self, bytes: &[u8]) -> io::Result<usize> {
        let mut sent = 0;
        check_io(unsafe {
            sys::curl_easy_send(
                self.handle.as_ptr(),
                bytes.as_ptr().cast::<c_void>(),
                bytes.len(),
                &mut sent,
            )
        })?;
        Ok(sent)
    }

    pub(super) fn resume(&self) -> Result<(), String> {
        check_easy(unsafe { sys::curl_easy_pause(self.handle.as_ptr(), sys::CURLPAUSE_CONT) })
    }
}

impl Drop for CurlEasy {
    fn drop(&mut self) {
        unsafe { sys::curl_easy_cleanup(self.handle.as_ptr()) };
    }
}

pub(super) struct CurlList {
    head: *mut sys::curl_slist,
}

// SAFETY: the list is plain memory with a single owner.
unsafe impl Send for CurlList {}

impl CurlList {
    pub(super) fn from_lines(lines: &[CString]) -> Result<Self, String> {
        let mut list = Self {
            head: ptr::null_mut(),
        };
        for line in lines {
            let extended_head = unsafe { sys::curl_slist_append(list.head, line.as_ptr()) };
            if extended_head.is_null() {
                return Err("curl_slist_append failed".to_owned());
            }
            list.head = extended_head;
        }
        Ok(list)
    }
}

impl Drop for CurlList {
    fn drop(&mut self) {
        unsafe { sys::curl_slist_free_all(self.head) };
    }
}

pub(super) type ErrorBuffer = [u8; sys::CURL_ERROR_SIZE];

/// A heap value that curl also points to. It stays at one address until dropped.
pub(super) struct SharedWithCurl<T> {
    pointer: NonNull<T>,
}

// SAFETY: it owns its value the way a `Box` does, and curl only follows the pointer while the
// owner is calling it.
unsafe impl<T: Send> Send for SharedWithCurl<T> {}

impl<T> SharedWithCurl<T> {
    pub(super) fn new(value: T) -> Self {
        Self {
            pointer: NonNull::from(Box::leak(Box::new(value))),
        }
    }

    /// Only call this between curl calls, when no callback can be running.
    pub(super) fn get_mut(&mut self) -> &mut T {
        unsafe { self.pointer.as_mut() }
    }
}

impl<T> Drop for SharedWithCurl<T> {
    fn drop(&mut self) {
        drop(unsafe { Box::from_raw(self.pointer.as_ptr()) });
    }
}

pub(super) fn describe_error(code: sys::CURLcode, error_buffer: &ErrorBuffer) -> String {
    let detail = match CStr::from_bytes_until_nul(error_buffer) {
        Ok(text) => text.to_string_lossy(),
        Err(_) => String::from_utf8_lossy(error_buffer),
    };
    if !detail.is_empty() {
        return detail.into_owned();
    }
    easy_error_text(code)
}

fn initialize_curl() -> Result<(), String> {
    static INITIALIZATION_CODE: OnceLock<sys::CURLcode> = OnceLock::new();
    let code = INITIALIZATION_CODE
        .get_or_init(|| unsafe { sys::curl_global_init(sys::CURL_GLOBAL_DEFAULT) });
    check_easy(*code)
}

fn check_easy(code: sys::CURLcode) -> Result<(), String> {
    if code == sys::CURLE_OK {
        return Ok(());
    }
    Err(easy_error_text(code))
}

fn check_io(code: sys::CURLcode) -> io::Result<()> {
    match code {
        sys::CURLE_OK => Ok(()),
        sys::CURLE_AGAIN => Err(io::ErrorKind::WouldBlock.into()),
        _ => Err(io::Error::other(easy_error_text(code))),
    }
}

/// Tells the server no more data is coming. curl keeps owning the socket and closes it later.
pub(super) fn finish_sending(socket: RawFd) -> io::Result<()> {
    let borrowed_stream = ManuallyDrop::new(unsafe { TcpStream::from_raw_fd(socket) });
    borrowed_stream.shutdown(Shutdown::Write)
}

fn easy_error_text(code: sys::CURLcode) -> String {
    let text = unsafe { CStr::from_ptr(sys::curl_easy_strerror(code)) };
    text.to_string_lossy().into_owned()
}

fn check_multi(code: sys::CURLMcode) -> Result<(), String> {
    if code == sys::CURLM_OK {
        return Ok(());
    }
    let text = unsafe { CStr::from_ptr(sys::curl_multi_strerror(code)) };
    Err(text.to_string_lossy().into_owned())
}
