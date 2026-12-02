//! Windows 无边框顶栏原生交互层（提取并适配自 `example/Winc/crates/winc-app/src/windows/touch.rs`）。
//!
//! 非 Windows 平台自动退化为空实现，保证上层 `shelly-app` 无需编写平台条件编译分支。

use cpui_render::Rect;
pub mod clipboard;
pub mod desktop;
pub mod updates;

/// 窗口顶栏与边框的原生命中测试区域（单位：系统逻辑像素，客户区坐标）。
#[derive(Debug, Clone, Default)]
pub struct WindowHitTest {
    /// 一体化顶栏高度（例如 Windows 下 38.0 逻辑像素）。
    pub caption_height: f32,
    /// 四周可拖拽调整窗口大小的边框厚度（例如 5.0 逻辑像素；最大化时自动忽略）。
    pub resize_border: f32,
    /// 相邻交互控件之间的保护间距（防止在按钮缝隙快速连点误触发标题栏双击最大化）。
    pub control_gap: f32,
    /// 顶栏内需要接收鼠标点击/悬停的客户区控件矩形列表（按钮、会话标签栏等）。
    pub client: Vec<Rect>,
}

/// 判断横坐标 `x` 是否落在某个交互控件所在的垂直列范围内。
pub fn in_control_column(controls: &[Rect], gap: f32, x: f32) -> bool {
    controls
        .iter()
        .any(|r| x >= r.x - gap && x < r.right() + gap)
}

#[cfg(windows)]
mod imp {
    #![allow(unsafe_code)]

    use std::sync::{Arc, Mutex};

    use cpui_render::Rect;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
    use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
    use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
    use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CS_DBLCLKS, DefWindowProcW, EnableMenuItem, GCL_STYLE, GetClassLongW, GetClientRect,
        GetMessageExtraInfo, GetSystemMenu, GetSystemMetrics, HTBOTTOM, HTBOTTOMLEFT,
        HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT,
        IsZoomed, MF_BYCOMMAND, MF_ENABLED, MF_GRAYED, PostMessageW, SC_MAXIMIZE, SC_MINIMIZE,
        SC_MOVE, SC_RESTORE, SC_SIZE, SM_MENUDROPALIGNMENT, SetClassLongW, TPM_LEFTALIGN,
        TPM_RETURNCMD, TPM_RIGHTALIGN, TPM_RIGHTBUTTON, TrackPopupMenu, WM_LBUTTONDBLCLK,
        WM_LBUTTONDOWN, WM_MBUTTONDBLCLK, WM_MBUTTONDOWN, WM_NCDESTROY, WM_NCHITTEST,
        WM_NCLBUTTONDBLCLK, WM_NCLBUTTONDOWN, WM_NCRBUTTONUP, WM_RBUTTONDBLCLK, WM_RBUTTONDOWN,
        WM_SYSCOMMAND, WM_XBUTTONDBLCLK, WM_XBUTTONDOWN,
    };
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use winit::window::Window;

    use super::{WindowHitTest, in_control_column};

    impl WindowHitTest {
        pub fn hit(&self, x: f32, y: f32, width: f32, height: f32, maximized: bool) -> u32 {
            if !Rect::new(0.0, 0.0, width, height).contains(x, y) {
                return HTCLIENT;
            }
            let edge = self.resize_border;
            if edge > 0.0 && !maximized {
                let (left, right) = (x < edge, x >= width - edge);
                let (top, bottom) = (y < edge, y >= height - edge);
                let hit = match (top, bottom, left, right) {
                    (true, _, true, _) => HTTOPLEFT,
                    (true, _, _, true) => HTTOPRIGHT,
                    (_, true, true, _) => HTBOTTOMLEFT,
                    (_, true, _, true) => HTBOTTOMRIGHT,
                    (true, ..) => HTTOP,
                    (_, true, ..) => HTBOTTOM,
                    (_, _, true, _) => HTLEFT,
                    (_, _, _, true) => HTRIGHT,
                    _ => HTCLIENT,
                };
                if hit != HTCLIENT {
                    return hit;
                }
            }
            if y < self.caption_height && !self.client.iter().any(|r| r.contains(x, y)) {
                HTCAPTION
            } else {
                HTCLIENT
            }
        }

        pub fn double_click_zooms(&self, x: f32) -> bool {
            !in_control_column(&self.client, self.control_gap, x)
        }
    }

    fn client_point(hwnd: HWND, lparam: LPARAM) -> Option<[f32; 4]> {
        let mut point = POINT {
            x: lparam as i16 as i32,
            y: (lparam >> 16) as i16 as i32,
        };
        let mut bounds = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        // SAFETY: `hwnd` belongs to the live subclassed window; stack pointers are valid.
        if unsafe { ScreenToClient(hwnd, &mut point) == 0 || GetClientRect(hwnd, &mut bounds) == 0 }
        {
            return None;
        }
        // SAFETY: `hwnd` is valid and `GetDpiForWindow` takes no pointers.
        let scale = unsafe { GetDpiForWindow(hwnd) }.max(96) as f32 / 96.0;
        Some([point.x, point.y, bounds.right, bounds.bottom].map(|v| v as f32 / scale))
    }

    fn show_window_menu(hwnd: HWND, lparam: LPARAM) {
        // SAFETY: Queries the system menu of `hwnd` without holding any Rust mutex lock.
        unsafe {
            let menu = GetSystemMenu(hwnd, 0);
            if menu.is_null() {
                return;
            }
            let maximized = IsZoomed(hwnd) != 0;
            let state = |enabled: bool| MF_BYCOMMAND | if enabled { MF_ENABLED } else { MF_GRAYED };
            EnableMenuItem(menu, SC_RESTORE, state(maximized));
            EnableMenuItem(menu, SC_MOVE, state(!maximized));
            EnableMenuItem(menu, SC_SIZE, state(!maximized));
            EnableMenuItem(menu, SC_MAXIMIZE, state(!maximized));
            EnableMenuItem(menu, SC_MINIMIZE, state(true));
            let align = if GetSystemMetrics(SM_MENUDROPALIGNMENT) == 0 {
                TPM_LEFTALIGN
            } else {
                TPM_RIGHTALIGN
            };
            let (x, y) = (lparam as i16 as i32, (lparam >> 16) as i32);
            let flags = TPM_RETURNCMD | TPM_RIGHTBUTTON | align;
            let command = TrackPopupMenu(menu, flags, x, y, 0, hwnd, std::ptr::null());
            if command != 0 {
                PostMessageW(hwnd, WM_SYSCOMMAND, command as usize, 0);
            }
        }
    }

    /// 绑定在 Win32 窗口上的命中测试句柄。
    pub struct WindowInput(Arc<Mutex<WindowHitTest>>);

    impl WindowInput {
        /// 为无边框 `window` 安装 Win32 `WM_NCHITTEST` 子类回调。
        pub fn attach(window: &Window) -> Option<Self> {
            let RawWindowHandle::Win32(handle) = window.window_handle().ok()?.as_raw() else {
                return None;
            };
            let state = Arc::new(Mutex::new(WindowHitTest::default()));
            let data = Arc::into_raw(state.clone());
            let hwnd = handle.hwnd.get() as HWND;
            // SAFETY: `hwnd` is owned by the current UI thread; `data` is freed once in `WM_NCDESTROY`.
            if unsafe { SetWindowSubclass(hwnd, Some(window_proc), 1, data as usize) } == 0 {
                // SAFETY: Subclass installation failed, reclaim leaked Arc.
                drop(unsafe { Arc::from_raw(data) });
                return None;
            }
            // Enable `CS_DBLCLKS` so double-clicking the custom caption toggles maximize natively.
            // SAFETY: Modifies style bits of our window class on the UI thread.
            unsafe {
                SetClassLongW(
                    hwnd,
                    GCL_STYLE,
                    (GetClassLongW(hwnd, GCL_STYLE) | CS_DBLCLKS) as i32,
                );
            }
            Some(Self(state))
        }

        /// 每帧布局后更新顶栏交互控件矩形。
        pub fn update(&self, hit: WindowHitTest) {
            if let Ok(mut state) = self.0.lock() {
                *state = hit;
            }
        }
    }

    fn promoted_from_touch() -> bool {
        const SIGNATURE_MASK: u32 = 0xFFFF_FF00;
        const PROMOTED: u32 = 0xFF51_5700;
        // SAFETY: Thread-local message metadata query with no arguments.
        let info = unsafe { GetMessageExtraInfo() } as u32;
        info & SIGNATURE_MASK == PROMOTED
    }

    unsafe extern "system" fn window_proc(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        id: usize,
        data: usize,
    ) -> LRESULT {
        let caption = wparam == HTCAPTION as usize;
        // SAFETY: Valid until `WM_NCDESTROY` removes the subclass.
        let state = unsafe { &*(data as *const Mutex<WindowHitTest>) };
        let zooms = |x: f32| state.lock().is_ok_and(|hit| hit.double_click_zooms(x));
        let beside_control = message == WM_NCLBUTTONDBLCLK
            && caption
            && client_point(hwnd, lparam).is_some_and(|[x, ..]| !zooms(x));
        let message = if beside_control {
            WM_NCLBUTTONDOWN
        } else {
            message
        };
        if message == WM_NCRBUTTONUP && caption {
            show_window_menu(hwnd, lparam);
            return 0;
        }
        // SAFETY: `IsZoomed` reads window state without pointers.
        let maximized = || unsafe { IsZoomed(hwnd) } != 0;
        if message == WM_NCLBUTTONDOWN && caption && (promoted_from_touch() || maximized()) {
            // SAFETY: Forwards original parameters directly to `DefWindowProcW`.
            return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
        }
        if message == WM_NCDESTROY {
            // SAFETY: Subclass is removed first, then the single transferred `Arc` is dropped once.
            unsafe {
                RemoveWindowSubclass(hwnd, Some(window_proc), id);
                drop(Arc::from_raw(data as *const Mutex<WindowHitTest>));
            }
        } else if message == WM_NCHITTEST {
            // SAFETY: Calls next handler in the subclass chain.
            let original = unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
            if original != HTCLIENT as isize {
                return original;
            }
            let Some([x, y, width, height]) = client_point(hwnd, lparam) else {
                return original;
            };
            if let Ok(hit) = state.lock() {
                return hit.hit(x, y, width, height, maximized()) as isize;
            }
            return original;
        }
        let message = match message {
            WM_LBUTTONDBLCLK => WM_LBUTTONDOWN,
            WM_MBUTTONDBLCLK => WM_MBUTTONDOWN,
            WM_RBUTTONDBLCLK => WM_RBUTTONDOWN,
            WM_XBUTTONDBLCLK => WM_XBUTTONDOWN,
            other => other,
        };
        // SAFETY: Forwards message along the subclass chain.
        unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
    }

    /// 从终端启动 GUI 程序时挂回父控制台，方便查看调试输出。
    pub fn attach_parent_console() {
        // SAFETY: Attaches to parent console if one exists; harmlessly fails when launched from Explorer.
        unsafe {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::WindowHitTest;
    use winit::window::Window;

    pub struct WindowInput;

    impl WindowInput {
        pub fn attach(_window: &Window) -> Option<Self> {
            Some(Self)
        }

        pub fn update(&self, _hit: WindowHitTest) {}
    }

    pub fn attach_parent_console() {}
}

pub use imp::{WindowInput, attach_parent_console};

#[cfg(test)]
mod tests {
    use super::in_control_column;
    use cpui_render::Rect;

    #[test]
    fn control_column_guards_nearby_gaps() {
        let rects = [Rect::new(10.0, 4.0, 28.0, 28.0)];
        assert!(in_control_column(&rects, 4.0, 8.0));
        assert!(in_control_column(&rects, 4.0, 25.0));
        assert!(!in_control_column(&rects, 4.0, 45.0));
    }
}
