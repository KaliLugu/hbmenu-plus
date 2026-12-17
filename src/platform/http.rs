//! Minimal HTTP(S) client on top of `httpc`.

use core::ffi::{c_char, CStr};
use std::ffi::CString;

use ctru_sys as sys;

use super::sys::{failed, succeeded};

const USER_AGENT: &str = concat!("hbc-rs/", env!("CARGO_PKG_VERSION"));
/// `HTTPC_RESULTCODE_DOWNLOADPENDING`: more data to read.
const DOWNLOAD_PENDING: sys::Result = 0xD840_A02Bu32 as i32;
const MAX_REDIRECTS: usize = 5;
const CHUNK: usize = 0x4000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HttpError {
    Network,
    Status(u32),
    TooLarge,
    /// The progress callback asked to stop.
    Cancelled,
}

/// Keeps the `httpc` service open (reference-counted by libctru).
pub struct Http;

impl Http {
    pub fn init() -> Option<Http> {
        succeeded(unsafe { sys::httpcInit(0) }).then_some(Http)
    }
}

impl Drop for Http {
    fn drop(&mut self) {
        unsafe { sys::httpcExit() };
    }
}

struct Context(sys::httpcContext);

impl Context {
    fn open(url: &str, accept: &str) -> Result<Context, HttpError> {
        let url = CString::new(url).map_err(|_| HttpError::Network)?;
        let accept = CString::new(accept).map_err(|_| HttpError::Network)?;
        let agent = CString::new(USER_AGENT).unwrap();
        let mut raw: sys::httpcContext = unsafe { core::mem::zeroed() };
        let r = unsafe { sys::httpcOpenContext(&mut raw, sys::HTTPC_METHOD_GET, url.as_ptr(), 1) };
        if failed(r) {
            return Err(HttpError::Network);
        }
        let mut ctx = Context(raw);
        let c = &mut ctx.0;
        unsafe {
            // The console's certificate store does not know GitHub's current
            // authorities: verification is off, like in other 3DS updaters.
            // Files are checked after the download.
            let _ = sys::httpcSetSSLOpt(c, sys::SSLCOPT_DisableVerify as u32);
            let _ = sys::httpcSetKeepAlive(c, sys::HTTPC_KEEPALIVE_ENABLED);
            let _ = sys::httpcAddRequestHeaderField(c, c"User-Agent".as_ptr(), agent.as_ptr());
            let _ = sys::httpcAddRequestHeaderField(c, c"Accept".as_ptr(), accept.as_ptr());
            if failed(sys::httpcBeginRequest(c)) {
                return Err(HttpError::Network);
            }
        }
        Ok(ctx)
    }

    fn status(&mut self) -> Result<u32, HttpError> {
        let mut code = 0u32;
        if failed(unsafe { sys::httpcGetResponseStatusCode(&mut self.0, &mut code) }) {
            return Err(HttpError::Network);
        }
        Ok(code)
    }

    fn header(&mut self, name: &CStr) -> Option<String> {
        let mut buf = [0u8; 2048];
        let r = unsafe {
            sys::httpcGetResponseHeader(
                &mut self.0,
                name.as_ptr(),
                buf.as_mut_ptr().cast::<c_char>(),
                buf.len() as u32,
            )
        };
        if failed(r) {
            return None;
        }
        let s = CStr::from_bytes_until_nul(&buf).ok()?;
        Some(s.to_string_lossy().into_owned())
    }

    fn body(
        &mut self,
        max: usize,
        progress: &mut dyn FnMut(usize) -> bool,
    ) -> Result<Vec<u8>, HttpError> {
        let mut buf = Vec::new();
        loop {
            let start = buf.len();
            buf.resize(start + CHUNK, 0);
            let mut read = 0u32;
            let r = unsafe {
                sys::httpcDownloadData(
                    &mut self.0,
                    buf[start..].as_mut_ptr(),
                    CHUNK as u32,
                    &mut read,
                )
            };
            buf.truncate(start + (read as usize).min(CHUNK));
            if buf.len() > max {
                return Err(HttpError::TooLarge);
            }
            if !progress(buf.len()) {
                return Err(HttpError::Cancelled);
            }
            if r == DOWNLOAD_PENDING {
                continue;
            }
            if failed(r) {
                return Err(HttpError::Network);
            }
            return Ok(buf);
        }
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        unsafe {
            let _ = sys::httpcCloseContext(&mut self.0);
        }
    }
}

/// GET following redirects (GitHub assets redirect to a CDN).
pub fn get(url: &str, accept: &str, max: usize) -> Result<Vec<u8>, HttpError> {
    get_with(url, accept, max, &mut |_| true)
}

/// Same as `get`. `progress` receives the number of bytes read so far and
/// returns `false` to stop.
pub fn get_with(
    url: &str,
    accept: &str,
    max: usize,
    progress: &mut dyn FnMut(usize) -> bool,
) -> Result<Vec<u8>, HttpError> {
    let mut url = url.to_string();
    for _ in 0..=MAX_REDIRECTS {
        let mut ctx = Context::open(&url, accept)?;
        match ctx.status()? {
            200 => return ctx.body(max, progress),
            301 | 302 | 303 | 307 | 308 => {
                let next = ctx.header(c"Location").ok_or(HttpError::Network)?;
                if !next.starts_with("https://") {
                    return Err(HttpError::Network);
                }
                url = next;
            }
            code => return Err(HttpError::Status(code)),
        }
    }
    Err(HttpError::Network)
}
