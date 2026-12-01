//! Drawing a frame: converts logical to physical pixels for [`Canvas`].

use crate::text::emoji as sequence;

use std::ops::Range;
use std::sync::Arc;

use crate::cache::StrokeCache;
use crate::draw::canvas::{
    BLEND_COST, Canvas, Covered, IRect, Scratch, Stroke, Tinted, Wall, stroke_area,
};
use crate::geometry::pixel;
use crate::parallel;
use crate::text::glyphs::{GlyphCache, GlyphKey, Shaped};
use crate::text::line::{Direction, ShapedLine, is_complex, needs_line};
use crate::text::punctuation::PunctuationContext;
use crate::text::{FontStyle, Metrics};
use crate::{Color, Font, FontKind, Rect};

mod cells;
mod effects;

pub use effects::Capture;

/// Pending glyphs are blended on reaching this count.
const PENDING_LIMIT: usize = 4096;

pub(crate) struct GlyphOp {
    data: Arc<[u8]>,
    /// Bitmap area in physical pixels.
    area: IRect,
    clip: IRect,
    /// `0xAARRGGBB` for monochrome glyphs, opacity (0–255) for color glyphs.
    color: u32,
    rgba: bool,
}

/// Glyphs queued for parallel blending; blend them before drawing anything that overlaps.
#[derive(Default)]
pub(crate) struct Pending {
    ops: Vec<GlyphOp>,
    /// Bounds of the visible parts.
    bounds: Option<IRect>,
    pixels: usize,
}

/// The drawing context of one frame: canvas, glyph cache, coverage tables and clip.
///
/// Draws in call order, within the clip of [`Frame::within`] and the opacity of
/// [`Frame::with_opacity`].
///
/// # Examples
///
/// ```
/// # use cpui_render::{Color, Rect};
/// # cpui_render::doctest::frame(|frame| {
/// let card = Rect::new(20.0, 20.0, 160.0, 80.0);
/// frame.rounded(card, 8.0, Color::hex(0xf4f4f5));
/// frame.rect(Rect::new(20.0, 60.0, 160.0, 1.0), Color::hex(0xe4e4e7));
/// # });
/// ```
pub struct Frame<'a> {
    pub(crate) canvas: Canvas<'a>,
    /// Caches, buffers and tables borrowed from [`Renderer`](crate::Renderer).
    pub(crate) glyphs: &'a mut GlyphCache,
    pub(crate) strokes: &'a mut StrokeCache,
    pub(crate) scratch: &'a mut Scratch,
    pub(crate) gamma: &'a [u8; 256],
    /// Whether `gamma` is the dark table; part of the glyph key.
    pub(crate) dark: bool,
    /// Scale factor.
    pub(crate) scale: f32,
    /// In logical pixels.
    pub(crate) bounds: Rect,
    /// Nothing draws outside it; see [`Frame::within`].
    pub(crate) limit: Rect,
    /// 0–1; see [`Frame::with_opacity`].
    pub(crate) opacity: f32,
    /// `0xAARRGGBB`.
    pub(crate) background: u32,
    /// Base rectangles already filled with the background; see [`Frame::base`].
    pub(crate) based: &'a [(IRect, u32)],
    /// `Some` queues glyphs for parallel blending.
    pub(crate) pending: Option<&'a mut Pending>,
    /// Backdrop colors move toward and the share of the own color kept; see [`Frame::with_fade`].
    pub(crate) toward: Option<(Color, f32)>,
    /// The background image layer, if any.
    pub(crate) wall: Option<Wall<'a>>,
}

impl<'a> Frame<'a> {
    /// Returns what a surface of the faded `color` writes with the background image showing
    /// through it; `None` without an image, or when the color is not opaque and is blended.
    fn tinted(&self, color: Color) -> Option<Tinted<'a>> {
        let wall = self.wall?;
        (color.a >= 1.0).then(|| wall.tinted(color))
    }
}

impl Frame<'_> {
    pub(crate) fn flush(&mut self) {
        let Some(pending) = self.pending.as_deref_mut() else {
            return;
        };
        let Some(bounds) = pending.bounds.take() else {
            return;
        };
        let (shape, stride, threads) =
            (self.canvas.shape(), self.canvas.stride, self.canvas.threads);
        let (ops, work) = (&pending.ops, pending.pixels * BLEND_COST);
        let lines = self.canvas.lines(bounds.y0, bounds.y1);
        parallel::bands(lines, stride, threads, work, |first, band| {
            let mut band = Canvas::band(band, bounds.y0 as usize + first, shape);
            for op in ops {
                if op.rgba {
                    band.rgba(op.area, &op.data, op.color, op.clip);
                } else {
                    band.coverage(op.area, &op.data, op.color, op.clip);
                }
            }
        });
        pending.ops.clear();
        pending.pixels = 0;
    }

    /// Blends queued glyphs that overlap `area`, preserving draw order.
    fn settle(&mut self, area: IRect) {
        let overlaps = (self.pending.as_deref())
            .and_then(|p| p.bounds)
            .is_some_and(|bounds| !bounds.intersect(area).is_empty());
        if overlaps {
            self.flush();
        }
    }

    /// Returns the canvas bounds in logical pixels, origin top left (the whole window on screen).
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::Color;
    /// # cpui_render::doctest::frame(|frame| {
    /// let all = frame.bounds();
    /// frame.rect(all, Color::hex(0xfafafa));
    /// # });
    /// ```
    pub fn bounds(&self) -> Rect {
        self.bounds
    }

    /// Runs `paint` with drawing limited to `clip`, whatever clip each call passes, and returns its
    /// result.
    ///
    /// Calls nest, and an inner clip never exceeds the outer one.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Rect};
    /// # cpui_render::doctest::frame(|frame| {
    /// // Draw only in the top half.
    /// frame.within(Rect::new(0.0, 0.0, 300.0, 100.0), |frame| {
    ///     frame.rounded(Rect::new(50.0, 50.0, 200.0, 100.0), 50.0, Color::hex(0x2563eb));
    /// });
    /// # });
    /// ```
    pub fn within<R>(&mut self, clip: Rect, paint: impl FnOnce(&mut Self) -> R) -> R {
        let outer = self.limit;
        self.limit = outer.intersect(clip);
        let result = paint(self);
        self.limit = outer;
        result
    }

    /// Runs `paint` at `opacity` (0–1, multiplied with the outer one).
    ///
    /// Each part fades separately, so overlaps look darker than a single faded layer.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Rect};
    /// # cpui_render::doctest::frame(|frame| {
    /// frame.with_opacity(0.5, |frame| {
    ///     frame.rect(Rect::new(0.0, 0.0, 100.0, 40.0), Color::hex(0x2563eb));
    /// });
    /// # });
    /// ```
    pub fn with_opacity<R>(&mut self, opacity: f32, paint: impl FnOnce(&mut Self) -> R) -> R {
        let outer = self.opacity;
        self.opacity = outer * opacity.clamp(0.0, 1.0);
        let result = paint(self);
        self.opacity = outer;
        result
    }

    /// Returns `color` with the opacity of [`Self::with_opacity`] and the fade of
    /// [`Self::with_fade`] applied.
    pub(crate) fn faded(&self, color: Color) -> Color {
        let color = match self.toward {
            Some((b, k)) => Color {
                r: b.r + (color.r - b.r) * k,
                g: b.g + (color.g - b.g) * k,
                b: b.b + (color.b - b.b) * k,
                a: color.a,
            },
            None => color,
        };
        color.alpha(color.a * self.opacity)
    }

    /// Returns the opacity (0–255) images are drawn with.
    pub(crate) fn pixel_opacity(&self) -> u32 {
        let fade = self.toward.map_or(1.0, |(_, k)| k);
        (self.opacity * fade * 255.0).round() as u32
    }

    /// Returns the scale factor: physical pixels per logical pixel.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui_render::doctest::frame(|frame| {
    /// // A line one physical pixel wide is 1 / scale factor logical pixels wide.
    /// let hairline = 1.0 / frame.scale();
    /// assert!(hairline > 0.0);
    /// # });
    /// ```
    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// Draws a non-premultiplied RGBA image unscaled, top left at `(x, y)` (logical, rounded to
    /// physical pixels).
    ///
    /// `width` and `height` are physical pixels. Nothing is drawn outside `clip`, or at all when
    /// `rgba` is shorter than `width * height * 4` bytes.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui_render::doctest::frame(|frame| {
    /// // A 2 × 2 checkerboard drawn as is at (10, 10).
    /// let rgba = [0, 0, 0, 255, 255, 255, 255, 255, 255, 255, 255, 255, 0, 0, 0, 255];
    /// let clip = frame.bounds();
    /// frame.pixels((10.0, 10.0), 2, 2, &rgba, clip);
    /// # });
    /// ```
    pub fn pixels(&mut self, (x, y): (f32, f32), width: u32, height: u32, rgba: &[u8], clip: Rect) {
        let opacity = self.pixel_opacity();
        if opacity == 0 || rgba.len() < (width as usize) * (height as usize) * 4 {
            return;
        }
        let area = IRect::new(
            pixel((x * self.scale).round()),
            pixel((y * self.scale).round()),
            width as i32,
            height as i32,
        );
        let clip = clip.intersect(self.limit).to_pixels_outer(self.scale);
        self.settle(area.intersect(clip));
        self.canvas.rgba(area, rgba, opacity, clip);
    }

    /// Draws a non-premultiplied RGBA image scaled to `rect` (logical pixels), unfiltered.
    ///
    /// Nothing is drawn outside `clip`, or at all when `rgba` is shorter than `width * height * 4`
    /// bytes.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::Rect;
    /// # cpui_render::doctest::frame(|frame| {
    /// // Scale a 2 × 2 image up to 40 × 40.
    /// let rgba = [255_u8; 16];
    /// let clip = frame.bounds();
    /// frame.pixels_scaled(Rect::new(10.0, 10.0, 40.0, 40.0), 2, 2, &rgba, clip);
    /// # });
    /// ```
    pub fn pixels_scaled(&mut self, rect: Rect, width: u32, height: u32, rgba: &[u8], clip: Rect) {
        let opacity = self.pixel_opacity();
        let size = (width as usize, height as usize);
        if opacity == 0 || rgba.len() < size.0 * size.1 * 4 {
            return;
        }
        let area = rect.to_pixels(self.scale);
        let clip = clip.intersect(self.limit).to_pixels_outer(self.scale);
        self.settle(area.intersect(clip));
        self.canvas.rgba_scaled(area, size, rgba, opacity, clip);
    }

    /// Draws the base layer: the opaque rectangles `rects` that lie directly on the background,
    /// later ones on top, such as the panes of a window. Must be the frame's first drawing.
    ///
    /// Declared beforehand with [`Renderer::base_next_frame`](crate::Renderer::base_next_frame),
    /// they are filled together with the background in one pass, and this returns at once. A
    /// differing declaration refills the background first; the image is the same either way.
    /// They are surfaces ([`Self::surface`]).
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{Color, Rect, Renderer};
    ///
    /// # fn main() -> Result<(), cpui_render::Error> {
    /// let mut renderer = Renderer::offscreen(300.0, 200.0, 1.0, Color::hex(0xffffff))?;
    /// let panes = [(Rect::new(0.0, 0.0, 80.0, 200.0), Color::hex(0xf4f4f5))];
    /// renderer.base_next_frame(&panes);
    /// renderer.draw(|frame| {
    ///     frame.base(&panes);
    ///     // The rest of the frame.
    /// });
    /// # Ok(())
    /// # }
    /// ```
    pub fn base(&mut self, rects: &[(Rect, Color)]) {
        let scale = self.scale;
        let painted = self.based.len() == rects.len()
            && (self.based.iter().zip(rects)).all(|(&(area, argb), &(rect, color))| {
                area == rect.to_pixels(scale) && argb == color.argb()
            });
        if painted {
            return;
        }
        self.flush();
        if !self.based.is_empty() {
            let all = IRect::new(0, 0, self.canvas.width as i32, self.canvas.height as i32);
            let background = self.background | 0xff00_0000;
            let tint = self.wall.map(|wall| wall.tinted(Color::hex(background & 0x00ff_ffff)));
            self.canvas.rect(all, background, all, None, tint);
        }
        for &(rect, color) in rects {
            self.surface(rect, color);
        }
    }

    /// Draws a rectangle with square corners, clipped to [`Self::bounds`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Rect};
    /// # cpui_render::doctest::frame(|frame| {
    /// frame.rect(Rect::new(0.0, 39.0, 300.0, 1.0), Color::hex(0xe4e4e7));
    /// # });
    /// ```
    pub fn rect(&mut self, rect: Rect, color: Color) {
        self.rect_clipped(rect, 0.0, color, self.bounds);
    }

    /// Draws a rounded rectangle with corner radius `radius` (logical pixels).
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Rect};
    /// # cpui_render::doctest::frame(|frame| {
    /// frame.rounded(Rect::new(10.0, 10.0, 80.0, 32.0), 6.0, Color::hex(0x2563eb));
    /// # });
    /// ```
    pub fn rounded(&mut self, rect: Rect, radius: f32, color: Color) {
        self.rect_clipped(rect, radius, color, self.bounds);
    }

    /// Draws a rectangle inside `clip`, rounded when `radius` is above 0.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Rect};
    /// # cpui_render::doctest::frame(|frame| {
    /// let visible = Rect::new(0.0, 0.0, 300.0, 50.0);
    /// frame.rect_clipped(Rect::new(10.0, 30.0, 80.0, 40.0), 6.0, Color::hex(0x2563eb), visible);
    /// # });
    /// ```
    pub fn rect_clipped(&mut self, rect: Rect, radius: f32, color: Color, clip: Rect) {
        self.rect_corners(rect, [radius; 4], color, clip);
    }

    /// Draws a rectangle inside `clip` with per-corner `radii`: top left, top right, bottom right,
    /// bottom left.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Rect};
    /// # cpui_render::doctest::frame(|frame| {
    /// // A tab with only its top corners rounded.
    /// let clip = frame.bounds();
    /// let tab = Rect::new(10.0, 10.0, 80.0, 30.0);
    /// frame.rect_corners(tab, [6.0, 6.0, 0.0, 0.0], Color::hex(0xffffff), clip);
    /// # });
    /// ```
    pub fn rect_corners(&mut self, rect: Rect, radii: [f32; 4], color: Color, clip: Rect) {
        self.fill(rect, radii, color, clip, false);
    }

    /// Fills `rect` with `color` as a surface of the window: the background image
    /// ([`Renderer::set_wallpaper`](crate::Renderer::set_wallpaper)) shows through it, as through
    /// the window's background. Without an image it is [`Self::rect`].
    ///
    /// Draw the areas of the window itself with it, such as a sidebar or the page, and what
    /// floats above them (menus, dialogs, cards) with [`Self::rect`] and [`Self::rounded`]. A
    /// surface erases what is beneath it, so drawing one again restores the image there. Inside
    /// [`Self::with_opacity`] it blends as a plain color.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Rect};
    /// # cpui_render::doctest::frame(|frame| {
    /// // The sidebar shows the image; the menu over it does not.
    /// frame.surface(Rect::new(0.0, 0.0, 80.0, 200.0), Color::hex(0xf4f4f5));
    /// frame.rounded(Rect::new(40.0, 40.0, 120.0, 80.0), 8.0, Color::hex(0xffffff));
    /// # });
    /// ```
    pub fn surface(&mut self, rect: Rect, color: Color) {
        self.fill(rect, [0.0; 4], color, self.bounds, true);
    }

    /// Like [`Self::surface`], inside `clip` and rounded when `radius` is above 0.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Rect};
    /// # cpui_render::doctest::frame(|frame| {
    /// let visible = Rect::new(0.0, 0.0, 300.0, 50.0);
    /// let pane = Rect::new(10.0, 30.0, 80.0, 40.0);
    /// frame.surface_clipped(pane, 6.0, Color::hex(0xffffff), visible);
    /// # });
    /// ```
    pub fn surface_clipped(&mut self, rect: Rect, radius: f32, color: Color, clip: Rect) {
        self.fill(rect, [radius; 4], color, clip, true);
    }

    /// Fills a rectangle; as a surface, with the background image showing through.
    fn fill(&mut self, rect: Rect, radii: [f32; 4], color: Color, clip: Rect, surface: bool) {
        let color = self.faded(color);
        if rect.w <= 0.0 || rect.h <= 0.0 || color.a <= 0.0 {
            return;
        }

        let area = rect.to_pixels(self.scale);
        let clip = clip.intersect(self.limit).to_pixels_outer(self.scale);
        self.settle(area.intersect(clip));

        let tint = surface.then(|| self.tinted(color)).flatten();
        if radii.iter().any(|&r| r > 0.0) {
            let radii = radii.map(|r| r * self.scale);
            self.canvas.rounded_rect(area, radii, color.argb(), clip, None, tint);
        } else {
            self.canvas.rect(area, color.argb(), clip, None, tint);
        }
    }

    /// Returns the pixels the opaque rounded rectangle `rect` surely covers, so drawing beneath it
    /// can skip them.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Rect};
    /// # cpui_render::doctest::frame(|frame| {
    /// let card = Rect::new(20.0, 20.0, 160.0, 80.0);
    /// let covered = frame.covered(card, 8.0);
    /// frame.shadow(card, 8.0, 12.0, 2.0, Color::hex(0x000000).alpha(0.1), Some(covered));
    /// frame.rounded(card, 8.0, Color::hex(0xffffff));
    /// # });
    /// ```
    pub fn covered(&self, rect: Rect, radius: f32) -> Covered {
        Covered::new(rect.to_pixels(self.scale), radius * self.scale)
    }

    /// Draws a rounded rectangle, skipping the pixels in `covered`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Rect};
    /// # cpui_render::doctest::frame(|frame| {
    /// let card = Rect::new(20.0, 20.0, 160.0, 80.0);
    /// let covered = frame.covered(card, 8.0);
    /// // Draw a border one pixel larger than the card, skipping what the card covers.
    /// frame.rect_except(card.inset(-1.0, -1.0), 9.0, Color::hex(0xe4e4e7), covered);
    /// frame.rounded(card, 8.0, Color::hex(0xffffff));
    /// # });
    /// ```
    pub fn rect_except(&mut self, rect: Rect, radius: f32, color: Color, covered: Covered) {
        let color = self.faded(color);
        if rect.w <= 0.0 || rect.h <= 0.0 || color.a <= 0.0 {
            return;
        }
        let area = rect.to_pixels(self.scale);
        let clip = self.limit.to_pixels_outer(self.scale);
        let radii = [radius * self.scale; 4];
        self.settle(area.intersect(clip));
        (self.canvas).rounded_rect(area, radii, color.argb(), clip, Some(covered), None);
    }

    /// Fills outside the corner arcs of `rect` with `color`, rounding content already drawn there.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Rect};
    /// # cpui_render::doctest::frame(|frame| {
    /// let photo = Rect::new(10.0, 10.0, 120.0, 80.0);
    /// frame.rect(photo, Color::hex(0x2563eb));
    /// // Trim the corners with the background color.
    /// frame.round_corners(photo, 8.0, Color::hex(0xffffff));
    /// # });
    /// ```
    pub fn round_corners(&mut self, rect: Rect, radius: f32, color: Color) {
        self.trim_corners(rect, radius, color, false);
    }

    /// Like [`Self::round_corners`], filling with `color` as a surface ([`Self::surface`]): the
    /// background image shows outside the arcs.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Rect};
    /// # cpui_render::doctest::frame(|frame| {
    /// let page = Color::hex(0xffffff);
    /// frame.surface(frame.bounds(), page);
    /// let photo = Rect::new(10.0, 10.0, 120.0, 80.0);
    /// frame.rect(photo, Color::hex(0x2563eb));
    /// frame.round_surface_corners(photo, 8.0, page);
    /// # });
    /// ```
    pub fn round_surface_corners(&mut self, rect: Rect, radius: f32, color: Color) {
        self.trim_corners(rect, radius, color, true);
    }

    fn trim_corners(&mut self, rect: Rect, radius: f32, color: Color, surface: bool) {
        let color = self.faded(color);
        if rect.w <= 0.0 || rect.h <= 0.0 || color.a <= 0.0 {
            return;
        }
        let area = rect.to_pixels(self.scale);
        let clip = self.limit.to_pixels_outer(self.scale);
        self.settle(area.intersect(clip));
        let tint = surface.then(|| self.tinted(color)).flatten();
        (self.canvas).round_corners(area, radius * self.scale, color.argb(), clip, tint);
    }

    /// Draws lines, circles and arcs with a pen `width` logical pixels wide.
    ///
    /// Icon-sized sets are cached as coverage masks, with the same result as direct stroking.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Stroke};
    /// # cpui_render::doctest::frame(|frame| {
    /// use std::f32::consts::PI;
    ///
    /// let shapes = [
    ///     Stroke::Line(10.0, 10.0, 50.0, 10.0),
    ///     Stroke::Circle(30.0, 40.0, 12.0),
    ///     Stroke::Arc(80.0, 40.0, 12.0, -PI, 0.0),
    /// ];
    /// let clip = frame.bounds();
    /// frame.stroke(&shapes, 2.0, Color::hex(0x18181b), clip);
    /// # });
    /// ```
    pub fn stroke(&mut self, shapes: &[Stroke], width: f32, color: Color, clip: Rect) {
        let color = self.faded(color);
        if color.a <= 0.0 || width.is_nan() || width <= 0.0 {
            return;
        }

        let clip = clip.intersect(self.limit).to_pixels_outer(self.scale);
        let bounds = stroke_area(shapes, width, self.scale).map_or(clip, |a| a.intersect(clip));
        self.settle(bounds);
        match self.strokes.get(shapes, width, self.scale) {
            // Stroke coverage is linear: no text gamma.
            Some((area, mask)) => self.canvas.coverage(area, mask, color.argb(), clip),
            None => {
                let buffers = &mut self.scratch.raster;
                (self.canvas).stroke(shapes, width, self.scale, color.argb(), clip, buffers);
            }
        }
    }

    /// Fills the convex polygon `points` (logical pixels) with antialiased edges.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::Color;
    /// # cpui_render::doctest::frame(|frame| {
    /// // A triangle pointing down.
    /// let clip = frame.bounds();
    /// frame.polygon(&[(10.0, 10.0), (30.0, 10.0), (20.0, 22.0)], Color::hex(0x71717a), clip);
    /// # });
    /// ```
    pub fn polygon(&mut self, points: &[(f32, f32)], color: Color, clip: Rect) {
        let color = self.faded(color);
        if color.a <= 0.0 {
            return;
        }
        let s = self.scale;
        let clip = clip.intersect(self.limit).to_pixels_outer(s);
        self.settle(clip);
        let Scratch {
            points: scaled,
            cover,
            ..
        } = &mut *self.scratch;
        scaled.clear();
        scaled.extend(points.iter().map(|&(x, y)| (x * s, y * s)));
        self.canvas.polygon(scaled, color.argb(), clip, cover);
    }

    /// Draws a soft shadow of a rounded rectangle, moved down by `offset` and spread by `blur`
    /// (logical pixels).
    ///
    /// Pixels in `covered` ([`Frame::covered`]), hidden by the card on top, are skipped.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Rect};
    /// # cpui_render::doctest::frame(|frame| {
    /// let panel = Rect::new(40.0, 40.0, 200.0, 100.0);
    /// frame.shadow(panel, 10.0, 16.0, 4.0, Color::hex(0x000000).alpha(0.12), None);
    /// frame.rounded(panel, 10.0, Color::hex(0xffffff));
    /// # });
    /// ```
    pub fn shadow(
        &mut self,
        rect: Rect,
        radius: f32,
        blur: f32,
        offset: f32,
        color: Color,
        covered: Option<Covered>,
    ) {
        let color = self.faded(color);
        if color.a <= 0.0 {
            return;
        }
        let area = Rect::new(rect.x, rect.y + offset, rect.w, rect.h).to_pixels(self.scale);
        let clip = self.limit.to_pixels_outer(self.scale);
        let reach = pixel((blur * self.scale).ceil()) + 1;
        let spread = IRect {
            x0: area.x0 - reach,
            y0: area.y0 - reach,
            x1: area.x1 + reach,
            y1: area.y1 + reach,
        };
        self.settle(spread.intersect(clip));
        self.canvas.shadow(
            area,
            radius * self.scale,
            blur * self.scale,
            color.argb(),
            clip,
            covered,
        );
    }

    /// Draws text from `x` on the `baseline` and returns the x coordinate of its end.
    ///
    /// Coordinates and `size` are in logical pixels.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Font};
    /// # cpui_render::doctest::frame(|frame| {
    /// let clip = frame.bounds();
    /// let ink = Color::hex(0x18181b);
    /// let end = frame.text(Font::ui(14.0), (10.0, 30.0), "Hello, CPUI", ink, clip);
    /// assert!(end > 10.0);
    /// # });
    /// ```
    pub fn text(
        &mut self,
        font: Font,
        at: (f32, f32),
        text: &str,
        color: Color,
        clip: Rect,
    ) -> f32 {
        self.text_in(font, at, text, 0..text.len(), color, clip)
    }

    /// Draws the byte range as [`Self::text`] does, using all of `text` for punctuation context.
    ///
    /// A mark ending the range is squeezed against the character after it, measured in `font`,
    /// so ranges drawn one after another end where all of `text` would.
    ///
    /// # Panics
    ///
    /// Panics if the range is out of bounds, reversed, or splits a character.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Font};
    /// # cpui_render::doctest::frame(|frame| {
    /// let text = "中文——text";
    /// let end = frame.text_in(
    ///     Font::ui(14.0), (0.0, 20.0), text, "中文".len()..text.len(),
    ///     Color::hex(0x18181b), frame.bounds(),
    /// );
    /// assert!(end > 0.0);
    /// # });
    /// ```
    pub fn text_in(
        &mut self,
        font: Font,
        (x, baseline): (f32, f32),
        text: &str,
        range: Range<usize>,
        color: Color,
        clip: Rect,
    ) -> f32 {
        let face @ (_, style, size) = font.parts();
        let (start, end) = (range.start, range.end);
        let slice = &text[range];
        let mut context = PunctuationContext::new(text);
        if is_complex(slice) {
            let line = self.glyphs.line_in(face, slice, (text, start), None);
            let pen = self.draw_line(style, size, (x, baseline), &line, color, clip);
            return pen - self.glyphs.trim_after(face, &mut context, text, end, line.last);
        }
        let mut pen = x;
        let mut prev = None;
        let right = clip.right().min(self.limit.right());
        for (at, unit) in sequence::indexed_units(slice) {
            let at = start + at;
            match unit {
                sequence::Unit::Char(c) => {
                    let resolved = self.glyphs.lookup_run(face, &mut context, at, c);
                    let mark = resolved.mark(c);
                    if let Some(trim) = self.glyphs.trim(size, prev, mark) {
                        pen -= trim.width;
                    }
                    prev = mark;
                    if pen <= right {
                        let at = (pen, baseline);
                        let synthesized = (self.slanted(style, resolved.slot), resolved.widen);
                        let found = (resolved.slot, resolved.glyph);
                        self.draw_glyph(synthesized, size, at, c, found, color, clip);
                    }
                    pen += resolved.advance;
                }
                sequence::Unit::Sequence(unit) if pen <= right => {
                    prev = None;
                    pen += self.draw_sequence(
                        face,
                        &mut context,
                        (pen, baseline),
                        (at, unit),
                        color,
                        clip,
                    );
                }
                sequence::Unit::Sequence(unit) => {
                    prev = None;
                    pen += self.glyphs.sequence_advance(face, &mut context, at, unit);
                }
            }
        }
        pen - self.glyphs.trim_after(face, &mut context, text, end, prev)
    }

    /// Draws one line of a paragraph with direction `dir` and returns the x of its right end.
    ///
    /// Complex scripts are shaped and reordered. `at` is the left end on the baseline.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Direction, Font};
    /// # cpui_render::doctest::frame(|frame| {
    /// let clip = frame.bounds();
    /// let text = "مرحبا world";
    /// let dir = Direction::of(text);
    /// let ink = Color::hex(0x18181b);
    /// let face = Font::ui(14.0);
    /// frame.text_line(face, (10.0, 30.0), text, dir, ink, clip);
    /// # });
    /// ```
    pub fn text_line(
        &mut self,
        font: Font,
        at: (f32, f32),
        text: &str,
        dir: Direction,
        color: Color,
        clip: Rect,
    ) -> f32 {
        let (kind, style, size) = font.parts();
        if needs_line(text, dir) {
            let line = self.glyphs.line(kind, style, size, text, Some(dir));
            self.draw_line(style, size, at, &line, color, clip)
        } else {
            self.text(font, at, text, color, clip)
        }
    }

    /// Returns the caret x before byte `index`, relative to the left end of a line.
    ///
    /// Where directions meet, the caret sits beside the character before `index`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Direction, Font};
    /// # cpui_render::doctest::frame(|frame| {
    /// let face = Font::ui(14.0);
    /// let end = frame.caret_x(face, "OK", Direction::Ltr, 2);
    /// assert_eq!(end, frame.measure(Font::ui(14.0), "OK"));
    /// # });
    /// ```
    pub fn caret_x(&mut self, font: Font, text: &str, dir: Direction, index: usize) -> f32 {
        let (kind, style, size) = font.parts();
        self.glyphs.caret_x(kind, style, size, text, dir, index)
    }

    /// Returns the byte index of the caret nearest to `x`, relative to the left end of a line.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Direction, Font};
    /// # cpui_render::doctest::frame(|frame| {
    /// let face = Font::ui(14.0);
    /// assert_eq!(frame.index_at(face, "OK", Direction::Ltr, -5.0), 0);
    /// assert_eq!(frame.index_at(face, "OK", Direction::Ltr, 500.0), 2);
    /// # });
    /// ```
    pub fn index_at(&mut self, font: Font, text: &str, dir: Direction, x: f32) -> usize {
        let (kind, style, size) = font.parts();
        self.glyphs.index_at(kind, style, size, text, dir, x)
    }

    /// Calls `span` with the horizontal extent of each visual piece of the byte `range`, left to
    /// right, relative to the left end of the line.
    ///
    /// Mixed directions can yield several pieces. A range past the end of `text` is cut there.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Direction, Font};
    /// # cpui_render::doctest::frame(|frame| {
    /// let face = Font::ui(14.0);
    /// let mut pieces = 0;
    /// frame.selection_spans(face, "Hello", Direction::Ltr, 1..3, |_, _| pieces += 1);
    /// assert_eq!(pieces, 1);
    /// # });
    /// ```
    pub fn selection_spans(
        &mut self,
        font: Font,
        text: &str,
        dir: Direction,
        range: std::ops::Range<usize>,
        span: impl FnMut(f32, f32),
    ) {
        let (kind, style, size) = font.parts();
        self.glyphs.spans(kind, style, size, text, dir, range, span);
    }

    /// Draws a shaped line and returns its right end in logical pixels.
    fn draw_line(
        &mut self,
        style: FontStyle,
        size: f32,
        (x, baseline): (f32, f32),
        line: &ShapedLine,
        color: Color,
        clip: Rect,
    ) -> f32 {
        let right = clip.right().min(self.limit.right());
        for g in &line.glyphs {
            let gx = x + g.x;
            if gx > right {
                break;
            }
            let fonts = &self.glyphs.fonts;
            let synthesized = if fonts.is_emoji_slot(g.slot) {
                (false, 0)
            } else if fonts.is_derived_slot(g.slot) {
                (self.slanted(style, g.slot), 0)
            } else {
                (self.slanted(style, g.slot), style.step.max(0) as u8)
            };
            self.draw_glyph(
                synthesized,
                size,
                (gx, baseline - g.y),
                g.base,
                (g.slot, g.id),
                color,
                clip,
            );
        }
        x + line.width
    }

    /// Draws an emoji sequence and returns its advance, falling back to its visible characters.
    fn draw_sequence(
        &mut self,
        (kind, style, size): (FontKind, FontStyle, f32),
        context: &mut PunctuationContext<'_>,
        (x, baseline): (f32, f32),
        (at, unit): (usize, &str),
        color: Color,
        clip: Rect,
    ) -> f32 {
        if let Some(shaped) = self.glyphs.shaped(unit) {
            let base = unit.chars().next().unwrap_or(' ');
            self.draw_shaped(size, (x, baseline), (&shaped, base), color, clip);
            return shaped.advance() * size;
        }
        let mut pen = x;
        for (i, c) in unit.char_indices().filter(|&(_, c)| !sequence::ignorable(c)) {
            let resolved = self.glyphs.lookup_run((kind, style, size), context, at + i, c);
            let synthesized = (self.slanted(style, resolved.slot), resolved.widen);
            let found = (resolved.slot, resolved.glyph);
            self.draw_glyph(synthesized, size, (pen, baseline), c, found, color, clip);
            pen += resolved.advance;
        }
        pen - x
    }

    /// `base` is the first character of the sequence.
    pub(crate) fn draw_shaped(
        &mut self,
        size: f32,
        (x, baseline): (f32, f32),
        (shaped, base): (&Shaped, char),
        color: Color,
        clip: Rect,
    ) {
        let mut pen = x;
        for &(glyph, dx, dy, advance) in &shaped.glyphs {
            let at = (pen + dx * size, baseline - dy * size);
            let found = (shaped.slot, glyph);
            self.draw_glyph((false, 0), size, at, base, found, color, clip);
            pen += advance * size;
        }
    }

    /// Returns the width of a piece of text in logical pixels.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::Font;
    /// # cpui_render::doctest::frame(|frame| {
    /// let width = frame.measure(Font::ui(14.0), "OK");
    /// assert!(width > 0.0);
    /// # });
    /// ```
    pub fn measure(&mut self, font: Font, text: &str) -> f32 {
        let (kind, style, size) = font.parts();
        self.glyphs.measure(kind, style, size, text)
    }

    /// Measures the byte range as [`Self::measure`] does, using all of `text` for punctuation
    /// context. The end is squeezed as in [`Self::text_in`].
    ///
    /// # Panics
    ///
    /// Panics if the range is out of bounds, reversed, or splits a character.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::Font;
    /// # cpui_render::doctest::frame(|frame| {
    /// let text = "中文——text";
    /// let width = frame.measure_in(Font::ui(14.0), text, "中文".len()..text.len());
    /// assert!(width > 0.0);
    /// # });
    /// ```
    pub fn measure_in(&mut self, font: Font, text: &str, range: Range<usize>) -> f32 {
        self.glyphs.measure_in(font.parts(), text, range)
    }

    /// Returns the advance of `c` drawn with `style`, in logical pixels.
    ///
    /// A run may draw contextual punctuation with a different font, and [`Self::advances`]
    /// gives the widths of that run as drawn.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::Font;
    /// # cpui_render::doctest::frame(|frame| {
    /// let digit = frame.advance(Font::mono(14.0), '0');
    /// let letter = frame.advance(Font::mono(14.0), 'm');
    /// assert_eq!(digit, letter);
    /// # });
    /// ```
    pub fn advance(&mut self, font: Font, c: char) -> f32 {
        let (kind, style, size) = font.parts();
        self.glyphs.lookup_styled(kind, style, size, c).advance
    }

    /// Returns the advance of each of `chars` drawn with `style` in one run, as
    /// [`Self::text`] places them, in logical pixels.
    ///
    /// Shaped text gives a cluster's advance (kerning and ligatures included) to its first
    /// character, as does an emoji sequence; the others get 0. The entries add up to
    /// [`Self::measure`] of the same text, and each running sum is where the next character
    /// is drawn.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::Font;
    /// # cpui_render::doctest::frame(|frame| {
    /// let chars: Vec<char> = "Wave".chars().collect();
    /// let advances = frame.advances(Font::ui(14.0), &chars);
    /// let width = frame.measure(Font::ui(14.0), "Wave");
    /// assert!((advances.iter().sum::<f32>() - width).abs() < 0.01);
    /// # });
    /// ```
    pub fn advances(&mut self, font: Font, chars: &[char]) -> Vec<f32> {
        let (kind, style, size) = font.parts();
        let mut out = Vec::with_capacity(chars.len());
        self.glyphs.advances(kind, style, size, chars, &mut out);
        out
    }

    /// Returns one advance per character in the byte range, as [`Self::advances`] does,
    /// using all of `text` for punctuation context. The end is squeezed as in
    /// [`Self::text_in`].
    ///
    /// # Panics
    ///
    /// Panics if the range is out of bounds, reversed, or splits a character.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::Font;
    /// # cpui_render::doctest::frame(|frame| {
    /// let text = "中文——text";
    /// let advances = frame.advances_in(Font::ui(14.0), text, "中文".len()..text.len());
    /// assert_eq!(advances.len(), 6);
    /// # });
    /// ```
    pub fn advances_in(&mut self, font: Font, text: &str, range: Range<usize>) -> Vec<f32> {
        let mut out = vec![0.0; text[range.clone()].chars().count()];
        self.glyphs.fill_advances(font.parts(), text, range, &mut out);
        out
    }

    /// Returns how far the ink of `c` drawn with `style` reaches above and below the baseline, in
    /// logical pixels, below positive; `None` for characters without ink, such as spaces.
    ///
    /// Formula layout sizes radicals, fraction bars and brackets by it.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Font, FontKind};
    /// # cpui_render::doctest::frame(|frame| {
    /// if let Some((above, below)) = frame.ink(Font::new(FontKind::Math, 20.0), '(') {
    ///     // A bracket reaches below the baseline.
    ///     assert!(above > 0.0 && below > 0.0);
    /// }
    /// assert_eq!(frame.ink(Font::ui(20.0), ' '), None);
    /// # });
    /// ```
    pub fn ink(&mut self, font: Font, c: char) -> Option<(f32, f32)> {
        let (kind, style, size) = font.parts();
        let resolved = self.glyphs.lookup_styled(kind, style, size, c);
        let s = self.scale;
        let (_, logical) = crate::text::quantize(size);
        let (quarters, size_px) = crate::text::quantize(logical * s);
        let key = GlyphKey {
            slot: resolved.slot,
            glyph: resolved.glyph,
            size: quarters,
            subpixel: 0,
            oblique: self.slanted(style, resolved.slot),
            widen: resolved.widen,
            dark: self.dark,
        };
        let glyph = self.glyphs.get(key, size_px, self.gamma)?;
        (glyph.height > 0).then(|| {
            let top = f32::from(glyph.top) / s;
            (top, f32::from(glyph.height) / s - top)
        })
    }

    /// Returns the metrics of `kind` at `size`, as [`FontSystem::metrics`](crate::FontSystem::metrics).
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::Font;
    /// # cpui_render::doctest::frame(|frame| {
    /// let metrics = frame.metrics(Font::ui(14.0));
    /// // The line height is the ascent plus the descent.
    /// let line = metrics.ascent + metrics.descent;
    /// assert!(line > 14.0 * 0.8);
    /// # });
    /// ```
    pub fn metrics(&self, font: Font) -> Metrics {
        self.glyphs.metrics(font.kind, font.size)
    }

    /// Returns whether glyphs of `slot` are slanted: italic is asked for and the font is upright,
    /// so that fallback fonts lean with the rest of the line.
    pub(crate) fn slanted(&self, style: FontStyle, slot: u8) -> bool {
        style.italic && !self.glyphs.fonts.is_italic_slot(slot)
    }

    /// Draws `c`, resolved to `slot` and `glyph`, slanted and widened as `oblique` and `widen`
    /// say; skips whitespace, controls and clear colors.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_glyph(
        &mut self,
        (oblique, widen): (bool, u8),
        size: f32,
        (x, baseline): (f32, f32),
        c: char,
        (slot, glyph): (u8, u16),
        color: Color,
        clip: Rect,
    ) {
        let color = self.faded(color);
        if color.a <= 0.0 || c.is_whitespace() || c.is_control() {
            return;
        }

        let s = self.scale;
        // Quarter-pixel positions; full-width characters and emoji snap to whole pixels.
        let quarters = if full_width(c) || self.glyphs.fonts.is_emoji_slot(slot) {
            (x * s).round() * 4.0
        } else {
            (x * s * 4.0).round()
        };
        let snapped = (quarters / 4.0).floor();
        let subpixel = (quarters - snapped * 4.0) as u8;
        let baseline_px = pixel((baseline * s).round());
        let clip = clip.intersect(self.limit).to_pixels_outer(s);

        // Quantize the size as measuring does, so glyphs match their advances.
        let (_, logical) = crate::text::quantize(size);
        let (quarters, size_px) = crate::text::quantize(logical * s);
        let key = GlyphKey {
            slot,
            glyph,
            size: quarters,
            subpixel,
            oblique,
            widen,
            dark: self.dark,
        };
        let Some(glyph) = self.glyphs.get(key, size_px, self.gamma) else {
            return;
        };

        let area = IRect::new(
            pixel(snapped) + glyph.left as i32,
            baseline_px - glyph.top as i32,
            glyph.width as i32,
            glyph.height as i32,
        );

        let (rgba, color) = if glyph.color {
            (true, (color.a.clamp(0.0, 1.0) * 255.0) as u32)
        } else {
            (false, color.argb())
        };
        let Some(pending) = self.pending.as_deref_mut() else {
            if rgba {
                self.canvas.rgba(area, &glyph.data, color, clip);
            } else {
                self.canvas.coverage(area, &glyph.data, color, clip);
            }
            return;
        };
        let seen = area.intersect(clip).intersect(self.canvas.region);
        if seen.is_empty() {
            return;
        }
        pending.bounds = Some(pending.bounds.map_or(seen, |b| b.union(seen)));
        pending.pixels += seen.pixels();
        pending.ops.push(GlyphOp {
            data: Arc::clone(&glyph.data),
            area,
            clip,
            color,
            rgba,
        });
        if pending.ops.len() >= PENDING_LIMIT {
            self.flush();
        }
    }
}

/// East Asian wide characters snap to whole pixels, so thousands of ideographs are not cached
/// once per subpixel position.
fn full_width(c: char) -> bool {
    matches!(c as u32,
        0x1100..=0x115F | 0x2E80..=0x303E | 0x3041..=0x33FF | 0x3400..=0x4DBF
        | 0x4E00..=0x9FFF | 0xA000..=0xA4CF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF
        | 0xFE30..=0xFE4F | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6 | 0x20000..=0x3FFFD)
}
