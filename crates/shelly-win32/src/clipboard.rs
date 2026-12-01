//! User-initiated text paste. Bounded reads follow the same Win32 contract as CPUI.
#[cfg(windows)]
pub fn text() -> Option<String> {
    use windows_sys::Win32::System::{
        DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard},
        Memory::{GlobalLock, GlobalSize, GlobalUnlock},
    };
    // CF_UNICODETEXT is a movable UTF-16 allocation owned by the clipboard.
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return None;
        }
        struct Open;
        impl Drop for Open {
            fn drop(&mut self) {
                unsafe {
                    CloseClipboard();
                }
            }
        }
        let _open = Open;
        let handle = GetClipboardData(13);
        if handle.is_null() {
            return None;
        }
        let size = GlobalSize(handle);
        if size == 0 || size > 8 * 1024 * 1024 || size % 2 != 0 {
            return None;
        }
        let data = GlobalLock(handle).cast::<u16>();
        if data.is_null() {
            return None;
        }
        let chars = std::slice::from_raw_parts(data, size / 2);
        let text = chars
            .iter()
            .position(|&c| c == 0)
            .and_then(|end| String::from_utf16(&chars[..end]).ok());
        GlobalUnlock(handle);
        text
    }
}
#[cfg(not(windows))]
pub fn text() -> Option<String> {
    None
}

/// Only web schemes may be passed to the system browser from terminal content.
pub fn web_url(url: &str) -> bool {
    let Some(rest) = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
    else {
        return false;
    };
    !rest.is_empty()
        && !rest.starts_with('/')
        && !url
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
}
#[cfg(windows)]
pub fn open_url(url: &str) -> bool {
    if !web_url(url) {
        return false;
    }
    let target: Vec<u16> = url.encode_utf16().chain(Some(0)).collect();
    let operation: Vec<u16> = "open".encode_utf16().chain(Some(0)).collect();
    unsafe {
        windows_sys::Win32::UI::Shell::ShellExecuteW(
            std::ptr::null_mut(),
            operation.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
        ) as isize
            > 32
    }
}
#[cfg(not(windows))]
pub fn open_url(_: &str) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::web_url;
    #[test]
    fn terminal_links_only_open_web_schemes() {
        assert!(web_url("https://example.com/path?q=1"));
        for value in [
            "file:///C:/secret",
            "javascript:alert(1)",
            "https://",
            "https:///tmp/a",
            "https://example.com\0",
            "https://example.com\\x",
        ] {
            assert!(!web_url(value));
        }
    }
}
