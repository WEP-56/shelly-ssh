# Shelly Local Patches on `cpui 0.1.1`

This folder is a clean checkout of [`DEEIX-AI/cpui`](https://github.com/DEEIX-AI/cpui) (`v0.1.1`) with minimal, zero-`unsafe` extensions (~45 lines total) for custom borderless desktop chrome (`NativeTitlebar`):

1. **`crates/cpui/src/app.rs`**:
   - Added `Options::decorations(bool)` (default `true`) and `Options::maximized(bool)` (default `false`).
2. **`crates/cpui/src/app/view.rs`**:
   - Forwarded `options.decorations` to `winit::window::WindowAttributes::with_decorations`.
   - On Windows, enabled `with_undecorated_shadow(true)` when `!options.decorations` (preserving Win11 rounded corners and native DWM drop shadow) and `with_taskbar_icon`.
   - Applied `FrameOutput::{minimized, maximized, inner_size}` and synced `ctx.window_maximized`.
3. **`crates/cpui/src/app/runner.rs` & `crates/cpui/src/context.rs` & `crates/cpui/src/window.rs`**:
   - Exposed `Ui::winit_window()`, `Ui::is_maximized()`, `Ui::minimize_window()`, `Ui::set_maximized()`, `Ui::toggle_maximize()`, and `Ui::request_inner_size()` so `shelly-win32` can attach its `WM_NCHITTEST` subclass handler once on window creation.
