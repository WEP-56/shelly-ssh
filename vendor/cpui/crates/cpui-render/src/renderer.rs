//! The renderer and frame drawing.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use winit::window::Window;

use crate::cache::StrokeCache;
use crate::draw::canvas::{Canvas, IRect, Scratch, Wall, unblend};
use crate::draw::frame::Pending;
use crate::parallel;
use crate::present::{self, Presenter};
use crate::region::Region;
use crate::text::Metrics;
use crate::text::font::Fonts;
use crate::text::glyphs::GlyphCache;
use crate::text::line::{Direction, TextCluster};
use crate::wallpaper::{Map, Wallpaper};
use crate::{Color, Covered, Error, Font, FontSet, Frame, Rect};

/// Holds the fonts, glyph cache and presentation target, and draws whole frames.
pub struct Renderer {
    pub(crate) target: Target,
    /// May be shared by the windows of one thread.
    /// The fonts and glyph cache, which other renderers may share.
    pub(crate) fonts: FontSystem,
    pub(crate) strokes: StrokeCache,
    scratch: Scratch,
    /// See [`gamma_for`].
    pub(crate) gamma: [u8; 256],
    pub(crate) dark: bool,
    /// The system scale factor times [`Self::zoom`]; see [`Self::resize`] and [`Self::set_zoom`].
    pub(crate) scale: f32,
    zoom: f32,
    /// `0xAARRGGBB`.
    pub(crate) background: u32,
    /// See [`Self::cover_next_frame`].
    pub(crate) cover: Option<Rect>,
    /// Physical pixels; see [`Self::base_next_frame`].
    pub(crate) base: Vec<(IRect, u32)>,
    pending: Pending,
    /// 0 chooses automatically.
    threads: usize,
    /// Declared damage in physical pixels; `None` means the whole frame.
    damage: Option<Region>,
    /// Areas changed by recent frames, `[0]` the last; `None` means everything. Buffers rotate, so
    /// a redraw must catch up on them.
    history: [Option<Region>; HISTORY],
    /// The next frame must be redrawn whole.
    stale: bool,
    /// See [`Self::set_wallpaper`]; windows may share one.
    wallpaper: Option<Arc<Wallpaper>>,
    /// Image columns and rows of the canvas, and the image area and scale they were made for.
    wall_map: Map,
    wall_span: (IRect, f32),
    /// Buffers reused every frame: base rectangles as image tints, and one row.
    wall_rects: Vec<(IRect, u32)>,
    row: Vec<u32>,
}

/// The loaded fonts and their glyph cache, which measure text and which renderers draw with.
///
/// It exists apart from any window, so text can be measured before one is created, as when a
/// window's size is counted in character cells. Renderers given the same one
/// ([`Renderer::with_font_system`]) share a single copy of the fonts and the rasterized glyphs.
/// A clone is another handle to the same fonts. It stays on the thread that created it.
///
/// # Examples
///
/// ```
/// use cpui_render::{Color, Font, FontSet, FontSystem, Renderer};
///
/// # fn main() -> Result<(), cpui_render::Error> {
/// let fonts = FontSystem::new(&FontSet::default())?;
/// // A window for 80 columns and 24 rows of 13 pixel text.
/// let cell = fonts.metrics(Font::mono(13.0));
/// let size = (80.0 * cell.cell, 24.0 * (cell.ascent + cell.descent));
///
/// let mut renderer = Renderer::offscreen(size.0, size.1, 1.0, Color::hex(0xffffff))?;
/// renderer.set_font_system(fonts.clone());
/// assert_eq!(renderer.font_system().metrics(Font::mono(13.0)).cell, cell.cell);
/// # Ok(())
/// # }
/// ```
#[derive(Clone)]
pub struct FontSystem(pub(crate) Rc<RefCell<GlyphCache>>);

impl FontSystem {
    /// Loads the fonts and weights in `fonts`; [`FontSet::default`] uses the platform's.
    ///
    /// # Errors
    ///
    /// When no usable font is found. Configured fonts that are missing are skipped, not an
    /// error.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{FontSet, FontSpec, FontSystem};
    ///
    /// # fn main() -> Result<(), cpui_render::Error> {
    /// let mut set = FontSet::default();
    /// set.mono = vec![FontSpec::Name("Menlo".into())];
    /// let fonts = FontSystem::new(&set)?;
    /// # let _ = fonts;
    /// # Ok(())
    /// # }
    /// ```
    pub fn new(fonts: &FontSet) -> Result<FontSystem, Error> {
        let glyphs = GlyphCache::new(Fonts::load(fonts)?);
        Ok(FontSystem(Rc::new(RefCell::new(glyphs))))
    }

    /// Returns the metrics of `font`, in logical pixels.
    ///
    /// A monospaced cell width is the advance of `0`. Italic text has the same metrics.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{Font, FontSet, FontSystem};
    ///
    /// # fn main() -> Result<(), cpui_render::Error> {
    /// let fonts = FontSystem::new(&FontSet::default())?;
    /// let metrics = fonts.metrics(Font::ui(14.0));
    /// assert!(metrics.ascent + metrics.descent > 14.0 * 0.8);
    /// # Ok(())
    /// # }
    /// ```
    pub fn metrics(&self, font: Font) -> Metrics {
        self.0.borrow().metrics(font.kind, font.size)
    }

    /// Returns a number that changes whenever the fonts change, through
    /// [`Renderer::set_fonts`]. Font systems not shared never have the same one. A cache of
    /// measurements is valid while it stays the same.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{Color, FontSet, Renderer};
    ///
    /// # fn main() -> Result<(), cpui_render::Error> {
    /// let mut renderer = Renderer::offscreen(200.0, 100.0, 1.0, Color::hex(0xffffff))?;
    /// let before = renderer.font_system().revision();
    /// renderer.set_fonts(&FontSet::default())?;
    /// assert_ne!(renderer.font_system().revision(), before);
    /// # Ok(())
    /// # }
    /// ```
    pub fn revision(&self) -> u64 {
        self.0.borrow().revision
    }

    /// Returns the width of `text` in logical pixels, the same as [`Frame::measure`].
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{Font, FontSet, FontSystem};
    ///
    /// # fn main() -> Result<(), cpui_render::Error> {
    /// let fonts = FontSystem::new(&FontSet::default())?;
    /// let font = Font::ui(14.0);
    /// assert!(fonts.measure(font, "wider") > fonts.measure(font, "wide"));
    /// # Ok(())
    /// # }
    /// ```
    pub fn measure(&self, font: Font, text: &str) -> f32 {
        let (kind, style, size) = font.parts();
        self.0.borrow_mut().measure(kind, style, size, text)
    }

    /// Passes the clusters of `text`, shaped as one line of a paragraph with direction `dir`,
    /// to `each`, from left to right; see [`TextCluster`].
    ///
    /// A grid of cells gives each cluster the cells its width needs, and draws it with
    /// [`Frame::cell_text`].
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{Direction, Font, FontSet, FontSystem};
    ///
    /// # fn main() -> Result<(), cpui_render::Error> {
    /// let fonts = FontSystem::new(&FontSet::default())?;
    /// let font = Font::mono(14.0);
    /// let cell = fonts.metrics(font).cell;
    /// let mut columns = 0;
    /// fonts.clusters(font, "ab", Direction::Ltr, |cluster| {
    ///     columns += (cluster.width / cell).round().max(1.0) as usize;
    /// });
    /// assert_eq!(columns, 2);
    /// # Ok(())
    /// # }
    /// ```
    pub fn clusters(&self, font: Font, text: &str, dir: Direction, each: impl FnMut(TextCluster)) {
        self.0.borrow_mut().clusters(font.parts(), text, dir, each);
    }

    /// Returns the caret x before byte `index`, as [`Frame::caret_x`] does, for layout before
    /// drawing.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{Direction, Font, FontSet, FontSystem};
    ///
    /// # fn main() -> Result<(), cpui_render::Error> {
    /// let fonts = FontSystem::new(&FontSet::default())?;
    /// let font = Font::ui(14.0);
    /// let end = fonts.caret_x(font, "abc", Direction::Ltr, 3);
    /// assert!((end - fonts.measure(font, "abc")).abs() < 0.5);
    /// # Ok(())
    /// # }
    /// ```
    pub fn caret_x(&self, font: Font, text: &str, dir: Direction, index: usize) -> f32 {
        let (kind, style, size) = font.parts();
        self.0.borrow_mut().caret_x(kind, style, size, text, dir, index)
    }

    /// Returns the byte index whose caret is nearest `x`, as [`Frame::index_at`] does, for hit
    /// testing before drawing.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{Direction, Font, FontSet, FontSystem};
    ///
    /// # fn main() -> Result<(), cpui_render::Error> {
    /// let fonts = FontSystem::new(&FontSet::default())?;
    /// let font = Font::ui(14.0);
    /// assert_eq!(fonts.index_at(font, "abc", Direction::Ltr, 0.0), 0);
    /// assert_eq!(fonts.index_at(font, "abc", Direction::Ltr, 1000.0), 3);
    /// # Ok(())
    /// # }
    /// ```
    pub fn index_at(&self, font: Font, text: &str, dir: Direction, x: f32) -> usize {
        let (kind, style, size) = font.parts();
        self.0.borrow_mut().index_at(kind, style, size, text, dir, x)
    }

    /// Passes the left and right edge of each stretch of the selected bytes `range` to `span`,
    /// as [`Frame::selection_spans`] does, for layout before drawing.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{Direction, Font, FontSet, FontSystem};
    ///
    /// # fn main() -> Result<(), cpui_render::Error> {
    /// let fonts = FontSystem::new(&FontSet::default())?;
    /// let mut width = 0.0;
    /// fonts.selection_spans(Font::ui(14.0), "abc", Direction::Ltr, 0..2, |left, right| {
    ///     width += right - left;
    /// });
    /// assert!(width > 0.0);
    /// # Ok(())
    /// # }
    /// ```
    pub fn selection_spans(
        &self,
        font: Font,
        text: &str,
        dir: Direction,
        range: std::ops::Range<usize>,
        span: impl FnMut(f32, f32),
    ) {
        let (kind, style, size) = font.parts();
        self.0.borrow_mut().spans(kind, style, size, text, dir, range, span);
    }
}

/// At least the number of presentation buffers.
const HISTORY: usize = 4;

/// Damage reaching this many tenths of the window redraws it whole.
const PARTIAL_LIMIT: i64 = 6;

/// Smallest redrawn area, in physical pixels, that uses helper threads.
const PARALLEL_PIXELS: usize = 1 << 21;

pub(crate) enum Target {
    Window(Arc<Window>, Presenter),
    Image(Images),
}

/// Offscreen images, used in turn.
pub(crate) struct Images {
    images: Vec<Snapshot>,
    last: usize,
    /// Frame serial last drawn into each image; 0 means never.
    pub(crate) drawn: Vec<u64>,
    pub(crate) serial: u64,
}

/// A frame rendered offscreen; each pixel is `0xAARRGGBB`.
///
/// # Examples
///
/// ```
/// use cpui_render::{Color, Rect, Renderer};
///
/// let Ok(mut renderer) = Renderer::offscreen(4.0, 2.0, 1.0, Color::hex(0xffffff)) else {
///     return;
/// };
/// renderer.draw(|frame| frame.rect(Rect::new(0.0, 0.0, 2.0, 2.0), Color::hex(0xff0000)));
/// let snapshot = renderer.snapshot().unwrap();
/// assert_eq!((snapshot.width, snapshot.height), (4, 2));
/// assert_eq!(snapshot.pixels[0] & 0x00ff_ffff, 0xff0000);
/// assert_eq!(snapshot.pixels[3] & 0x00ff_ffff, 0xffffff);
/// ```
pub struct Snapshot {
    /// The pixel data in row-major order.
    pub pixels: Vec<u32>,
    /// The width in physical pixels.
    pub width: u32,
    /// The height in physical pixels.
    pub height: u32,
}

/// Whether the Rec. 709 luminance is below 0.5.
fn is_dark(background: Color) -> bool {
    0.2126 * background.r + 0.7152 * background.g + 0.0722 * background.b < 0.5
}

/// Coverage table: a higher exponent thickens text, more so on dark backgrounds.
fn gamma_for(background: Color) -> [u8; 256] {
    let exponent = if is_dark(background) { 1.25 } else { 1.1 };

    std::array::from_fn(|i| {
        let coverage = i as f32 / 255.0;
        ((1.0 - (1.0 - coverage).powf(exponent)) * 255.0 + 0.5) as u8
    })
}

impl Renderer {
    /// Creates a renderer presenting to `window`, with the fonts and weights in `fonts`;
    /// [`FontSet::default`] uses the platform's.
    ///
    /// # Errors
    ///
    /// When no usable font is found or the platform's presentation buffer cannot be created.
    /// Configured fonts that are missing are skipped, not an error.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # fn create(window: std::sync::Arc<winit::window::Window>) -> Result<(), cpui_render::Error> {
    /// use cpui_render::{Color, FontSet, FontSpec, FontWeight, FontWeights, Renderer};
    ///
    /// let mut fonts = FontSet::default();
    /// fonts.mono = vec![FontSpec::Name("Menlo".into())];
    /// fonts.weights = FontWeights::uniform(FontWeight(450));
    /// let renderer = Renderer::new(window, Color::hex(0xffffff), &fonts)?;
    /// # let _ = renderer;
    /// # Ok(())
    /// # }
    /// ```
    pub fn new(window: Arc<Window>, background: Color, fonts: &FontSet) -> Result<Renderer, Error> {
        Self::with_font_system(window, background, FontSystem::new(fonts)?)
    }

    /// Replaces the fonts with `fonts`, dropping cached glyphs, advances, metrics and lines, and
    /// redraws the whole next frame.
    ///
    /// Renderers sharing the fonts ([`Self::font_system`]) change with it; call
    /// [`Self::invalidate`] on them.
    ///
    /// # Errors
    ///
    /// When no usable font is found; the fonts are then kept.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{Color, FontSet, FontWeight, FontWeights, Renderer};
    ///
    /// # fn main() -> Result<(), cpui_render::Error> {
    /// let mut renderer = Renderer::offscreen(200.0, 100.0, 1.0, Color::hex(0xffffff))?;
    /// let mut fonts = FontSet::default();
    /// fonts.weights = FontWeights::uniform(FontWeight(600));
    /// renderer.set_fonts(&fonts)?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn set_fonts(&mut self, fonts: &FontSet) -> Result<(), Error> {
        let fonts = Fonts::load(fonts)?;
        self.fonts.0.borrow_mut().set_fonts(fonts);
        self.stale = true;
        Ok(())
    }

    /// Like [`Self::new`], with fonts already loaded: those measured with before the window
    /// existed, or another renderer's ([`Self::font_system`]).
    ///
    /// # Errors
    ///
    /// When the platform's presentation buffer cannot be created.
    pub fn with_font_system(
        window: Arc<Window>,
        background: Color,
        fonts: FontSystem,
    ) -> Result<Renderer, Error> {
        let presenter = Presenter::new(&window).map_err(Error::Surface)?;
        let scale = window.scale_factor() as f32;
        Ok(Self::with_target(
            Target::Window(window, presenter),
            fonts,
            scale,
            background,
        ))
    }

    /// Returns the fonts and glyph cache: what measures text outside a frame, and what a
    /// renderer created later may share ([`Self::with_font_system`], given a clone).
    pub fn font_system(&self) -> &FontSystem {
        &self.fonts
    }

    /// Switches to the fonts and glyph cache in `fonts`.
    pub fn set_font_system(&mut self, fonts: FontSystem) {
        self.fonts = fonts;
        self.stale = true;
    }

    /// Creates a renderer drawing into memory: `width` × `height` logical pixels at `scale`,
    /// with the default fonts.
    ///
    /// # Errors
    ///
    /// When no usable font is found.
    pub fn offscreen(
        width: f32,
        height: f32,
        scale: f32,
        background: Color,
    ) -> Result<Renderer, Error> {
        Self::offscreen_with(width, height, scale, background, &FontSet::default())
    }

    /// Like [`Self::offscreen`], with the fonts and weights in `fonts`.
    ///
    /// # Errors
    ///
    /// When no usable font is found.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{Color, Font, FontSet, FontSpec, FontStack, Renderer};
    ///
    /// # fn main() -> Result<(), cpui_render::Error> {
    /// let mut fonts = FontSet::default();
    /// let terminal = fonts.add(FontStack::monospaced(vec![FontSpec::Name("Menlo".into())]));
    /// let mut renderer = Renderer::offscreen_with(200.0, 100.0, 2.0, Color::hex(0), &fonts)?;
    /// renderer.draw(|frame| {
    ///     let clip = frame.bounds();
    ///     frame.text(Font::new(terminal, 13.0), (4.0, 20.0), "$ ls", Color::hex(0xffffff), clip);
    /// });
    /// # Ok(())
    /// # }
    /// ```
    pub fn offscreen_with(
        width: f32,
        height: f32,
        scale: f32,
        background: Color,
        fonts: &FontSet,
    ) -> Result<Renderer, Error> {
        let (w, h) = ((width * scale) as u32, (height * scale) as u32);
        let target = Target::Image(Images {
            images: vec![Snapshot {
                pixels: vec![0; (w * h) as usize],
                width: w,
                height: h,
            }],
            last: 0,
            drawn: vec![0],
            serial: 0,
        });
        let fonts = FontSystem::new(fonts)?;
        Ok(Self::with_target(target, fonts, scale, background))
    }

    fn with_target(target: Target, fonts: FontSystem, scale: f32, background: Color) -> Renderer {
        Renderer {
            target,
            fonts,
            strokes: StrokeCache::new(),
            scratch: Scratch::default(),
            gamma: gamma_for(background),
            dark: is_dark(background),
            scale,
            zoom: 1.0,
            background: background.argb(),
            cover: None,
            base: Vec::new(),
            pending: Pending::default(),
            threads: 0,
            damage: None,
            history: [None; HISTORY],
            stale: true,
            wallpaper: None,
            wall_map: (Vec::new(), Vec::new()),
            wall_span: (IRect::new(0, 0, 0, 0), 0.0),
            wall_rects: Vec::new(),
            row: Vec::new(),
        }
    }

    /// Rotates `buffers` offscreen images, imitating a window's buffers.
    #[doc(hidden)]
    #[must_use]
    pub fn with_buffers(mut self, buffers: usize) -> Renderer {
        if let Target::Image(images) = &mut self.target {
            let first = &images.images[0];
            let blank = Snapshot {
                pixels: vec![0; first.pixels.len()],
                width: first.width,
                height: first.height,
            };
            images.images.resize_with(buffers.max(1), || Snapshot {
                pixels: blank.pixels.clone(),
                ..blank
            });
            images.drawn = vec![0; images.images.len()];
        }
        self
    }

    /// Returns the last completed offscreen frame, or `None` for a window.
    pub fn snapshot(&self) -> Option<&Snapshot> {
        match &self.target {
            Target::Window(..) => None,
            Target::Image(images) => Some(&images.images[images.last]),
        }
    }

    /// Sets the background color and the matching coverage table.
    pub fn set_background(&mut self, background: Color) {
        self.stale |= self.background != background.argb();
        self.background = background.argb();
        self.gamma = gamma_for(background);
        self.dark = is_dark(background);
    }

    /// Returns the scale factor: physical pixels per logical pixel, including the zoom.
    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// Sets the zoom (1 for none), scaling everything drawn.
    ///
    /// The window keeps its physical size, so its logical size shrinks or grows. Glyphs are
    /// rasterized at the new size and stay sharp.
    pub fn set_zoom(&mut self, zoom: f32) {
        let zoom = if zoom.is_finite() && zoom > 0.0 {
            zoom
        } else {
            1.0
        };
        self.stale |= zoom != self.zoom;
        self.scale = self.scale / self.zoom * zoom;
        self.zoom = zoom;
    }

    /// Sets or removes the window background image.
    ///
    /// It shows through the background, the base layer ([`Self::base_next_frame`]) and what a
    /// frame fills as a surface ([`Frame::surface`]); everything else draws over it as usual.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::sync::Arc;
    ///
    /// use cpui_render::{Color, Rect, Renderer, Wallpaper, WallpaperFit};
    ///
    /// # fn main() -> Result<(), cpui_render::Error> {
    /// let mut renderer = Renderer::offscreen(200.0, 100.0, 1.0, Color::hex(0xffffff))?;
    /// let rgba = [255, 0, 0, 255, 0, 0, 255, 255];
    /// let image = Wallpaper::new(2, 1, &rgba, 0.2, WallpaperFit::Fill).map(Arc::new);
    /// renderer.set_wallpaper(image);
    /// renderer.draw(|frame| {
    ///     // A pane of the window shows the image; the card on it does not.
    ///     frame.surface(Rect::new(0.0, 0.0, 60.0, 100.0), Color::hex(0xf4f4f5));
    ///     frame.rounded(Rect::new(80.0, 20.0, 100.0, 60.0), 8.0, Color::hex(0xffffff));
    /// });
    /// # Ok(())
    /// # }
    /// ```
    pub fn set_wallpaper(&mut self, wallpaper: Option<Arc<Wallpaper>>) {
        self.wallpaper = wallpaper;
        self.wall_map.0.clear();
        self.stale = true;
    }

    /// Returns the background image, if any.
    pub fn wallpaper(&self) -> Option<&Arc<Wallpaper>> {
        self.wallpaper.as_ref()
    }

    /// Draws with `threads` threads: 1 disables parallelism, 0 (default) decides by area.
    #[doc(hidden)]
    #[must_use]
    pub fn with_threads(mut self, threads: usize) -> Renderer {
        self.threads = threads;
        self
    }

    /// Hints glyph outlines or not, whatever the platform's default; call before drawing text.
    #[doc(hidden)]
    #[must_use]
    pub fn with_hinting(self, hinting: bool) -> Renderer {
        self.fonts.0.borrow_mut().hinting = hinting;
        self
    }

    /// Redraws the whole next frame, ignoring the declared damage.
    pub fn invalidate(&mut self) {
        self.stale = true;
    }

    /// Updates the size and scale factor; call when either changes. Does nothing offscreen.
    pub fn resize(&mut self) {
        let Target::Window(window, presenter) = &mut self.target else {
            return;
        };
        let size = present::surface_size(window);
        let scale = window.scale_factor();

        let before = (presenter.size(), self.scale);
        self.scale = scale as f32 * self.zoom;
        // The buffer's pixel density follows the display, not the zoom.
        presenter.resize(size.width, size.height, scale);
        self.stale |= (presenter.size(), self.scale) != before;
    }

    /// Returns when to call [`Self::make_idle_purgeable`], or `None` once done or offscreen.
    ///
    /// Drawing may stop before then, so schedule a wake-up.
    pub fn purgeable_at(&self) -> Option<crate::Instant> {
        match &self.target {
            Target::Window(_, presenter) => presenter.purgeable_at(),
            _ => None,
        }
    }

    /// Marks all but the displayed buffer purgeable on Apple platforms, and elsewhere releases the
    /// window buffers (except Wayland) until the next frame.
    ///
    /// Does nothing until enough time has passed since the last frame.
    pub fn make_idle_purgeable(&mut self) {
        if let Target::Window(_, presenter) = &mut self.target {
            presenter.make_idle_purgeable();
        }
    }

    /// Returns and resets the count of presentation buffers whose content the system reclaimed
    /// while purgeable; always 0 except on Apple platforms.
    pub fn take_reclaimed(&mut self) -> u32 {
        match &mut self.target {
            Target::Window(_, presenter) => presenter.take_reclaimed(),
            Target::Image(_) => 0,
        }
    }

    /// Sets whether the window is in the foreground (focused and not fully covered).
    ///
    /// On Apple platforms, going to the background marks idle buffers purgeable at once.
    pub fn set_foreground(&mut self, foreground: bool) {
        if let Target::Window(_, presenter) = &mut self.target {
            presenter.set_foreground(foreground);
        }
    }

    /// Sets whether the window is fully invisible (covered, minimized, or on another desktop).
    ///
    /// Apple platforms then make the displayed buffer purgeable too. Do not draw while invisible,
    /// and redraw as soon as it is visible, as the content may be gone. Does nothing offscreen.
    pub fn set_occluded(&mut self, occluded: bool) {
        if let Target::Window(_, presenter) = &mut self.target {
            self.stale |= presenter.set_occluded(occluded);
        }
    }

    /// Returns the size of the window or offscreen image in logical pixels.
    pub fn logical_size(&self) -> (f32, f32) {
        let (w, h) = match &self.target {
            Target::Window(_, presenter) => presenter.size(),
            Target::Image(images) => (images.images[0].width, images.images[0].height),
        };
        (w as f32 / self.scale, h as f32 / self.scale)
    }

    /// Declares that the next [`Self::draw`] covers `rect` with opaque content, so the background
    /// fill skips it (less one pixel per side).
    pub fn cover_next_frame(&mut self, rect: Rect) {
        self.cover = Some(rect);
    }

    /// Declares the rectangles [`Frame::base`] draws next frame, filled with the background.
    ///
    /// Ignored if any color is not opaque. A full redraw with a declaration ignores
    /// [`Self::cover_next_frame`].
    pub fn base_next_frame(&mut self, rects: &[(Rect, Color)]) {
        self.base.clear();
        if rects.iter().all(|(_, color)| color.a >= 1.0) {
            let scale = self.scale;
            (self.base).extend(rects.iter().map(|&(r, c)| (r.to_pixels(scale), c.argb())));
        }
    }

    /// Declares that only `rect` (logical pixels) changes next frame; calls accumulate.
    ///
    /// Without a declaration the whole frame is redrawn. With one, only these areas and those the
    /// current buffer missed are redrawn.
    pub fn damage_next_frame(&mut self, rect: Rect) {
        let area = rect.to_pixels_outer(self.scale);
        self.damage.get_or_insert(Region::EMPTY).add(area);
    }

    /// Draws a frame and presents it (offscreen, only into the image).
    ///
    /// Fills the background and [`Self::base_next_frame`] rectangles, then calls `paint`. With
    /// [`Self::damage_next_frame`], `paint` runs once per damaged rectangle, clipped to it. A
    /// change of background, scale or size redraws the whole frame.
    ///
    /// Returns `true` once drawn. Returns `false` without calling `paint` when no presentation
    /// buffer is free; retry at the next refresh, declaring damage, cover and base again.
    pub fn draw(&mut self, mut user: impl FnMut(&mut Frame<'_>)) -> bool {
        // Nothing changed and the image is retained: skip.
        let retained = match &self.target {
            Target::Window(_, presenter) => presenter.retains(),
            Target::Image(_) => true,
        };
        let unchanged = self.damage.as_ref().is_some_and(|r| r.area() == 0);
        if retained && unchanged && !self.stale {
            (self.damage, self.cover) = (None, None);
            self.base.clear();
            return true;
        }
        let (w, h) = self.logical_size();
        let bounds = Rect::new(0.0, 0.0, w, h);
        let mut glyphs = self.fonts.0.borrow_mut();
        glyphs.new_frame();
        let glyphs = &mut *glyphs;
        let (strokes, gamma, dark) = (&mut self.strokes, &self.gamma, self.dark);
        let scratch = &mut self.scratch;
        let (scale, background) = (self.scale, self.background);
        let cover = self.cover.take().map(|rect| {
            let mut area = rect.to_pixels(scale);
            (area.x0, area.y0, area.x1, area.y1) =
                (area.x0 + 1, area.y0 + 1, area.x1 - 1, area.y1 - 1);
            Covered::new(area, 0.0)
        });
        let declared = self.damage.take();
        let requested = declared.filter(|_| !self.stale);
        let history = &self.history;
        let (based, pending, threads) = (&self.base, &mut self.pending, self.threads);
        let threads_for = |pixels: usize| match threads {
            0 if pixels >= PARALLEL_PIXELS => parallel::threads(),
            0 => 1,
            n => n,
        };
        // Returns the bounds of what it painted, `None` for the whole canvas.
        let wallpaper = self.wallpaper.as_deref();
        let (wall_map, wall_span) = (&mut self.wall_map, &mut self.wall_span);
        let (wall_rects, row) = (&mut self.wall_rects, &mut self.row);
        let mut paint = |mut canvas: Canvas<'_>, age: Option<u32>| {
            let all = IRect::new(0, 0, canvas.width as i32, canvas.height as i32);
            if let Some(wallpaper) = wallpaper {
                let size = (canvas.width, canvas.height);
                if (wall_map.0.len(), wall_map.1.len()) != size || wall_span.1 != scale {
                    *wall_span = (wallpaper.map(size, scale, wall_map), scale);
                }
            }
            let wall = wallpaper.map(|wallpaper| Wall {
                px: &wallpaper.px,
                width: wallpaper.width,
                xmap: &wall_map.0,
                ymap: &wall_map.1,
                span: wall_span.0,
                keep: wallpaper.keep(),
            });
            // The image shows through the background and the base layer.
            let tinted = |argb: u32| wall.map(|wall| wall.tinted(Color::hex(argb & 0x00ff_ffff)));
            // An `age`-frames-old buffer needs the later changes; unknown or too old redraws all.
            let region = requested.and_then(|mut region| {
                let missed = age?.checked_sub(1)? as usize;
                for k in 0..missed {
                    region.merge(history.get(k)?.as_ref()?);
                }
                Some(region)
            });
            let total = i64::from(all.x1) * i64::from(all.y1);
            let region = region.filter(|r| r.area() * 10 < total * PARTIAL_LIMIT);
            if let Some(region) = region {
                let mut painted = IRect::new(0, 0, 0, 0);
                for &rect in region.iter() {
                    let rect = rect.intersect(all);
                    if rect.is_empty() {
                        continue;
                    }
                    painted = painted.union(rect);
                    let mut canvas = canvas.limited(rect);
                    canvas.threads = threads_for(rect.pixels());
                    let fill = tinted(background);
                    canvas.rect(rect, background | 0xff00_0000, rect, cover, fill);
                    for &(area, color) in based {
                        canvas.rect(area, color, rect, None, tinted(color));
                    }
                    let mut frame = Frame {
                        pending: (canvas.threads > 1).then_some(&mut *pending),
                        canvas,
                        glyphs: &mut *glyphs,
                        strokes: &mut *strokes,
                        scratch: &mut *scratch,
                        gamma,
                        dark,
                        scale,
                        bounds,
                        limit: bounds,
                        opacity: 1.0,
                        background,
                        based,
                        toward: None,
                        wall,
                    };
                    user(&mut frame);
                    frame.flush();
                }
                return Some(painted);
            }

            canvas.threads = threads_for(all.pixels());
            // With the image, the buffer is still written once.
            if let Some(fill) = tinted(background) {
                let (wall, k) = (fill.wall, fill.k);
                wall_rects.clear();
                wall_rects.extend(based.iter().filter_map(|&(r, c)| Some((r, tinted(c)?.k))));
                if based.is_empty() && cover.is_some() {
                    canvas.rect(all, k, all, cover, Some(fill));
                } else {
                    // Where the image does not reach, fill as without it first.
                    if wall.span != all {
                        canvas.fill_layered(background, based);
                    }
                    canvas.wall_layered(wall, k, wall_rects, row);
                }
            } else if based.is_empty() {
                canvas.fill_except(background, cover);
            } else {
                canvas.fill_layered(background, based);
            }
            let mut frame = Frame {
                pending: (canvas.threads > 1).then_some(pending),
                canvas,
                glyphs,
                strokes,
                scratch,
                gamma,
                dark,
                scale,
                bounds,
                limit: bounds,
                opacity: 1.0,
                background,
                based,
                toward: None,
                wall,
            };
            user(&mut frame);
            frame.flush();
            None
        };

        let drawn = match &mut self.target {
            Target::Window(window, presenter) => presenter.frame(|canvas, age| {
                let painted = paint(canvas, age);
                window.pre_present_notify();
                painted
            }),
            Target::Image(images) => {
                let k = (images.last + 1) % images.images.len();
                let drawn = images.drawn[k];
                let age = (drawn != 0).then(|| (images.serial + 1 - drawn) as u32);
                let image = &mut images.images[k];
                let (w, h) = (image.width as usize, image.height as usize);
                let _ = paint(Canvas::new(&mut image.pixels, w, h, w), age);
                images.serial += 1;
                (images.drawn[k], images.last) = (images.serial, k);
                true
            }
        };
        self.base.clear();
        if drawn {
            self.history.rotate_right(1);
            self.history[0] = requested;
            self.stale = false;
        }
        drawn
    }
}

impl Renderer {
    /// Draws a `width` × `height` (logical pixels) image on a transparent background, at the
    /// current scale, such as an icon for a system menu; returns premultiplied pixels.
    ///
    /// Canvases keep no alpha, so `paint` runs twice, on black and on white, and the alpha is
    /// recovered from the difference.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{Color, Rect, Renderer};
    ///
    /// let Ok(mut renderer) = Renderer::offscreen(10.0, 10.0, 2.0, Color::hex(0xffffff)) else {
    ///     return;
    /// };
    /// let icon = renderer.draw_transparent(16.0, 16.0, |frame| {
    ///     frame.rounded(Rect::new(2.0, 2.0, 12.0, 12.0), 3.0, Color::hex(0x2563eb));
    /// });
    /// assert_eq!((icon.width, icon.height), (32, 32));
    /// assert_eq!(icon.pixels[0] >> 24, 0);
    /// ```
    pub fn draw_transparent(
        &mut self,
        width: f32,
        height: f32,
        paint: impl Fn(&mut Frame<'_>),
    ) -> Snapshot {
        let (w, h) = (
            (width * self.scale).round().max(0.0) as usize,
            (height * self.scale).round().max(0.0) as usize,
        );
        let bounds = Rect::new(0.0, 0.0, width, height);
        let mut glyphs = self.fonts.0.borrow_mut();
        glyphs.new_frame();
        let mut pass = |background: u32| {
            let mut px = vec![0; w * h];
            let mut canvas = Canvas::new(&mut px, w, h, w);
            canvas.fill(background);
            let mut frame = Frame {
                canvas,
                glyphs: &mut glyphs,
                strokes: &mut self.strokes,
                scratch: &mut self.scratch,
                gamma: &self.gamma,
                dark: self.dark,
                scale: self.scale,
                bounds,
                limit: bounds,
                opacity: 1.0,
                background,
                based: &[],
                pending: None,
                toward: None,
                wall: None,
            };
            paint(&mut frame);
            frame.flush();
            px
        };
        let (black, white) = (pass(0xff00_0000), pass(0xffff_ffff));
        Snapshot {
            pixels: black.iter().zip(&white).map(|(&b, &w)| unblend(b, w)).collect(),
            width: w as u32,
            height: h as u32,
        }
    }
}

#[cfg(test)]
impl Renderer {
    /// Toggles hinting; call before drawing text, as cached bitmaps are kept.
    fn set_hinting(&mut self, hinting: bool) {
        self.fonts.0.borrow_mut().hinting = hinting;
    }
}

#[cfg(test)]
mod tests;
