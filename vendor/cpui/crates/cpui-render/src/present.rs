//! Presentation of finished frames to the window.

#[cfg(target_vendor = "apple")]
mod apple;
#[cfg(not(any(target_vendor = "apple", target_arch = "wasm32")))]
mod soft;
#[cfg(target_arch = "wasm32")]
mod web;

#[cfg(target_vendor = "apple")]
pub(crate) use apple::Presenter;

/// Size of the presentation buffer in physical pixels.
///
/// iOS uses the whole screen, as `inner_size` is only the safe area; the UI handles the insets.
pub(crate) fn surface_size(window: &winit::window::Window) -> winit::dpi::PhysicalSize<u32> {
    #[cfg(target_arch = "wasm32")]
    if let Some(size) = web::surface_size(window) {
        return size;
    }
    if cfg!(target_os = "ios") {
        window.outer_size()
    } else {
        window.inner_size()
    }
}
#[cfg(not(any(target_vendor = "apple", target_arch = "wasm32")))]
pub(crate) use soft::Presenter;
#[cfg(target_arch = "wasm32")]
pub(crate) use web::Presenter;
