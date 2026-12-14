//! Windows tray and per-profile login registration. All window calls stay on the UI thread.
use std::path::Path;

pub fn startup_name(data_dir: &Path) -> String {
    use sha2::{Digest, Sha256};
    let key = data_dir.to_string_lossy().replace('/', "\\").to_lowercase();
    format!("Shelly-{:x}", Sha256::digest(key.as_bytes()))[..23].to_owned()
}

pub fn startup_command(exe: &Path, data_dir: &Path) -> std::io::Result<String> {
    // Both are absolute filesystem paths, never shell commands. Doubling a trailing
    // backslash prevents it from escaping the closing quote in CommandLineToArgvW.
    let quote = |path: &Path| -> std::io::Result<String> {
        let text = path
            .to_str()
            .ok_or_else(|| std::io::Error::other("Non-Unicode startup path"))?;
        if !path.is_absolute() || text.contains(['"', '\0', '\r', '\n']) {
            return Err(std::io::Error::other("Invalid startup path"));
        }
        let trailing = text.chars().rev().take_while(|c| *c == '\\').count();
        Ok(format!("\"{text}{}\"", "\\".repeat(trailing)))
    };
    let command = format!(
        "{} --background --data-dir {}",
        quote(exe)?,
        quote(data_dir)?
    );
    if command.encode_utf16().count() > 260 {
        return Err(std::io::Error::other(
            "Windows login command exceeds 260 characters",
        ));
    }
    Ok(command)
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::{
        cell::{Cell, RefCell},
        io, ptr,
        rc::Rc,
    };
    use windows_sys::Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, HWND, LPARAM, LRESULT, POINT, WPARAM},
        System::{LibraryLoader::GetModuleHandleW, Registry::*},
        UI::{Shell::*, WindowsAndMessaging::*},
    };
    use winit::{
        raw_window_handle::{HasWindowHandle, RawWindowHandle},
        window::Window,
    };

    const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    const CALLBACK: u32 = WM_APP + 71;
    const HIDE_LATER: u32 = WM_APP + 72;
    const REQUEST_EXIT: u32 = WM_APP + 73;
    const SUBCLASS: usize = 0x53485452;
    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(Some(0)).collect()
    }

    struct Key(HKEY);
    impl Drop for Key {
        fn drop(&mut self) {
            unsafe {
                RegCloseKey(self.0);
            }
        }
    }
    fn key(subkey: &str, write: bool) -> io::Result<Key> {
        let mut key = ptr::null_mut();
        let status = unsafe {
            if write {
                RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    wide(subkey).as_ptr(),
                    0,
                    ptr::null(),
                    0,
                    KEY_SET_VALUE | KEY_QUERY_VALUE,
                    ptr::null(),
                    &mut key,
                    ptr::null_mut(),
                )
            } else {
                RegOpenKeyExW(
                    HKEY_CURRENT_USER,
                    wide(subkey).as_ptr(),
                    0,
                    KEY_QUERY_VALUE,
                    &mut key,
                )
            }
        };
        if status != ERROR_SUCCESS {
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        Ok(Key(key))
    }
    fn read_registration(subkey: &str, name: &str) -> io::Result<Option<String>> {
        let key = match key(subkey, false) {
            Ok(key) => key,
            Err(e) if e.raw_os_error() == Some(ERROR_FILE_NOT_FOUND as i32) => return Ok(None),
            Err(e) => return Err(e),
        };
        let mut buffer = [0u16; 1024];
        let mut bytes = std::mem::size_of_val(&buffer) as u32;
        let mut kind = 0;
        let status = unsafe {
            RegQueryValueExW(
                key.0,
                wide(name).as_ptr(),
                ptr::null(),
                &mut kind,
                buffer.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        if status != ERROR_SUCCESS {
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        if kind != REG_SZ {
            return Ok(None);
        }
        let end = buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len());
        Ok(Some(String::from_utf16_lossy(&buffer[..end])))
    }
    fn write_registration(subkey: &str, name: &str, command: Option<&str>) -> io::Result<()> {
        let key = key(subkey, true)?;
        let name = wide(name);
        let status = unsafe {
            if let Some(command) = command {
                let value = wide(command);
                RegSetValueExW(
                    key.0,
                    name.as_ptr(),
                    0,
                    REG_SZ,
                    value.as_ptr().cast(),
                    (value.len() * 2) as u32,
                )
            } else {
                RegDeleteValueW(key.0, name.as_ptr())
            }
        };
        if status != ERROR_SUCCESS && status != ERROR_FILE_NOT_FOUND {
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        Ok(())
    }
    pub fn startup_enabled(exe: &Path, dir: &Path) -> io::Result<bool> {
        Ok(
            read_registration(RUN_KEY, &super::startup_name(dir))?.as_deref()
                == Some(super::startup_command(exe, dir)?.as_str()),
        )
    }
    pub fn set_startup(exe: &Path, dir: &Path, enabled: bool) -> io::Result<()> {
        let command = enabled
            .then(|| super::startup_command(exe, dir))
            .transpose()?;
        write_registration(RUN_KEY, &super::startup_name(dir), command.as_deref())
    }

    struct State {
        hwnd: HWND,
        signal: std::sync::Arc<std::sync::Mutex<isize>>,
        available: Cell<bool>,
        attached: Cell<bool>,
        quitting: Cell<bool>,
        taskbar_created: Option<u32>,
        labels: RefCell<(String, String)>,
        icon: HICON,
    }
    impl State {
        fn notify(&self, action: u32) -> bool {
            if self.taskbar_created.is_none() {
                return false;
            }
            let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
            data.cbSize = std::mem::size_of_val(&data) as u32;
            data.hWnd = self.hwnd;
            data.uID = 1;
            data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
            data.uCallbackMessage = CALLBACK;
            data.hIcon = self.icon;
            data.szTip[..7].copy_from_slice(&wide("Shelly"));
            // Legacy callbacks intentionally avoid version-4 packed coordinates.
            unsafe { Shell_NotifyIconW(action, &data) != 0 }
        }
        fn show(&self) {
            unsafe {
                ShowWindow(
                    self.hwnd,
                    if IsIconic(self.hwnd) != 0 {
                        SW_RESTORE
                    } else {
                        SW_SHOW
                    },
                );
                SetForegroundWindow(self.hwnd);
            }
        }
    }
    pub struct Tray(Rc<State>);
    impl Tray {
        pub fn attach(window: &Window, show: &str, quit: &str) -> io::Result<Self> {
            Self::attach_inner(window, show, quit, true)
        }

        /// Keep the close/restore hook for authentication prompts, unsaved
        /// work and stdio EOF, but never register a notification-area icon.
        pub fn supervisor(window: &Window) -> io::Result<Self> {
            Self::attach_inner(window, "", "", false)
        }

        fn attach_inner(
            window: &Window,
            show: &str,
            quit: &str,
            with_icon: bool,
        ) -> io::Result<Self> {
            let RawWindowHandle::Win32(handle) =
                window.window_handle().map_err(io::Error::other)?.as_raw()
            else {
                return Err(io::Error::other("Not a Windows window"));
            };
            let hwnd = handle.hwnd.get() as HWND;
            // MAKEINTRESOURCEW(1), an integer resource identifier, not a pointer.
            #[allow(clippy::manual_dangling_ptr)]
            let icon = unsafe { LoadIconW(GetModuleHandleW(ptr::null()), 1usize as *const u16) };
            let icon = if icon.is_null() {
                unsafe { LoadIconW(ptr::null_mut(), IDI_APPLICATION) }
            } else {
                icon
            };
            let state = Rc::new(State {
                hwnd,
                signal: std::sync::Arc::new(std::sync::Mutex::new(hwnd as isize)),
                available: Cell::new(false),
                attached: Cell::new(true),
                quitting: Cell::new(false),
                taskbar_created: with_icon
                    .then(|| unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) }),
                labels: RefCell::new((show.into(), quit.into())),
                icon,
            });
            let data = Rc::into_raw(state.clone());
            if unsafe { SetWindowSubclass(hwnd, Some(window_proc), SUBCLASS, data as usize) } == 0 {
                unsafe {
                    drop(Rc::from_raw(data));
                }
                return Err(io::Error::last_os_error());
            }
            let tray = Self(state);
            if with_icon {
                tray.0.available.set(tray.0.notify(NIM_ADD));
                if !tray.0.available.get() {
                    return Err(io::Error::other("Could not add notification icon"));
                }
            }
            Ok(tray)
        }
        pub fn set_labels(&self, show: &str, quit: &str) {
            *self.0.labels.borrow_mut() = (show.into(), quit.into());
        }
        pub fn hide(&self) -> bool {
            if !self.0.available.get() {
                return false;
            }
            unsafe {
                ShowWindow(self.0.hwnd, SW_HIDE);
            }
            true
        }
        pub fn show(&self) {
            self.0.show();
        }
        pub fn take_quit(&self) -> bool {
            self.0.quitting.replace(false)
        }
        pub fn hide_after_first_frame(&self) {
            unsafe {
                PostMessageW(self.0.hwnd, HIDE_LATER, 0, 0);
            }
        }
        pub fn exit_notifier(&self) -> impl Fn() + Send + Sync + 'static {
            let signal = self.0.signal.clone();
            move || {
                let hwnd = signal.lock().unwrap();
                if *hwnd != 0 {
                    unsafe {
                        PostMessageW(*hwnd as HWND, REQUEST_EXIT, 0, 0);
                    }
                }
            }
        }
    }
    impl Drop for Tray {
        fn drop(&mut self) {
            *self.0.signal.lock().unwrap() = 0;
            if self.0.attached.replace(false) {
                self.0.notify(NIM_DELETE);
                unsafe {
                    RemoveWindowSubclass(self.0.hwnd, Some(window_proc), SUBCLASS);
                    drop(Rc::from_raw(Rc::as_ptr(&self.0)));
                }
            }
            self.0.available.set(false);
        }
    }
    unsafe extern "system" fn window_proc(
        hwnd: HWND,
        msg: u32,
        wp: WPARAM,
        lp: LPARAM,
        id: usize,
        data: usize,
    ) -> LRESULT {
        let state = unsafe { &*(data as *const State) };
        if msg == WM_NCDESTROY {
            *state.signal.lock().unwrap() = 0;
            state.notify(NIM_DELETE);
            state.attached.set(false);
            unsafe {
                RemoveWindowSubclass(hwnd, Some(window_proc), id);
                drop(Rc::from_raw(data as *const State));
            }
        } else if msg == HIDE_LATER {
            if state.available.get() {
                unsafe {
                    ShowWindow(hwnd, SW_HIDE);
                }
            }
            return 0;
        } else if msg == REQUEST_EXIT {
            state.quitting.set(true);
            // CloseRequested runs even while hidden. It restores the window if
            // unsaved work requires confirmation.
            unsafe {
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
            }
            return 0;
        } else if state.taskbar_created == Some(msg) {
            state.available.set(state.notify(NIM_ADD));
            if !state.available.get() {
                state.show();
            }
            return 0;
        } else if msg == CALLBACK && state.taskbar_created.is_some() {
            match lp as u32 {
                WM_LBUTTONUP | WM_LBUTTONDBLCLK => state.show(),
                WM_RBUTTONUP | WM_CONTEXTMENU => unsafe {
                    let menu = CreatePopupMenu();
                    if !menu.is_null() {
                        let (show, quit) = state.labels.borrow().clone();
                        AppendMenuW(menu, MF_STRING, 1, wide(&show).as_ptr());
                        AppendMenuW(menu, MF_STRING, 2, wide(&quit).as_ptr());
                        let mut point = POINT { x: 0, y: 0 };
                        GetCursorPos(&mut point);
                        SetForegroundWindow(hwnd);
                        let selected = TrackPopupMenu(
                            menu,
                            TPM_RETURNCMD | TPM_RIGHTBUTTON,
                            point.x,
                            point.y,
                            0,
                            hwnd,
                            ptr::null(),
                        );
                        DestroyMenu(menu);
                        PostMessageW(hwnd, WM_NULL, 0, 0);
                        if selected == 1 {
                            state.show();
                        }
                        if selected == 2 {
                            state.quitting.set(true);
                            state.show();
                            PostMessageW(hwnd, WM_CLOSE, 0, 0);
                        }
                    }
                },
                _ => {}
            }
            return 0;
        }
        unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn registration_round_trip_in_isolated_key() {
            let subkey = "Software\\ShellyTests";
            let name = format!("startup-{}", std::process::id());
            let command = super::super::startup_command(
                Path::new("C:\\Shelly QA\\shelly.exe"),
                Path::new("C:\\数据\\data"),
            )
            .unwrap();
            write_registration(subkey, &name, Some(&command)).unwrap();
            assert_eq!(read_registration(subkey, &name).unwrap(), Some(command));
            write_registration(subkey, &name, None).unwrap();
            assert_eq!(read_registration(subkey, &name).unwrap(), None);
        }
        #[test]
        fn login_paths_are_quoted_and_profile_names_are_stable() {
            let exe = Path::new("C:\\Program Files\\Shelly\\shelly.exe");
            assert_eq!(
                super::super::startup_command(exe, Path::new("D:\\")).unwrap(),
                "\"C:\\Program Files\\Shelly\\shelly.exe\" --background --data-dir \"D:\\\\\""
            );
            assert!(super::super::startup_command(exe, Path::new("relative")).is_err());
            assert!(super::super::startup_command(exe, Path::new("C:\\bad\"path")).is_err());
            assert_eq!(
                super::super::startup_name(Path::new("C:/Data")),
                super::super::startup_name(Path::new("c:\\data"))
            );
        }
    }
}
#[cfg(windows)]
pub use imp::*;

#[cfg(not(windows))]
mod imp {
    use super::*;
    pub fn startup_enabled(_: &Path, _: &Path) -> std::io::Result<bool> {
        Ok(false)
    }
    pub fn set_startup(_: &Path, _: &Path, _: bool) -> std::io::Result<()> {
        Err(std::io::Error::other("Windows only"))
    }
    pub struct Tray;
    impl Tray {
        pub fn attach(_: &winit::window::Window, _: &str, _: &str) -> std::io::Result<Self> {
            Err(std::io::Error::other("Windows only"))
        }
        pub fn supervisor(_: &winit::window::Window) -> std::io::Result<Self> {
            Err(std::io::Error::other("Windows only"))
        }
        pub fn set_labels(&self, _: &str, _: &str) {}
        pub fn hide(&self) -> bool {
            false
        }
        pub fn show(&self) {}
        pub fn take_quit(&self) -> bool {
            false
        }
        pub fn hide_after_first_frame(&self) {}
        pub fn exit_notifier(&self) -> impl Fn() + Send + Sync + 'static {
            || {}
        }
    }
}
#[cfg(not(windows))]
pub use imp::*;
