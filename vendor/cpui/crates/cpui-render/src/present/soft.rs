//! Presentation through a `softbuffer` window buffer, released after [`RELEASE_IDLE`].
//!
//! The window system has its own copy after presenting (on Windows once GDI finishes, see
//! `flush_copies`), except on Wayland, which may read the buffer until `wl_buffer.release`.

use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Duration;

use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

use crate::Instant;
use crate::draw::canvas::{Canvas, IRect};

/// Idle time before releasing the buffer; longer than the caret blink.
const RELEASE_IDLE: Duration = Duration::from_secs(2);

pub(crate) struct Presenter {
    context: softbuffer::Context<Arc<Window>>,
    window: Arc<Window>,
    /// `0xAARRGGBB` pixels; `None` once released.
    surface: Option<softbuffer::Surface<Arc<Window>, Arc<Window>>>,
    /// At least 1, in physical pixels.
    width: u32,
    /// At least 1, in physical pixels.
    height: u32,
    /// `None` when released or never presented.
    presented: Option<Instant>,
    /// False on Wayland.
    releasable: bool,
}

impl Presenter {
    /// # Errors
    ///
    /// Fails if the `softbuffer` context or surface cannot be created.
    pub(crate) fn new(window: &Arc<Window>) -> Result<Self, String> {
        let context = softbuffer::Context::new(window.clone()).map_err(|e| e.to_string())?;
        let surface =
            softbuffer::Surface::new(&context, window.clone()).map_err(|e| e.to_string())?;
        let wayland = window
            .window_handle()
            .is_ok_and(|handle| matches!(handle.as_raw(), RawWindowHandle::Wayland(_)));
        let mut presenter = Self {
            context,
            window: window.clone(),
            surface: Some(surface),
            width: 0,
            height: 0,
            presented: None,
            releasable: !wayland,
        };
        let size = super::surface_size(window);
        presenter.resize(size.width, size.height, window.scale_factor());
        Ok(presenter)
    }

    /// Sizes below 1 become 1. A released surface picks the size up when rebuilt.
    pub(crate) fn resize(&mut self, width: u32, height: u32, _scale: f64) {
        self.width = width.max(1);
        self.height = height.max(1);
        if let Some(surface) = &mut self.surface {
            let _ = surface.resize(nonzero(self.width), nonzero(self.height));
        }
    }

    pub(crate) fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Draws into the window buffer (stride equals width) and presents it.
    ///
    /// The second argument of `paint` is the buffer's age, `None` if unknown; what it returns is
    /// unused here. Always returns
    /// `true`, even when no buffer was available, as retrying would not help.
    pub(crate) fn frame(
        &mut self,
        paint: impl FnOnce(Canvas<'_>, Option<u32>) -> Option<IRect>,
    ) -> bool {
        let (width, height) = (self.width as usize, self.height as usize);
        if self.surface.is_none() {
            let Ok(mut surface) = softbuffer::Surface::new(&self.context, self.window.clone())
            else {
                return true;
            };
            let _ = surface.resize(nonzero(self.width), nonzero(self.height));
            self.surface = Some(surface);
        }
        let Some(Ok(mut buffer)) = self.surface.as_mut().map(|s| s.buffer_mut()) else {
            return true;
        };
        // A failed resize keeps the old size, which `width` would misalign: skip.
        if buffer.len() != width * height {
            return true;
        }
        // Buffer age; 0 means unknown.
        let age = u32::from(buffer.age());
        let _ = paint(
            Canvas::new(&mut buffer[..], width, height, width),
            (age > 0).then_some(age),
        );
        let _ = buffer.present();
        flush_copies();
        self.presented = Some(Instant::now());
        true
    }

    /// When to release the idle buffer; `None` if released, never presented or not releasable.
    pub(crate) fn purgeable_at(&self) -> Option<Instant> {
        let held = self.releasable && self.surface.is_some();
        self.presented.filter(|_| held).map(|at| at + RELEASE_IDLE)
    }

    /// Releases the buffer after [`RELEASE_IDLE`].
    pub(crate) fn make_idle_purgeable(&mut self) {
        if self.purgeable_at().is_some_and(|at| Instant::now() >= at) {
            self.surface = None;
            self.presented = None;
        }
    }

    pub(crate) fn set_foreground(&mut self, _foreground: bool) {}

    /// Always 0: the system never reclaims these buffers.
    pub(crate) fn take_reclaimed(&mut self) -> u32 {
        0
    }

    /// Always false: a repaint request must present again.
    pub(crate) fn retains(&self) -> bool {
        false
    }

    /// Nothing to do; [`Self::make_idle_purgeable`] releases idle buffers.
    pub(crate) fn set_occluded(&mut self, _occluded: bool) -> bool {
        false
    }
}

/// Flushes queued GDI calls so the presenting `BitBlt` finishes before the buffer is changed.
///
/// GDI batches calls per thread, and a DIB section's pixels may only be touched after `GdiFlush`
/// (see `CreateDIBSection`).
#[cfg(windows)]
#[allow(unsafe_code)]
fn flush_copies() {
    // SAFETY: `GdiFlush` has no arguments or preconditions.
    unsafe { windows_sys::Win32::Graphics::Gdi::GdiFlush() };
}

#[cfg(not(windows))]
fn flush_copies() {}

fn nonzero(value: u32) -> NonZeroU32 {
    NonZeroU32::new(value).expect("the caller guarantees a nonzero value")
}
