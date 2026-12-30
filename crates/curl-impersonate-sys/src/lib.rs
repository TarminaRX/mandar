//! The part of libcurl-impersonate v2.5.0 that `proxy-core` calls. Values come from its `curl.h`.

#![allow(non_camel_case_types)]

use std::ffi::{c_char, c_int, c_long, c_uint, c_void};

pub enum CURL {}
pub enum CURLM {}

pub type CURLcode = c_int;
pub type CURLMcode = c_int;
pub type CURLoption = c_int;
pub type CURLMoption = c_int;
pub type CURLINFO = c_int;

pub type DataCallback =
    extern "C" fn(data: *mut c_char, size: usize, count: usize, user_data: *mut c_void) -> usize;

#[repr(C)]
pub struct curl_slist {
    pub data: *mut c_char,
    pub next: *mut curl_slist,
}

#[repr(C)]
pub struct curl_blob {
    pub data: *mut c_void,
    pub len: usize,
    pub flags: c_uint,
}

#[repr(C)]
pub union CURLMsgData {
    pub whatever: *mut c_void,
    pub result: CURLcode,
}

#[repr(C)]
pub struct CURLMsg {
    pub msg: c_int,
    pub easy_handle: *mut CURL,
    pub data: CURLMsgData,
}

pub const CURLE_OK: CURLcode = 0;
pub const CURLE_AGAIN: CURLcode = 81;
pub const CURLM_OK: CURLMcode = 0;
pub const CURLMSG_DONE: c_int = 1;

pub const CURL_GLOBAL_DEFAULT: c_long = 3;
pub const CURL_BLOB_NOCOPY: c_uint = 0;
pub const CURL_ERROR_SIZE: usize = 256;
pub const CURL_HTTP_VERSION_1_1: c_long = 2;
pub const CURL_HTTP_VERSION_2TLS: c_long = 4;
pub const CURLINFO_ACTIVESOCKET: CURLINFO = 0x0050_0000 + 44;
pub const CURL_WRITEFUNC_PAUSE: usize = 0x1000_0001;
pub const CURL_WRITEFUNC_ERROR: usize = 0xFFFF_FFFF;
pub const CURLPAUSE_CONT: c_int = 0;
pub const CURLPIPE_MULTIPLEX: c_long = 2;

pub const CURLMOPT_PIPELINING: CURLMoption = 3;

const LONG: CURLoption = 0;
const OBJECT_POINT: CURLoption = 10_000;
const FUNCTION_POINT: CURLoption = 20_000;
const OFF_T: CURLoption = 30_000;
const BLOB: CURLoption = 40_000;

pub const CURLOPT_WRITEDATA: CURLoption = OBJECT_POINT + 1;
pub const CURLOPT_URL: CURLoption = OBJECT_POINT + 2;
pub const CURLOPT_PROXY: CURLoption = OBJECT_POINT + 4;
pub const CURLOPT_ERRORBUFFER: CURLoption = OBJECT_POINT + 10;
pub const CURLOPT_WRITEFUNCTION: CURLoption = FUNCTION_POINT + 11;
pub const CURLOPT_POSTFIELDS: CURLoption = OBJECT_POINT + 15;
pub const CURLOPT_HTTPHEADER: CURLoption = OBJECT_POINT + 23;
pub const CURLOPT_HEADERDATA: CURLoption = OBJECT_POINT + 29;
pub const CURLOPT_CUSTOMREQUEST: CURLoption = OBJECT_POINT + 36;
pub const CURLOPT_NOBODY: CURLoption = LONG + 44;
pub const CURLOPT_POST: CURLoption = LONG + 47;
pub const CURLOPT_FOLLOWLOCATION: CURLoption = LONG + 52;
pub const CURLOPT_SSL_VERIFYPEER: CURLoption = LONG + 64;
pub const CURLOPT_CONNECTTIMEOUT: CURLoption = LONG + 78;
pub const CURLOPT_HEADERFUNCTION: CURLoption = FUNCTION_POINT + 79;
pub const CURLOPT_SSL_VERIFYHOST: CURLoption = LONG + 81;
pub const CURLOPT_HTTP_VERSION: CURLoption = LONG + 84;
pub const CURLOPT_NOSIGNAL: CURLoption = LONG + 99;
pub const CURLOPT_ACCEPT_ENCODING: CURLoption = OBJECT_POINT + 102;
pub const CURLOPT_POSTFIELDSIZE_LARGE: CURLoption = OFF_T + 120;
pub const CURLOPT_CONNECT_ONLY: CURLoption = LONG + 141;
pub const CURLOPT_HTTP_CONTENT_DECODING: CURLoption = LONG + 158;
pub const CURLOPT_RESOLVE: CURLoption = OBJECT_POINT + 203;
pub const CURLOPT_PATH_AS_IS: CURLoption = LONG + 234;
pub const CURLOPT_CAINFO_BLOB: CURLoption = BLOB + 309;
pub const CURLOPT_PROTOCOLS_STR: CURLoption = OBJECT_POINT + 318;
pub const CURLOPT_HTTPHEADER_ORDER: CURLoption = OBJECT_POINT + 1030;

extern "C" {
    pub fn curl_global_init(flags: c_long) -> CURLcode;

    pub fn curl_easy_init() -> *mut CURL;
    pub fn curl_easy_cleanup(easy: *mut CURL);
    pub fn curl_easy_setopt(easy: *mut CURL, option: CURLoption, ...) -> CURLcode;
    pub fn curl_easy_perform(easy: *mut CURL) -> CURLcode;
    pub fn curl_easy_getinfo(easy: *mut CURL, info: CURLINFO, ...) -> CURLcode;
    pub fn curl_easy_send(
        easy: *mut CURL,
        data: *const c_void,
        length: usize,
        sent: *mut usize,
    ) -> CURLcode;
    pub fn curl_easy_recv(
        easy: *mut CURL,
        buffer: *mut c_void,
        length: usize,
        received: *mut usize,
    ) -> CURLcode;
    pub fn curl_easy_pause(easy: *mut CURL, bitmask: c_int) -> CURLcode;
    pub fn curl_easy_strerror(code: CURLcode) -> *const c_char;
    pub fn curl_easy_impersonate(
        easy: *mut CURL,
        target: *const c_char,
        default_headers: c_int,
    ) -> CURLcode;

    pub fn curl_multi_init() -> *mut CURLM;
    pub fn curl_multi_cleanup(multi: *mut CURLM) -> CURLMcode;
    pub fn curl_multi_setopt(multi: *mut CURLM, option: CURLMoption, ...) -> CURLMcode;
    pub fn curl_multi_add_handle(multi: *mut CURLM, easy: *mut CURL) -> CURLMcode;
    pub fn curl_multi_remove_handle(multi: *mut CURLM, easy: *mut CURL) -> CURLMcode;
    pub fn curl_multi_perform(multi: *mut CURLM, running_handles: *mut c_int) -> CURLMcode;
    pub fn curl_multi_poll(
        multi: *mut CURLM,
        extra_descriptors: *mut c_void,
        extra_descriptor_count: c_uint,
        timeout_ms: c_int,
        ready_descriptors: *mut c_int,
    ) -> CURLMcode;
    pub fn curl_multi_wakeup(multi: *mut CURLM) -> CURLMcode;
    pub fn curl_multi_info_read(multi: *mut CURLM, messages_in_queue: *mut c_int) -> *mut CURLMsg;
    pub fn curl_multi_strerror(code: CURLMcode) -> *const c_char;

    pub fn curl_slist_append(list: *mut curl_slist, text: *const c_char) -> *mut curl_slist;
    pub fn curl_slist_free_all(list: *mut curl_slist);
}
