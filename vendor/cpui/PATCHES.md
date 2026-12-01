# Shelly Local Patches on `cpui 0.1.2`

Upstream: [`DEEIX-AI/cpui`](https://github.com/DEEIX-AI/cpui), release tag `v0.1.2`, commit `fce0789666f73f830586b4c22346923a8261608b` (verified 2026-12-01). The version comes from the vendored workspace and is also recorded in Shelly's `Cargo.lock`.

The earlier vendor snapshot was commit `195fdd1f2af5627b473857d3a0d76058f9317f37`, which already declared version 0.1.2; the old 0.1.1 label in this document was incorrect. It included the caret and IME fixes but predated the final release's contextual CJK punctuation, text caching and partial presentation changes. The remaining 23 upstream files were synchronized without changing Shelly's window extensions.

The following local extensions contain no new `unsafe` code. The original five-file window patch remains intact; terminal pointer support adds `input.rs`, `ui.rs`, `context/pointer.rs` and an integration test.

1. **`crates/cpui/src/app.rs`**:
   - Added `Options::decorations(bool)` (default `true`) and `Options::maximized(bool)` (default `false`).
2. **`crates/cpui/src/app/view.rs`**:
   - Forwarded `options.decorations` to `winit::window::WindowAttributes::with_decorations`.
   - On Windows, enabled `with_undecorated_shadow(true)` when `!options.decorations` (preserving Win11 rounded corners and native DWM drop shadow) and `with_taskbar_icon`.
   - Applied `FrameOutput::{minimized, maximized, inner_size}` and synced `ctx.window_maximized`.
3. **`crates/cpui/src/app/runner.rs` & `crates/cpui/src/context.rs` & `crates/cpui/src/window.rs`**:
   - Exposed `Ui::winit_window()`, `Ui::is_maximized()`, `Ui::minimize_window()`, `Ui::set_maximized()`, `Ui::toggle_maximize()`, and `Ui::request_inner_size()` so `shelly-win32` can attach its `WM_NCHITTEST` subclass handler once on window creation.

4. **`crates/cpui/src/input.rs` & `crates/cpui/src/app/view.rs`**:
   - Exposed middle-button press/release/held state, secondary-button release/held state, physical `Input::modifiers`, and a per-frame `focus_lost` event. Existing primary/secondary click fields remain compatible.
   - Routed native middle/right press and release events. Clear held state and hover on window focus loss so a terminal can release reported buttons without sticking; modifier changes request a frame so Shift selection and Ctrl links react immediately.
5. **`crates/cpui/src/ui.rs` & `crates/cpui/src/context.rs` & `crates/cpui/src/context/pointer.rs`**:
   - Added opt-in `Ui::track_pointer` / `Context::pointer_tracked`. Motion over the current topmost registered widget requests a frame even if its hover id stays the same. Held middle/right motion also requests frames. No timer or continuously repainting loop is introduced.
   - Shelly enables this for terminal any-motion reporting and Ctrl link hit testing; the renderer, canvas/IME and editor drawing contracts stay unchanged.
   - Native input-state regression in `app/view.rs`; opt-in/covered-widget regression in `tests/pointer_tracking.rs`. Terminal protocol and cross-pane release tests live in Shelly's own crates.

6. **`crates/cpui/src/ui/popup.rs`**:
   - Added optional `Dialog::width` and `Dialog::padding` for Shelly's Winc-inspired categorized settings. Defaults remain 512 logical pixels and the existing theme inset; width still respects window margins.
7. **`crates/cpui/src/app/runner.rs`**:
   - Backend `Wake` events explicitly process frames for invisible tray windows, since Windows does not reliably deliver paint events while hidden. Visible windows retain normal redraw scheduling. This lets file results and authentication prompts drain while the window is hidden; there is no polling timer.
