use std::sync::{Mutex, OnceLock};

static CLIPBOARD: OnceLock<Mutex<Option<arboard::Clipboard>>> = OnceLock::new();

fn with_clipboard<R>(
    operation: &str,
    action: impl FnOnce(&mut arboard::Clipboard) -> Result<R, arboard::Error>,
) -> Result<R, String> {
    let clipboard = CLIPBOARD.get_or_init(|| Mutex::new(None));
    let mut guard = clipboard.lock().unwrap_or_else(|error| error.into_inner());
    if guard.is_none() {
        *guard = Some(
            arboard::Clipboard::new()
                .map_err(|error| format!("Failed to initialize clipboard: {error}"))?,
        );
    }
    action(guard.as_mut().expect("clipboard initialized above"))
        .map_err(|error| format!("Failed to {operation} clipboard: {error}"))
}

#[tauri::command]
pub fn clipboard_read() -> Result<String, String> {
    with_clipboard("read", |clipboard| clipboard.get_text())
}

#[tauri::command]
pub fn clipboard_write(text: String) -> Result<(), String> {
    with_clipboard("write", |clipboard| clipboard.set_text(text))
}
