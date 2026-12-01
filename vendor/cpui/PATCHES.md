# Shelly Local Patches on `cpui 0.1.2`

Upstream: [`DEEIX-AI/cpui`](https://github.com/DEEIX-AI/cpui), release tag `v0.1.2`, commit `fce0789666f73f830586b4c22346923a8261608b` (verified 2026-12-01). The version comes from the vendored workspace and is also recorded in Shelly's `Cargo.lock`.

The earlier vendor snapshot was commit `195fdd1f2af5627b473857d3a0d76058f9317f37`, which already declared version 0.1.2; the old 0.1.1 label in this document was incorrect. It included the caret and IME fixes but predated the final release's contextual CJK punctuation, text caching and partial presentation changes. The remaining 23 upstream files were synchronized without changing Shelly's window extensions.

Only these five source files differ from the release, with zero-`unsafe` extensions for custom borderless desktop chrome (`NativeTitlebar`):

1. **`crates/cpui/src/app.rs`**:
   - Added `Options::decorations(bool)` (default `true`) and `Options::maximized(bool)` (default `false`).
2. **`crates/cpui/src/app/view.rs`**:
   - Forwarded `options.decorations` to `winit::window::WindowAttributes::with_decorations`.
   - On Windows, enabled `with_undecorated_shadow(true)` when `!options.decorations` (preserving Win11 rounded corners and native DWM drop shadow) and `with_taskbar_icon`.
   - Applied `FrameOutput::{minimized, maximized, inner_size}` and synced `ctx.window_maximized`.
3. **`crates/cpui/src/app/runner.rs` & `crates/cpui/src/context.rs` & `crates/cpui/src/window.rs`**:
   - Exposed `Ui::winit_window()`, `Ui::is_maximized()`, `Ui::minimize_window()`, `Ui::set_maximized()`, `Ui::toggle_maximize()`, and `Ui::request_inner_size()` so `shelly-win32` can attach its `WM_NCHITTEST` subclass handler once on window creation.
