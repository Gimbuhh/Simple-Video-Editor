//! Minimal HTTPS GET through WinHTTP, which uses the system's TLS stack and
//! proxy settings, so the editor needs no HTTP or TLS crates.
use std::{ffi::c_void, io, ptr::null_mut};
use windows_sys::Win32::Networking::WinHttp::*;

struct Handle(*mut c_void);
impl Handle {
    fn new(raw: *mut c_void) -> io::Result<Self> {
        if raw.is_null() {
            Err(io::Error::last_os_error())
        } else {
            Ok(Self(raw))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: an open WinHTTP handle owned by this guard, closed once.
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn check(ok: i32) -> io::Result<()> {
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn utf16(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}

/// Fetches `https://<host><path>` and returns its HTTP status and body.
/// Redirects are not followed; bodies over `limit` bytes are an error.
pub fn https_get(
    host: &str,
    path: &str,
    user_agent: &str,
    headers: &str,
    timeout_ms: i32,
    limit: usize,
) -> io::Result<(u32, Vec<u8>)> {
    let (agent, host, path, verb) = (utf16(user_agent), utf16(host), utf16(path), utf16("GET"));
    let headers: Vec<u16> = headers.encode_utf16().collect();
    // SAFETY: every pointer passed below is a live NUL-terminated UTF-16 buffer
    // or null where WinHTTP allows it; handles are closed by their guards in
    // reverse order of creation; reads write only within `buffer`.
    unsafe {
        let session = Handle::new(WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            std::ptr::null(),
            std::ptr::null(),
            0,
        ))?;
        check(WinHttpSetTimeouts(
            session.0, timeout_ms, timeout_ms, timeout_ms, timeout_ms,
        ))?;
        let connection = Handle::new(WinHttpConnect(
            session.0,
            host.as_ptr(),
            INTERNET_DEFAULT_HTTPS_PORT,
            0,
        ))?;
        let request = Handle::new(WinHttpOpenRequest(
            connection.0,
            verb.as_ptr(),
            path.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        let never: u32 = 0; // WINHTTP_OPTION_REDIRECT_POLICY_NEVER
        check(WinHttpSetOption(
            request.0,
            WINHTTP_OPTION_REDIRECT_POLICY,
            (&never as *const u32).cast(),
            4,
        ))?;
        check(WinHttpSendRequest(
            request.0,
            if headers.is_empty() {
                std::ptr::null()
            } else {
                headers.as_ptr()
            },
            headers.len() as u32,
            std::ptr::null(),
            0,
            0,
            0,
        ))?;
        check(WinHttpReceiveResponse(request.0, null_mut()))?;
        let mut status: u32 = 0;
        let mut size: u32 = 4;
        check(WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            std::ptr::null(),
            (&mut status as *mut u32).cast(),
            &mut size,
            null_mut(),
        ))?;
        let mut body = Vec::new();
        let mut buffer = [0_u8; 16 * 1024];
        loop {
            let mut read: u32 = 0;
            check(WinHttpReadData(
                request.0,
                buffer.as_mut_ptr().cast(),
                buffer.len() as u32,
                &mut read,
            ))?;
            if read == 0 {
                break;
            }
            body.extend_from_slice(&buffer[..read as usize]);
            if body.len() > limit {
                return Err(io::Error::other("Response is larger than expected"));
            }
        }
        Ok((status, body))
    }
}
