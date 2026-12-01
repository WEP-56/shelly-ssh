//! Pixel canvas: blending into an opaque `0xAARRGGBB` buffer.
//!
//! [`Canvas`] works in physical pixels; [`Stroke`] coordinates are logical pixels.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use crate::geometry::pixel;
use crate::parallel;

mod layer;
mod wall;
mod wide;

pub(crate) use wall::{Tinted, Wall};

/// A rectangle in physical pixels, half-open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct IRect {
    pub(crate) x0: i32,
    pub(crate) y0: i32,
    pub(crate) x1: i32,
    pub(crate) y1: i32,
}

impl IRect {
    pub(crate) fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self {
            x0: x,
            y0: y,
            x1: x.saturating_add(w),
            y1: y.saturating_add(h),
        }
    }

    /// May return an empty rectangle.
    pub(crate) fn intersect(self, other: IRect) -> IRect {
        IRect {
            x0: self.x0.max(other.x0),
            y0: self.y0.max(other.y0),
            x1: self.x1.min(other.x1),
            y1: self.y1.min(other.y1),
        }
    }

    pub(crate) fn width(self) -> usize {
        (self.x1 - self.x0).max(0) as usize
    }

    pub(crate) fn is_empty(self) -> bool {
        self.x1 <= self.x0 || self.y1 <= self.y0
    }

    /// Bounding rectangle of both, ignoring empty ones.
    pub(crate) fn union(self, other: IRect) -> IRect {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        IRect {
            x0: self.x0.min(other.x0),
            y0: self.y0.min(other.y0),
            x1: self.x1.max(other.x1),
            y1: self.y1.max(other.y1),
        }
    }

    pub(crate) fn height(self) -> usize {
        (self.y1 - self.y0).max(0) as usize
    }

    /// Half the short side.
    pub(crate) fn max_radius(self) -> f32 {
        (self.width().min(self.height()) as f32 / 2.0).max(0.0)
    }

    pub(crate) fn pixels(self) -> usize {
        self.width().saturating_mul(self.height())
    }
}

pub(crate) struct Canvas<'a> {
    /// `0xAARRGGBB` pixels in rows.
    pub(crate) px: &'a mut [u32],
    pub(crate) width: usize,
    pub(crate) height: usize,
    /// Pixels per row, possibly more than `width`; the padding is never written.
    pub(crate) stride: usize,
    /// Writable area; all drawing is clipped to it.
    pub(crate) region: IRect,
    /// Canvas row of the first row in `px`; parallel bands start further down.
    pub(crate) top: usize,
    /// Maximum threads; 1 disables parallelism.
    pub(crate) threads: usize,
}

impl<'a> Canvas<'a> {
    pub(crate) fn new(px: &'a mut [u32], width: usize, height: usize, stride: usize) -> Canvas<'a> {
        let region = IRect::new(0, 0, width as i32, height as i32);
        Canvas {
            px,
            width,
            height,
            stride,
            region,
            top: 0,
            threads: 1,
        }
    }

    pub(crate) fn limited(&mut self, region: IRect) -> Canvas<'_> {
        let region = region.intersect(self.region);
        Canvas {
            px: &mut *self.px,
            region,
            ..*self
        }
    }

    pub(crate) fn shape(&self) -> Shape {
        Shape {
            width: self.width,
            height: self.height,
            stride: self.stride,
            region: self.region,
        }
    }

    /// A canvas over the rows `px` starting at row `top`, writable only there.
    pub(crate) fn band(px: &'a mut [u32], top: usize, shape: Shape) -> Canvas<'a> {
        let rows = px.len().div_ceil(shape.stride.max(1));
        let lines = IRect::new(0, top as i32, shape.width as i32, rows as i32);
        Canvas {
            px,
            width: shape.width,
            height: shape.height,
            stride: shape.stride,
            region: shape.region.intersect(lines),
            top,
            threads: 1,
        }
    }

    /// Pixels of rows `from..to`.
    pub(crate) fn lines(&mut self, from: i32, to: i32) -> &mut [u32] {
        let start = (from as usize - self.top) * self.stride;
        let end = ((to as usize - self.top) * self.stride).min(self.px.len());
        &mut self.px[start.min(end)..end]
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Shape {
    width: usize,
    height: usize,
    stride: usize,
    region: IRect,
}

/// `x / 255` rounded, exact for `0..=65025`.
#[inline(always)]
fn div255(x: u32) -> u32 {
    (x + 128 + ((x + 128) >> 8)) >> 8
}

/// Blends the non-premultiplied `src` over `dst` with coverage `cov` (0–255); opaque result.
#[inline(always)]
fn blend(dst: u32, src: u32, cov: u32) -> u32 {
    let a = (src >> 24) & 0xff;

    if a == 0 || cov == 0 {
        return dst;
    }

    let sa = div255(a * cov);

    if sa >= 255 {
        return src | 0xff00_0000;
    }
    mix(dst, src, sa)
}

/// Blends the color of `src` over `dst` with alpha `sa` (0–255), ignoring its own alpha.
///
/// Red and blue share one multiplication in 16-bit lanes. A lane peaks at 65025 and cannot
/// overflow with the carry, so results equal per-channel [`div255`].
#[inline(always)]
fn mix(dst: u32, src: u32, sa: u32) -> u32 {
    let da = 255 - sa;
    let rb = (src & 0x00ff_00ff) * sa + (dst & 0x00ff_00ff) * da + 0x0080_0080;
    let rb = ((rb + ((rb >> 8) & 0x00ff_00ff)) >> 8) & 0x00ff_00ff;
    let g = div255(((src >> 8) & 0xff) * sa + ((dst >> 8) & 0xff) * da);
    0xff00_0000 | rb | (g << 8)
}

/// Moves the opaque `d` toward `s` by weight `a` (1/256 units, 0–256).
///
/// Red and blue share one multiplication in 16-bit lanes that peak at 65280, so results equal
/// per-channel arithmetic.
#[inline(always)]
fn lerp(d: u32, s: u32, a: u32) -> u32 {
    let da = 256 - a;
    let rb = ((d & 0x00ff_00ff) * da + (s & 0x00ff_00ff) * a) >> 8;
    let g = ((d & 0x0000_ff00) * da + (s & 0x0000_ff00) * a) >> 8;
    0xff00_0000 | (rb & 0x00ff_00ff) | (g & 0x0000_ff00)
}

/// Recovers a premultiplied pixel from the same content drawn on black and on white.
///
/// White shows through by the difference of the green channels, which gives the opacity; the
/// pixel on black is the color times the opacity.
pub(crate) fn unblend(on_black: u32, on_white: u32) -> u32 {
    let shown = ((on_white >> 8) & 0xff).saturating_sub((on_black >> 8) & 0xff);
    let alpha = 255 - shown;
    // Rounding can put a component one above the opacity, which premultiplied colors cannot.
    let channel = |shift: u32| ((on_black >> shift) & 0xff).min(alpha) << shift;
    (alpha << 24) | channel(16) | channel(8) | channel(0)
}

/// `radii`: top left, top right, bottom right, bottom left.
#[inline(always)]
fn corner_radius(radii: [f32; 4], left: bool, top: bool) -> f32 {
    match (left, top) {
        (true, true) => radii[0],
        (false, true) => radii[1],
        (false, false) => radii[2],
        (true, false) => radii[3],
    }
}

/// Signed distance to the rounded rectangle's edge, negative inside.
#[inline(always)]
fn rounded_distance(area: IRect, r: f32, px: f32, py: f32) -> f32 {
    let half_w = (area.x1 - area.x0) as f32 / 2.0;
    let half_h = (area.y1 - area.y0) as f32 / 2.0;
    let qx = (px - (area.x0 as f32 + half_w)).abs() - (half_w - r);
    let qy = (py - (area.y0 as f32 + half_h)).abs() - (half_h - r);
    let outside = (qx.max(0.0) * qx.max(0.0) + qy.max(0.0) * qy.max(0.0)).sqrt();
    outside + qx.max(qy).min(0.0) - r
}

/// Cost of blending a pixel relative to overwriting it, for sizing parallel work.
pub(crate) const BLEND_COST: usize = 8;

/// A basic stroke shape, in logical pixels.
///
/// # Examples
///
/// ```
/// # use cpui_render::{Color, Stroke};
/// # cpui_render::doctest::frame(|frame| {
/// // A check mark.
/// let check = [Stroke::Line(4.0, 9.0, 8.0, 13.0), Stroke::Line(8.0, 13.0, 16.0, 5.0)];
/// let clip = frame.bounds();
/// frame.stroke(&check, 2.0, Color::hex(0x16a34a), clip);
/// # });
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum Stroke {
    /// A line segment from `(x0, y0)` to `(x1, y1)` with round ends.
    Line(f32, f32, f32, f32),
    /// A circle around `(x, y)` with radius `r`.
    Circle(f32, f32, f32),
    /// An arc of the circle around `(x, y)` with radius `r`, from the angle `from` to `to`
    /// (radians, `from < to`).
    ///
    /// Angle 0 points right; screen y points down, so -π to 0 is the top half. The ends are round.
    Arc(f32, f32, f32, f32, f32),
}

impl Stroke {
    /// Returns the outline of a rounded rectangle as four sides and four corner arcs.
    ///
    /// `radius` should be at most half the short side of `rect` (logical pixels).
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Rect, Stroke};
    /// # cpui_render::doctest::frame(|frame| {
    /// let outline = Stroke::rounded_rect(Rect::new(10.0, 10.0, 80.0, 40.0), 6.0);
    /// let clip = frame.bounds();
    /// frame.stroke(&outline, 1.5, Color::hex(0x71717a), clip);
    /// # });
    /// ```
    pub fn rounded_rect(rect: crate::Rect, radius: f32) -> [Stroke; 8] {
        let (x, y, r) = (rect.x, rect.y, radius);
        let (right, bottom) = (rect.right(), rect.bottom());
        [
            Stroke::Line(x + r, y, right - r, y),
            Stroke::Arc(right - r, y + r, r, -FRAC_PI_2, 0.0),
            Stroke::Line(right, y + r, right, bottom - r),
            Stroke::Arc(right - r, bottom - r, r, 0.0, FRAC_PI_2),
            Stroke::Line(right - r, bottom, x + r, bottom),
            Stroke::Arc(x + r, bottom - r, r, FRAC_PI_2, PI),
            Stroke::Line(x, bottom - r, x, y + r),
            Stroke::Arc(x + r, y + r, r, -PI, -FRAC_PI_2),
        ]
    }

    /// (left, top, right, bottom) in logical pixels, without the pen width.
    fn bounds(self) -> (f32, f32, f32, f32) {
        match self {
            Stroke::Line(x0, y0, x1, y1) => (x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)),
            Stroke::Circle(cx, cy, r) | Stroke::Arc(cx, cy, r, ..) => {
                (cx - r, cy - r, cx + r, cy + r)
            }
        }
    }

    /// Physical pixels that may be covered: includes `half` the pen and 1 pixel of antialiasing.
    fn pixel_area(self, half: f32, scale: f32) -> IRect {
        let (left, top, right, bottom) = self.bounds();
        IRect {
            x0: pixel((left * scale - half - 1.0).floor()),
            y0: pixel((top * scale - half - 1.0).floor()),
            x1: pixel((right * scale + half + 1.0).ceil()),
            y1: pixel((bottom * scale + half + 1.0).ceil()),
        }
    }
}

/// Physical pixels the stroke may cover; `None` when `shapes` is empty.
pub(crate) fn stroke_area(shapes: &[Stroke], width: f32, scale: f32) -> Option<IRect> {
    let half = width * scale / 2.0;
    shapes.iter().map(|s| s.pixel_area(half, scale)).reduce(|a, b| IRect {
        x0: a.x0.min(b.x0),
        y0: a.y0.min(b.y0),
        x1: a.x1.max(b.x1),
        y1: a.y1.max(b.y1),
    })
}

/// A shape with precomputed data, avoiding per-pixel trigonometry.
struct Prepared {
    shape: Stroke,
    /// Arc ends relative to the center, in logical pixels; unused otherwise.
    ends: [(f32, f32); 2],
    /// Coverage is 0 outside it.
    area: IRect,
}

impl Prepared {
    fn new(shape: Stroke, half: f32, scale: f32) -> Self {
        let ends = match shape {
            Stroke::Arc(_, _, r, from, to) => [from, to].map(|a| (r * a.cos(), r * a.sin())),
            _ => [(0.0, 0.0); 2],
        };
        Prepared {
            shape,
            ends,
            area: shape.pixel_area(half, scale),
        }
    }

    /// Pushes the half-open spans of row `y` that may be covered.
    ///
    /// Lines and circles yield only pixels near the centerline (a circle up to two spans).
    fn row_spans(&self, y: i32, half: f32, scale: f32, out: &mut Vec<(i32, i32)>) {
        let area = self.area;
        let reach = half + 1.0;
        let yc = y as f32 + 0.5;
        let mut push = |left: f32, right: f32| {
            let (a, b) = ((left - 0.5).floor() as i32, (right + 0.5).ceil() as i32);
            let (a, b) = (a.max(area.x0), b.min(area.x1));
            if a < b {
                out.push((a, b));
            }
        };
        match self.shape {
            Stroke::Line(x0, y0, x1, y1) => {
                let (ax, ay, bx, by) = (x0 * scale, y0 * scale, x1 * scale, y1 * scale);
                let dy = by - ay;
                let (lo, hi) = if dy.abs() < 1e-3 {
                    (0.0, 1.0)
                } else {
                    let (t0, t1) = ((yc - reach - ay) / dy, (yc + reach - ay) / dy);
                    (t0.min(t1).max(0.0), t0.max(t1).min(1.0))
                };
                if lo <= hi {
                    let (xa, xb) = (ax + (bx - ax) * lo, ax + (bx - ax) * hi);
                    push(xa.min(xb) - reach, xa.max(xb) + reach);
                }
            }
            Stroke::Circle(cx, cy, r) => {
                let (cx, r) = (cx * scale, r * scale);
                let dy = (yc - cy * scale).abs();
                let outer = r + reach;
                if dy > outer {
                    return;
                }
                let wide = (outer * outer - dy * dy).sqrt();
                let inner = r - reach;
                if inner > 0.0 && dy < inner {
                    let narrow = (inner * inner - dy * dy).sqrt();
                    push(cx - wide, cx - narrow);
                    push(cx + narrow, cx + wide);
                } else {
                    push(cx - wide, cx + wide);
                }
            }
            Stroke::Arc(..) => out.push((area.x0, area.x1)),
        }
    }

    /// Distance to the centerline in logical pixels.
    fn distance(&self, px: f32, py: f32) -> f32 {
        match self.shape {
            Stroke::Line(x0, y0, x1, y1) => {
                let (dx, dy) = (x1 - x0, y1 - y0);
                let len2 = dx * dx + dy * dy;
                let t = if len2 > 0.0 {
                    (((px - x0) * dx + (py - y0) * dy) / len2).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                (px - x0 - t * dx).hypot(py - y0 - t * dy)
            }
            Stroke::Circle(cx, cy, r) => ((px - cx).hypot(py - cy) - r).abs(),
            Stroke::Arc(cx, cy, r, from, to) => {
                let angle = (py - cy).atan2(px - cx);
                // An arc's angles may lie outside the ±π range of `atan2`, so try ±2π too.
                let on_arc =
                    [angle - TAU, angle, angle + TAU].iter().any(|a| (from..=to).contains(a));

                if on_arc {
                    ((px - cx).hypot(py - cy) - r).abs()
                } else {
                    let end = |(ex, ey): (f32, f32)| (px - cx - ex).hypot(py - cy - ey);
                    end(self.ends[0]).min(end(self.ends[1]))
                }
            }
        }
    }
}

/// Row-by-row coverage of a set of stroked shapes.
///
/// A pixel measures only shapes whose area contains it, with the same result as measuring all.
pub(crate) struct StrokeRaster<'b> {
    shapes: &'b [Prepared],
    /// Indices of the shapes on the current row.
    active: &'b mut Vec<usize>,
    /// Half-open pixel spans of the current row.
    spans: &'b mut Vec<(i32, i32)>,
    /// Half the pen width in physical pixels.
    half: f32,
    scale: f32,
    /// Where any shape may have coverage, in physical pixels: [`stroke_area`].
    pub area: IRect,
}

/// Stroke buffers reused across calls.
#[derive(Default)]
pub(crate) struct RasterBuffers {
    shapes: Vec<Prepared>,
    active: Vec<usize>,
    spans: Vec<(i32, i32)>,
}

/// Buffers owned by the renderer, so drawing stops allocating once they have grown.
#[derive(Default)]
pub(crate) struct Scratch {
    /// Polygon vertices in physical pixels.
    pub(crate) points: Vec<(f32, f32)>,
    /// Coverage of one polygon row.
    pub(crate) cover: Vec<f32>,
    pub(crate) raster: RasterBuffers,
}

impl<'b> StrokeRaster<'b> {
    /// Returns `None` when `shapes` is empty.
    pub(crate) fn new(
        shapes: &[Stroke],
        width: f32,
        scale: f32,
        buffers: &'b mut RasterBuffers,
    ) -> Option<Self> {
        let area = stroke_area(shapes, width, scale)?;
        let half = width * scale / 2.0;
        let RasterBuffers {
            shapes: prepared,
            active,
            spans,
        } = buffers;
        prepared.clear();
        prepared.extend(shapes.iter().map(|&s| Prepared::new(s, half, scale)));
        Some(StrokeRaster {
            shapes: prepared,
            active,
            spans,
            half,
            scale,
            area,
        })
    }

    /// Calls `put` for each pixel of `x0..x1` in row `y` with coverage (0–255) above 0.
    fn row(&mut self, y: i32, (x0, x1): (i32, i32), mut put: impl FnMut(i32, u32)) {
        let StrokeRaster {
            shapes,
            active,
            spans,
            half,
            scale,
            ..
        } = self;
        let (half, scale) = (*half, *scale);
        active.clear();
        active.extend((0..shapes.len()).filter(|&i| {
            let a = shapes[i].area;
            a.y0 <= y && y < a.y1 && a.x0 < x1 && x0 < a.x1
        }));
        // Merge touching spans so each pixel is computed once.
        spans.clear();
        for &i in active.iter() {
            shapes[i].row_spans(y, half, scale, spans);
        }
        spans.retain_mut(|s| {
            *s = (s.0.max(x0), s.1.min(x1));
            s.0 < s.1
        });
        spans.sort_unstable();
        let mut merged = 0;
        for k in 0..spans.len() {
            if merged > 0 && spans[k].0 <= spans[merged - 1].1 {
                spans[merged - 1].1 = spans[merged - 1].1.max(spans[k].1);
            } else {
                spans[merged] = spans[k];
                merged += 1;
            }
        }
        spans.truncate(merged);
        let py = (y as f32 + 0.5) / scale;

        for &(lo, hi) in spans.iter() {
            for x in lo..hi {
                let px = (x as f32 + 0.5) / scale;
                let d = active
                    .iter()
                    .map(|&i| &shapes[i])
                    .filter(|s| s.area.x0 <= x && x < s.area.x1)
                    .map(|s| s.distance(px, py))
                    .fold(f32::MAX, f32::min);
                let cov = ((half + 0.5 - d * scale).clamp(0.0, 1.0) * 255.0) as u32;

                if cov > 0 {
                    put(x, cov);
                }
            }
        }
    }

    /// Coverage mask of [`Self::area`], one byte per pixel in rows.
    pub(crate) fn mask(mut self) -> Box<[u8]> {
        let area = self.area;
        let w = area.width();
        let mut data = vec![0u8; w * area.height()];
        for (r, y) in (area.y0..area.y1).enumerate() {
            let row = &mut data[r * w..(r + 1) * w];
            self.row(y, (area.x0, area.x1), |x, cov| {
                row[(x - area.x0) as usize] = cov as u8;
            });
        }
        data.into_boxed_slice()
    }
}

impl Canvas<'_> {
    /// Fills the canvas, forcing opacity.
    pub(crate) fn fill(&mut self, color: u32) {
        let n = (self.stride * self.height).min(self.px.len());
        let (color, stride, threads) = (color | 0xff00_0000, self.stride, self.threads);
        parallel::bands(&mut self.px[..n], stride, threads, n, |_, band| {
            band.fill(color);
        });
    }

    /// Like [`Self::fill`], skipping `covered`.
    pub(crate) fn fill_except(&mut self, color: u32, covered: Option<Covered>) {
        let Some(covered) = covered else {
            return self.fill(color);
        };
        let all = IRect {
            x0: 0,
            y0: 0,
            x1: self.width as i32,
            y1: self.height as i32,
        };
        for y in 0..self.height as i32 {
            for (a, b) in uncovered(all, Some(covered), y) {
                self.span(y, a, b).fill(color | 0xff00_0000);
            }
        }
    }

    /// Fills `background`, then `rects` in order, forcing opacity.
    ///
    /// Writes in address order: rows between rectangle edges are identical, so one is built and
    /// copied.
    pub(crate) fn fill_layered(&mut self, background: u32, rects: &[(IRect, u32)]) {
        let (stride, threads, w) = (self.stride, self.threads, self.width as i32);
        if stride == 0 {
            return;
        }
        let n = (stride * self.height).min(self.px.len());
        parallel::bands(&mut self.px[..n], stride, threads, n, |first, band| {
            let (mut y, bottom) = (first as i32, (first + band.len().div_ceil(stride)) as i32);
            while y < bottom {
                let end = rects
                    .iter()
                    .flat_map(|(r, _)| [r.y0, r.y1])
                    .filter(|&edge| edge > y)
                    .fold(bottom, i32::min);
                let from = (y as usize - first) * stride;
                let to = ((end as usize - first) * stride).min(band.len());
                let (head, rest) = band[from..to].split_at_mut(stride.min(to - from));
                head.fill(background | 0xff00_0000);
                for &(r, color) in rects {
                    let last = (w as usize).min(head.len());
                    let (a, b) = (r.x0.clamp(0, w) as usize, r.x1.clamp(0, w) as usize);
                    if r.y0 <= y && y < r.y1 && a < b.min(last) {
                        head[a..b.min(last)].fill(color | 0xff00_0000);
                    }
                }
                for line in rest.chunks_mut(stride) {
                    line.copy_from_slice(&head[..line.len()]);
                }
                y = end;
            }
        });
    }

    /// Draws a rectangle, blending unless opaque, and skips `covered`. With `tint` it writes the
    /// background image showing through instead.
    pub(crate) fn rect(
        &mut self,
        area: IRect,
        color: u32,
        clip: IRect,
        covered: Option<Covered>,
        tint: Option<Tinted<'_>>,
    ) {
        let Some(v) = self.visible(area, clip) else {
            return;
        };
        let opaque = color >> 24 == 0xff;
        let (stride, threads) = (self.stride, self.threads);
        let work = v.pixels() * if opaque { 1 } else { BLEND_COST };

        parallel::bands(
            self.lines(v.y0, v.y1),
            stride,
            threads,
            work,
            |first, band| {
                for (i, line) in band.chunks_mut(stride).enumerate() {
                    let y = v.y0 + (first + i) as i32;

                    for (a, b) in uncovered(v, covered, y) {
                        let row = &mut line[a as usize..b as usize];

                        if let Some(tint) = tint {
                            tint.write(y, a, row);
                        } else if opaque {
                            row.fill(color);
                        } else {
                            wide::mix_span(row, color, color >> 24);
                        }
                    }
                }
            },
        );
    }

    /// Draws an antialiased rounded rectangle, skipping `covered`; `tint` as in [`Self::rect`].
    ///
    /// `radii` start top left, clockwise, each capped at half the short side.
    pub(crate) fn rounded_rect(
        &mut self,
        area: IRect,
        radii: [f32; 4],
        color: u32,
        clip: IRect,
        covered: Option<Covered>,
        tint: Option<Tinted<'_>>,
    ) {
        let limit = area.max_radius();
        let radii = radii.map(|r| r.clamp(0.0, limit));

        if radii.iter().all(|&r| r <= 0.5) {
            self.rect(area, color, clip, covered, tint);
            return;
        }

        let Some(v) = self.visible(area, clip) else {
            return;
        };
        let center = (
            (area.x0 + area.x1) as f32 / 2.0,
            (area.y0 + area.y1) as f32 / 2.0,
        );
        let opaque = color >> 24 == 0xff;
        // Only the corners need distances to an arc.
        let r_max = radii.iter().copied().fold(0.0, f32::max).ceil() as i32;

        for y in v.y0..v.y1 {
            let py = y as f32 + 0.5;
            let (solid0, solid1) = if y >= area.y0 + r_max && y < area.y1 - r_max {
                (i32::MIN, i32::MAX)
            } else {
                (area.x0 + r_max, area.x1 - r_max)
            };

            for (a, b) in uncovered(v, covered, y) {
                // Left corner, solid middle (possibly empty), right corner.
                let mid0 = solid0.clamp(a, b);
                let mid1 = solid1.clamp(mid0, b);
                let row = self.span(y, a, b);
                let (left, rest) = row.split_at_mut((mid0 - a) as usize);
                let (mid, right) = rest.split_at_mut((mid1 - mid0) as usize);

                if let Some(tint) = tint {
                    tint.write(y, mid0, mid);
                } else if opaque {
                    mid.fill(color);
                } else {
                    wide::mix_span(mid, color, color >> 24);
                }

                for (start, part) in [(a, left), (mid1, right)] {
                    for (i, p) in part.iter_mut().enumerate() {
                        let px = (start + i as i32) as f32 + 0.5;
                        let r = corner_radius(radii, px < center.0, py < center.1);
                        let d = rounded_distance(area, r, px, py);
                        let cov = ((0.5 - d).clamp(0.0, 1.0) * 255.0) as u32;

                        if cov > 0 {
                            let color = tint.map_or(color, |t| t.at(start + i as i32, y));
                            *p = blend(*p, color, cov);
                        }
                    }
                }
            }
        }
    }

    /// Fills outside the corner arcs with `color`, rounding content drawn square; `tint` as in
    /// [`Self::rect`].
    ///
    /// `radius` is capped at half the short side.
    pub(crate) fn round_corners(
        &mut self,
        area: IRect,
        radius: f32,
        color: u32,
        clip: IRect,
        tint: Option<Tinted<'_>>,
    ) {
        let limit = area.max_radius();
        let r = radius.clamp(0.0, limit);
        if r <= 0.5 {
            return;
        }

        let n = r.ceil() as i32;
        let corners = [
            IRect::new(area.x0, area.y0, n, n),
            IRect::new(area.x1 - n, area.y0, n, n),
            IRect::new(area.x1 - n, area.y1 - n, n, n),
            IRect::new(area.x0, area.y1 - n, n, n),
        ];

        for corner in corners {
            let Some(v) = self.visible(corner, clip) else {
                continue;
            };

            for y in v.y0..v.y1 {
                let py = y as f32 + 0.5;

                for (i, p) in self.span(y, v.x0, v.x1).iter_mut().enumerate() {
                    let px = (v.x0 + i as i32) as f32 + 0.5;
                    let d = rounded_distance(area, r, px, py);
                    let cov = ((0.5 + d).clamp(0.0, 1.0) * 255.0) as u32;

                    if cov > 0 {
                        let color = tint.map_or(color, |t| t.at(v.x0 + i as i32, y));
                        *p = blend(*p, color, cov);
                    }
                }
            }
        }
    }

    /// Draws a rounded rectangle's shadow, fading from `blur` pixels inside the edge to `blur`
    /// outside. Skips `covered`.
    pub(crate) fn shadow(
        &mut self,
        area: IRect,
        radius: f32,
        blur: f32,
        color: u32,
        clip: IRect,
        covered: Option<Covered>,
    ) {
        let spread = pixel(blur.ceil());
        let outer = IRect {
            x0: area.x0 - spread,
            y0: area.y0 - spread,
            x1: area.x1 + spread,
            y1: area.y1 + spread,
        };
        let Some(v) = self.visible(outer, clip) else {
            return;
        };
        let r = radius.min(area.max_radius()).max(0.0);
        let alpha = ((color >> 24) & 0xff) as f32;

        // No per-pixel branch, to allow vectorizing; [`mix`] with alpha 0 changes nothing.
        for y in v.y0..v.y1 {
            let py = y as f32 + 0.5;

            for (start, end) in uncovered(v, covered, y) {
                for (i, p) in self.span(y, start, end).iter_mut().enumerate() {
                    let d = rounded_distance(area, r, (start + i as i32) as f32 + 0.5, py);

                    // Smoothstep: half strength at the edge.
                    let u = ((d / blur + 1.0) / 2.0).clamp(0.0, 1.0);
                    let a = (alpha * (1.0 - u * u * (3.0 - 2.0 * u))) as u32;
                    *p = mix(*p, color, a);
                }
            }
        }
    }

    /// Strokes `shapes`; coordinates and `width` are logical pixels.
    ///
    /// Each pixel blends once, by its nearest shape, so translucent crossings do not darken.
    pub(crate) fn stroke(
        &mut self,
        shapes: &[Stroke],
        width: f32,
        scale: f32,
        color: u32,
        clip: IRect,
        buffers: &mut RasterBuffers,
    ) {
        let Some(mut raster) = StrokeRaster::new(shapes, width, scale, buffers) else {
            return;
        };
        let Some(v) = self.visible(raster.area, clip) else {
            return;
        };

        for y in v.y0..v.y1 {
            let row = self.row(y, v);
            raster.row(y, (v.x0, v.x1), |x, cov| {
                let p = &mut row[(x - v.x0) as usize];
                *p = blend(*p, color, cov);
            });
        }
    }

    /// Draws an 8-bit coverage mask the size of `area` in `color`, without remapping coverage.
    ///
    /// # Panics
    ///
    /// Panics if `data` is shorter than the area of `area` and the visible part reaches past it.
    pub(crate) fn coverage(&mut self, area: IRect, data: &[u8], color: u32, clip: IRect) {
        let alpha = (color >> 24) & 0xff;
        let Some(v) = self.visible(area, clip).filter(|_| alpha > 0) else {
            return;
        };
        let (w, cols) = (area.width(), v.width());

        for y in v.y0..v.y1 {
            let src = (y - area.y0) as usize * w + (v.x0 - area.x0) as usize;
            let pixels = self.row(y, v).iter_mut().zip(&data[src..src + cols]);

            if alpha == 255 {
                for (p, &m) in pixels {
                    *p = mix(*p, color, u32::from(m));
                }
            } else {
                for (p, &m) in pixels {
                    *p = mix(*p, color, div255(alpha * u32::from(m)));
                }
            }
        }
    }

    /// Draws a non-premultiplied RGBA8 bitmap the size of `area` at `opacity` (0–255).
    ///
    /// # Panics
    ///
    /// Panics if `data` is shorter than 4 bytes per pixel of `area` and the visible part reaches
    /// past it.
    pub(crate) fn rgba(&mut self, area: IRect, data: &[u8], opacity: u32, clip: IRect) {
        let Some(v) = self.visible(area, clip) else {
            return;
        };
        let (w, cols) = (area.width(), v.width());

        for y in v.y0..v.y1 {
            let src = ((y - area.y0) as usize * w + (v.x0 - area.x0) as usize) * 4;

            for (p, rgba) in
                self.row(y, v).iter_mut().zip(data[src..src + cols * 4].as_chunks::<4>().0)
            {
                let [r, g, b, a] = rgba.map(u32::from);
                *p = blend(*p, (a << 24) | (r << 16) | (g << 8) | b, opacity);
            }
        }
    }

    /// Scales a non-premultiplied RGBA bitmap of `size` into `area` by nearest neighbor.
    ///
    /// # Panics
    ///
    /// Panics if `data` is shorter than 4 bytes per pixel of `size`.
    pub(crate) fn rgba_scaled(
        &mut self,
        area: IRect,
        (width, height): (usize, usize),
        data: &[u8],
        opacity: u32,
        clip: IRect,
    ) {
        let Some(v) = self.visible(area, clip) else {
            return;
        };
        if width == 0 || height == 0 {
            return;
        }
        let (w, h) = (area.width(), area.height());
        // 32-bit fraction fixed point. The step must round up, or pixels on a source boundary
        // take the previous pixel, unlike the vertical integer division.
        let step = ((width as u64) << 32).div_ceil(w as u64);
        let first = (v.x0 - area.x0) as u64 * step;
        for y in v.y0..v.y1 {
            let row = ((y - area.y0) as usize * height / h).min(height - 1);
            let line = &data[row * width * 4..(row + 1) * width * 4];
            let mut at = first;
            for p in self.row(y, v) {
                let x = ((at >> 32) as usize).min(width - 1) * 4;
                let [r, g, b, a] = [line[x], line[x + 1], line[x + 2], line[x + 3]].map(u32::from);
                *p = blend(*p, (a << 24) | (r << 16) | (g << 8) | b, opacity);
                at += step;
            }
        }
    }

    /// Fills an antialiased convex polygon (physical pixels, either winding), 4 scanlines per row.
    pub(crate) fn polygon(
        &mut self,
        points: &[(f32, f32)],
        color: u32,
        clip: IRect,
        cover: &mut Vec<f32>,
    ) {
        if points.len() < 3 {
            return;
        }
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for &(x, y) in points {
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
        let area = IRect {
            x0: pixel(x0.floor()),
            y0: pixel(y0.floor()),
            x1: pixel(x1.ceil()),
            y1: pixel(y1.ceil()),
        };
        let Some(v) = self.visible(area, clip) else {
            return;
        };
        cover.clear();
        cover.resize(v.width(), 0.0);
        for y in v.y0..v.y1 {
            cover.fill(0.0);
            for k in 0..4 {
                let sy = y as f32 + 0.125 + k as f32 * 0.25;
                // A convex polygon spans from the leftmost to the rightmost crossing.
                let (mut l, mut r) = (f32::MAX, f32::MIN);
                for (i, &(ax, ay)) in points.iter().enumerate() {
                    let (bx, by) = points[(i + 1) % points.len()];
                    if (ay <= sy) == (by <= sy) {
                        continue;
                    }
                    let x = ax + (sy - ay) / (by - ay) * (bx - ax);
                    (l, r) = (l.min(x), r.max(x));
                }
                if l >= r {
                    continue;
                }
                let (from, to) = ((l.floor() as i32).max(v.x0), (r.ceil() as i32).min(v.x1));
                for x in from..to {
                    let part = (r.min(x as f32 + 1.0) - l.max(x as f32)).clamp(0.0, 1.0);
                    cover[(x - v.x0) as usize] += part * 0.25;
                }
            }
            for (p, &c) in self.row(y, v).iter_mut().zip(cover.iter()) {
                let cov = (c.min(1.0) * 255.0).round() as u32;
                if cov > 0 {
                    *p = blend(*p, color, cov);
                }
            }
        }
    }

    fn visible(&self, area: IRect, clip: IRect) -> Option<IRect> {
        let canvas = IRect::new(0, 0, self.width as i32, self.height as i32);
        let v = area.intersect(clip).intersect(canvas).intersect(self.region);
        (!v.is_empty()).then_some(v)
    }

    fn row(&mut self, y: i32, v: IRect) -> &mut [u32] {
        self.span(y, v.x0, v.x1)
    }

    fn span(&mut self, y: i32, x0: i32, x1: i32) -> &mut [u32] {
        let start = (y as usize - self.top) * self.stride;
        &mut self.px[start + x0 as usize..start + x1 as usize]
    }
}

/// The pixels an opaque rounded rectangle is certain to cover completely.
///
/// Rows at least one radius from the top and bottom are covered whole, other rows lose one radius
/// on each side. Shadows, borders and scrims drawn beneath the rectangle can skip these pixels.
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
#[derive(Debug, Clone, Copy)]
pub struct Covered {
    area: IRect,
    /// Corner radius rounded up, at most half the short side.
    r: i32,
}

impl Covered {
    pub(crate) fn new(area: IRect, radius: f32) -> Self {
        let limit = area.max_radius();
        Covered {
            area,
            r: radius.clamp(0.0, limit).ceil() as i32,
        }
    }

    /// Covered half-open columns of row `y`, possibly empty.
    fn span(self, y: i32) -> (i32, i32) {
        let a = self.area;
        if y < a.y0 || y >= a.y1 {
            (0, 0)
        } else if y >= a.y0 + self.r && y < a.y1 - self.r {
            (a.x0, a.x1)
        } else {
            (a.x0 + self.r, a.x1 - self.r)
        }
    }
}

/// Uncovered parts of row `y` of `v`: two spans, either possibly empty.
fn uncovered(v: IRect, covered: Option<Covered>, y: i32) -> [(i32, i32); 2] {
    let Some((c0, c1)) = covered.map(|c| c.span(y)).filter(|(c0, c1)| c0 < c1) else {
        return [(v.x0, v.x1), (v.x1, v.x1)];
    };
    let left_end = c0.clamp(v.x0, v.x1);
    let right_start = c1.clamp(left_end, v.x1);
    [(v.x0, left_end), (right_start, v.x1)]
}

#[cfg(test)]
mod tests;
