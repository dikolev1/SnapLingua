use crate::wide;
use std::ptr::null;
use windows_sys::Win32::Networking::WinHttp::*;

struct Handle(*mut std::ffi::c_void);
impl Handle {
    fn new(h: *mut std::ffi::c_void) -> Result<Self, ()> {
        if h.is_null() {
            Err(())
        } else {
            Ok(Self(h))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}
pub enum Endpoint {
    Translation,
    Release,
    Package,
}

pub fn get(endpoint: Endpoint, path: &str) -> Result<Vec<u8>, ()> {
    let (domain, redirects, limit) = match endpoint {
        Endpoint::Translation => (
            "api.mymemory.translated.net",
            WINHTTP_OPTION_REDIRECT_POLICY_NEVER,
            512 * 1024,
        ),
        Endpoint::Release => (
            "api.github.com",
            WINHTTP_OPTION_REDIRECT_POLICY_NEVER,
            256 * 1024,
        ),
        Endpoint::Package => (
            "github.com",
            WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP,
            8 * 1024 * 1024,
        ),
    };
    unsafe {
        let session = Handle::new(WinHttpOpen(
            wide(concat!("SnapLingua/", env!("CARGO_PKG_VERSION"))).as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 3500, 3500, 5000, 7000);
        let host = Handle::new(WinHttpConnect(session.0, wide(domain).as_ptr(), 443, 0))?;
        let req = Handle::new(WinHttpOpenRequest(
            host.0,
            wide("GET").as_ptr(),
            wide(path).as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        if WinHttpSetOption(
            req.0,
            WINHTTP_OPTION_REDIRECT_POLICY,
            (&redirects as *const u32).cast(),
            4,
        ) == 0
            || WinHttpSendRequest(req.0, null(), 0, null(), 0, 0, 0) == 0
            || WinHttpReceiveResponse(req.0, std::ptr::null_mut()) == 0
        {
            return Err(());
        }
        if !matches!(endpoint, Endpoint::Translation) {
            let mut status = 0u32;
            let mut len = 4;
            if WinHttpQueryHeaders(
                req.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                null(),
                (&mut status as *mut u32).cast(),
                &mut len,
                std::ptr::null_mut(),
            ) == 0
                || status != 200
            {
                return Err(());
            }
        }
        let mut bytes = Vec::new();
        let mut buf = [0u8; 8192];
        loop {
            let mut n = 0;
            if WinHttpReadData(req.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut n) == 0 {
                return Err(());
            }
            if n == 0 {
                break;
            }
            if bytes.len() + n as usize > limit {
                return Err(());
            }
            bytes.extend_from_slice(&buf[..n as usize]);
        }
        Ok(bytes)
    }
}
