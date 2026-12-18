//! Minimal HTTPS client on top of libcurl + mbedTLS (devkitPro portlibs).
//!
//! The console's `httpc` service only offers old TLS cipher suites (AES-CBC,
//! RSA key exchange), which GitHub's CDN (`raw.githubusercontent.com`, release
//! assets) no longer accepts: TLS now runs inside the launcher.

use core::ffi::{c_char, c_long, c_void};
use std::ffi::CString;
use std::ptr::null_mut;
use std::sync::OnceLock;

use ctru_sys as sys;

use super::soc::Soc;
use super::sys::failed;

const USER_AGENT: &str = concat!("hbc-rs/", env!("CARGO_PKG_VERSION"));
const MAX_REDIRECTS: c_long = 5;
const CONNECT_TIMEOUT_S: c_long = 20;
/// Gives up when less than 1 byte/s arrives for this long.
const STALL_TIMEOUT_S: c_long = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HttpError {
    Network,
    Status(u32),
    TooLarge,
    /// The progress callback asked to stop.
    Cancelled,
}

mod ffi {
    use core::ffi::{c_char, c_int, c_long, c_void};

    #[repr(C)]
    pub struct Curl {
        _p: [u8; 0],
    }

    #[repr(C)]
    pub struct Slist {
        _p: [u8; 0],
    }

    pub type WriteFn = extern "C" fn(*const c_char, usize, usize, *mut c_void) -> usize;

    pub const CURLE_OK: c_int = 0;
    pub const CURLE_HTTP_RETURNED_ERROR: c_int = 22;
    pub const CURL_GLOBAL_DEFAULT: c_long = 3;

    // curl.h: CURLOPTTYPE_LONG = 0, OBJECTPOINT/STRINGPOINT = 10000,
    // FUNCTIONPOINT = 20000.
    pub const OPT_WRITEDATA: c_int = 10001;
    pub const OPT_URL: c_int = 10002;
    pub const OPT_LOW_SPEED_LIMIT: c_int = 19;
    pub const OPT_LOW_SPEED_TIME: c_int = 20;
    pub const OPT_USERAGENT: c_int = 10018;
    pub const OPT_HTTPHEADER: c_int = 10023;
    pub const OPT_FAILONERROR: c_int = 45;
    pub const OPT_FOLLOWLOCATION: c_int = 52;
    pub const OPT_SSL_VERIFYPEER: c_int = 64;
    pub const OPT_MAXREDIRS: c_int = 68;
    pub const OPT_CONNECTTIMEOUT: c_int = 78;
    pub const OPT_SSL_VERIFYHOST: c_int = 81;
    pub const OPT_NOSIGNAL: c_int = 99;
    pub const OPT_WRITEFUNCTION: c_int = 20011;
    pub const OPT_PROTOCOLS_STR: c_int = 10318;
    pub const OPT_REDIR_PROTOCOLS_STR: c_int = 10319;

    /// CURLINFO_LONG + 2
    pub const INFO_RESPONSE_CODE: c_int = 0x20_0002;

    // devkitPro portlibs (`3ds-curl`, search path set by build.rs). Static and
    // declared here so they end up before libctru, which curl and mbedTLS use.
    #[link(name = "curl", kind = "static")]
    #[link(name = "mbedtls", kind = "static")]
    #[link(name = "mbedx509", kind = "static")]
    #[link(name = "mbedcrypto", kind = "static")]
    #[link(name = "z", kind = "static")]
    extern "C" {
        pub fn curl_global_init(flags: c_long) -> c_int;
        pub fn curl_easy_init() -> *mut Curl;
        pub fn curl_easy_reset(h: *mut Curl);
        pub fn curl_easy_cleanup(h: *mut Curl);
        pub fn curl_easy_setopt(h: *mut Curl, option: c_int, ...) -> c_int;
        pub fn curl_easy_perform(h: *mut Curl) -> c_int;
        pub fn curl_easy_getinfo(h: *mut Curl, info: c_int, ...) -> c_int;
        pub fn curl_slist_append(list: *mut Slist, s: *const c_char) -> *mut Slist;
        pub fn curl_slist_free_all(list: *mut Slist);
    }
}

/// `curl_global_init` is not thread-safe: done once, by the first thread.
fn global_init() -> bool {
    static DONE: OnceLock<bool> = OnceLock::new();
    let init = || unsafe { ffi::curl_global_init(ffi::CURL_GLOBAL_DEFAULT) } == ffi::CURLE_OK;
    *DONE.get_or_init(init)
}

/// HTTP session: sockets, `ssl:C` (mbedTLS's entropy source on the 3DS, see
/// devkitPro's patch) and a curl handle whose connections are reused between
/// requests. Each thread keeps its own.
pub struct Http {
    easy: *mut ffi::Curl,
    _soc: Soc,
}

impl Http {
    pub fn init() -> Option<Http> {
        if !global_init() {
            return None;
        }
        let soc = Soc::acquire()?;
        if failed(unsafe { sys::sslcInit(0) }) {
            return None;
        }
        let easy = unsafe { ffi::curl_easy_init() };
        if easy.is_null() {
            unsafe { sys::sslcExit() };
            return None;
        }
        Some(Http { easy, _soc: soc })
    }

    /// GET following redirects (GitHub assets redirect to a CDN).
    pub fn get(&mut self, url: &str, accept: &str, max: usize) -> Result<Vec<u8>, HttpError> {
        self.get_with(url, accept, max, &mut |_| true)
    }

    /// Same as `get`. `progress` receives the number of bytes read so far and
    /// returns `false` to stop.
    pub fn get_with(
        &mut self,
        url: &str,
        accept: &str,
        max: usize,
        progress: &mut dyn FnMut(usize) -> bool,
    ) -> Result<Vec<u8>, HttpError> {
        let url = CString::new(url).map_err(|_| HttpError::Network)?;
        let accept = format!("Accept: {accept}");
        let accept = CString::new(accept).map_err(|_| HttpError::Network)?;
        let agent = CString::new(USER_AGENT).unwrap();
        let list = unsafe { ffi::curl_slist_append(null_mut(), accept.as_ptr()) };
        if list.is_null() {
            return Err(HttpError::Network);
        }
        let headers = Headers(list);
        let mut sink = Sink {
            buf: Vec::new(),
            max,
            too_large: false,
            cancelled: false,
            progress,
        };
        let data = &mut sink as *mut Sink as *mut c_void;
        let on_write: ffi::WriteFn = on_write;
        let https = c"https".as_ptr();
        let yes: c_long = 1;
        let no: c_long = 0;

        let h = self.easy;
        let mut code: c_long = 0;
        let r = unsafe {
            // Keeps open connections and the TLS session cache.
            ffi::curl_easy_reset(h);
            let set = [
                ffi::curl_easy_setopt(h, ffi::OPT_URL, url.as_ptr()),
                ffi::curl_easy_setopt(h, ffi::OPT_USERAGENT, agent.as_ptr()),
                ffi::curl_easy_setopt(h, ffi::OPT_HTTPHEADER, headers.0),
                ffi::curl_easy_setopt(h, ffi::OPT_PROTOCOLS_STR, https),
                ffi::curl_easy_setopt(h, ffi::OPT_REDIR_PROTOCOLS_STR, https),
                ffi::curl_easy_setopt(h, ffi::OPT_FOLLOWLOCATION, yes),
                ffi::curl_easy_setopt(h, ffi::OPT_MAXREDIRS, MAX_REDIRECTS),
                // 4xx/5xx: no body, the code is read below.
                ffi::curl_easy_setopt(h, ffi::OPT_FAILONERROR, yes),
                ffi::curl_easy_setopt(h, ffi::OPT_NOSIGNAL, yes),
                ffi::curl_easy_setopt(h, ffi::OPT_CONNECTTIMEOUT, CONNECT_TIMEOUT_S),
                ffi::curl_easy_setopt(h, ffi::OPT_LOW_SPEED_LIMIT, yes),
                ffi::curl_easy_setopt(h, ffi::OPT_LOW_SPEED_TIME, STALL_TIMEOUT_S),
                // No CA bundle on the SD card by default: verification is off,
                // as it was with httpc. Files are checked after the download
                // (SHA-256 for themes, size and header for the updater).
                ffi::curl_easy_setopt(h, ffi::OPT_SSL_VERIFYPEER, no),
                ffi::curl_easy_setopt(h, ffi::OPT_SSL_VERIFYHOST, no),
                ffi::curl_easy_setopt(h, ffi::OPT_WRITEFUNCTION, on_write),
                ffi::curl_easy_setopt(h, ffi::OPT_WRITEDATA, data),
            ];
            if set.iter().any(|&r| r != ffi::CURLE_OK) {
                return Err(HttpError::Network);
            }
            let r = ffi::curl_easy_perform(h);
            let _ = ffi::curl_easy_getinfo(h, ffi::INFO_RESPONSE_CODE, &mut code as *mut c_long);
            r
        };

        if sink.cancelled {
            return Err(HttpError::Cancelled);
        }
        if sink.too_large {
            return Err(HttpError::TooLarge);
        }
        match r {
            ffi::CURLE_OK if code == 200 => Ok(sink.buf),
            ffi::CURLE_OK | ffi::CURLE_HTTP_RETURNED_ERROR => Err(HttpError::Status(code as u32)),
            _ => Err(HttpError::Network),
        }
    }
}

impl Drop for Http {
    fn drop(&mut self) {
        // Closes the sockets before `_soc` may close the service.
        unsafe {
            ffi::curl_easy_cleanup(self.easy);
            sys::sslcExit();
        }
    }
}

struct Headers(*mut ffi::Slist);

impl Drop for Headers {
    fn drop(&mut self) {
        unsafe { ffi::curl_slist_free_all(self.0) };
    }
}

struct Sink<'a> {
    buf: Vec<u8>,
    max: usize,
    too_large: bool,
    cancelled: bool,
    progress: &'a mut dyn FnMut(usize) -> bool,
}

/// Returning less than `len` makes curl abort the transfer.
extern "C" fn on_write(ptr: *const c_char, size: usize, n: usize, data: *mut c_void) -> usize {
    let sink = unsafe { &mut *data.cast::<Sink>() };
    let len = size * n;
    if sink.buf.len() + len > sink.max {
        sink.too_large = true;
        return 0;
    }
    if len > 0 {
        let bytes = unsafe { std::slice::from_raw_parts(ptr.cast::<u8>(), len) };
        sink.buf.extend_from_slice(bytes);
    }
    if !(sink.progress)(sink.buf.len()) {
        sink.cancelled = true;
        return 0;
    }
    len
}
