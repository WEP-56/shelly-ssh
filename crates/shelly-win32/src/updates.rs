//! Minimal, bounded GitHub Releases metadata request using the Windows proxy-aware HTTP stack.

#[cfg(windows)]
mod imp {
    #![allow(unsafe_code)]

    use std::{ffi::c_void, ptr};

    use windows_sys::Win32::{
        Foundation::GetLastError,
        Networking::WinHttp::{
            INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            WINHTTP_ADDREQ_FLAG_ADD, WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER,
            WINHTTP_QUERY_STATUS_CODE, WinHttpAddRequestHeaders, WinHttpCloseHandle,
            WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
            WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
            WinHttpSetTimeouts,
        },
    };

    const MAX_RESPONSE_BYTES: usize = 1024 * 1024;
    const REQUEST_TIMEOUT_MS: i32 = 7_000;
    const HOST: &str = "api.github.com";
    const PATH: &str = "/repos/WEP-56/shelly-ssh/releases/latest";

    struct Handle(*mut c_void);

    impl Handle {
        fn new(raw: *mut c_void, operation: &str) -> Result<Self, String> {
            if raw.is_null() {
                Err(last_error(operation))
            } else {
                Ok(Self(raw))
            }
        }
    }

    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: every non-null handle is created by WinHTTP and owned by this guard.
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(Some(0)).collect()
    }

    fn last_error(operation: &str) -> String {
        // SAFETY: GetLastError has no pointer or handle preconditions.
        let code = unsafe { GetLastError() };
        format!("{operation} failed (Windows error {code})")
    }

    pub(super) fn latest_release_json() -> Result<String, String> {
        let agent = wide("Shelly update checker");
        // SAFETY: string pointers remain alive through each call; returned handles are guarded.
        let session = Handle::new(
            unsafe {
                WinHttpOpen(
                    agent.as_ptr(),
                    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                    ptr::null(),
                    ptr::null(),
                    0,
                )
            },
            "Open HTTP session",
        )?;
        if unsafe {
            WinHttpSetTimeouts(
                session.0,
                REQUEST_TIMEOUT_MS,
                REQUEST_TIMEOUT_MS,
                REQUEST_TIMEOUT_MS,
                REQUEST_TIMEOUT_MS,
            )
        } == 0
        {
            return Err(last_error("Set update-check timeouts"));
        }

        let host = wide(HOST);
        let connection = Handle::new(
            unsafe { WinHttpConnect(session.0, host.as_ptr(), INTERNET_DEFAULT_HTTPS_PORT, 0) },
            "Connect to GitHub",
        )?;
        let verb = wide("GET");
        let path = wide(PATH);
        let request = Handle::new(
            unsafe {
                WinHttpOpenRequest(
                    connection.0,
                    verb.as_ptr(),
                    path.as_ptr(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    WINHTTP_FLAG_SECURE,
                )
            },
            "Open GitHub release request",
        )?;
        let headers =
            wide("Accept: application/vnd.github+json\r\nUser-Agent: Shelly update checker\r\n");
        let header_len = headers.len().saturating_sub(1) as u32;
        if unsafe {
            WinHttpAddRequestHeaders(
                request.0,
                headers.as_ptr(),
                header_len,
                WINHTTP_ADDREQ_FLAG_ADD,
            )
        } == 0
        {
            return Err(last_error("Set GitHub request headers"));
        }
        if unsafe { WinHttpSendRequest(request.0, ptr::null(), 0, ptr::null(), 0, 0, 0) } == 0 {
            return Err(last_error("Send GitHub release request"));
        }
        if unsafe { WinHttpReceiveResponse(request.0, ptr::null_mut()) } == 0 {
            return Err(last_error("Receive GitHub release response"));
        }

        let mut status = 0u32;
        let mut status_len = std::mem::size_of::<u32>() as u32;
        if unsafe {
            WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                ptr::null(),
                (&mut status as *mut u32).cast(),
                &mut status_len,
                ptr::null_mut(),
            )
        } == 0
        {
            return Err(last_error("Read GitHub response status"));
        }
        if status != 200 {
            return Err(format!("GitHub returned HTTP {status}"));
        }

        let mut body = Vec::new();
        loop {
            let mut available = 0u32;
            if unsafe { WinHttpQueryDataAvailable(request.0, &mut available) } == 0 {
                return Err(last_error("Read GitHub response length"));
            }
            if available == 0 {
                break;
            }
            if body.len().saturating_add(available as usize) > MAX_RESPONSE_BYTES {
                return Err("GitHub response exceeded the size limit".into());
            }
            let mut chunk = vec![0u8; available as usize];
            let mut read = 0u32;
            if unsafe {
                WinHttpReadData(request.0, chunk.as_mut_ptr().cast(), available, &mut read)
            } == 0
            {
                return Err(last_error("Read GitHub response body"));
            }
            if read == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..read as usize]);
        }
        String::from_utf8(body).map_err(|_| "GitHub returned invalid UTF-8".into())
    }
}

#[cfg(not(windows))]
mod imp {
    pub(super) fn latest_release_json() -> Result<String, String> {
        Err("Update checks are available on Windows only".into())
    }
}

/// Fetches only public metadata from this project's fixed latest-release endpoint.
pub fn latest_release_json() -> Result<String, String> {
    imp::latest_release_json()
}
