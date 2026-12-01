//! Copying canvas pixels out and back: captures, tinted restores and scaled card layers.

use std::ops::Range;

use super::{Canvas, IRect, lerp, wide};

impl Canvas<'_> {
    /// Copies the pixels of `area` within the writable region into `out`, row by row, reusing its
    /// capacity; returns the area copied.
    pub(crate) fn copy_into(&self, area: IRect, out: &mut Vec<u32>) -> IRect {
        out.clear();
        let all = IRect::new(0, 0, self.width as i32, self.height as i32);
        let area = area.intersect(all).intersect(self.region);
        if area.is_empty() {
            return area;
        }
        let w = area.width();
        out.reserve(w * area.height());
        for y in area.y0..area.y1 {
            let start = (y as usize - self.top) * self.stride + area.x0 as usize;
            out.extend_from_slice(&self.px[start..start + w]);
        }
        area
    }

    /// Writes pixels copied by [`Self::copy_into`] back to `area`, within the writable region.
    pub(crate) fn paste(&mut self, area: IRect, px: &[u32]) {
        for (dst, src) in self.paste_rows(area, px) {
            self.px[dst].copy_from_slice(&px[src]);
        }
    }

    /// Like [`Self::paste`], moving each pixel toward `tint` (non-premultiplied `0xAARRGGBB`) by
    /// its alpha, in the same pass.
    pub(crate) fn paste_tinted(&mut self, area: IRect, px: &[u32], tint: u32) {
        let a = (tint >> 24) * 256 / 255;
        if a == 0 {
            self.paste(area, px);
            return;
        }
        for (dst, src) in self.paste_rows(area, px) {
            wide::lerp_to_color(&mut self.px[dst], &px[src], tint, a);
        }
    }

    /// Row ranges for writing `px` (rows `area` wide) back to `area`: in the canvas and in `px`.
    ///
    /// Both are clipped first, so an `area` reaching outside never wraps into the next row. Yields
    /// nothing when the length of `px` does not match `area`.
    fn paste_rows(
        &self,
        area: IRect,
        px: &[u32],
    ) -> impl Iterator<Item = (Range<usize>, Range<usize>)> + use<> {
        let w = area.width();
        let all = IRect::new(0, 0, self.width as i32, self.height as i32);
        let clipped = area.intersect(all).intersect(self.region);
        let valid = !area.is_empty() && !clipped.is_empty() && px.len() == w * area.height();
        let rows = if valid { clipped.y0..clipped.y1 } else { 0..0 };
        let (stride, top, cw) = (self.stride, self.top, clipped.width());
        let dx = (clipped.x0 - area.x0).max(0) as usize;
        rows.map(move |y| {
            let dst = (y as usize - top) * stride + clipped.x0 as usize;
            let src = (y - area.y0) as usize * w + dx;
            (dst..dst + cw, src..src + cw)
        })
    }

    /// Blends `layer` (pixels of `area`, row by row) over the canvas as a rounded rectangle.
    ///
    /// The rectangle has corner radius `radius` (physical pixels), is scaled by `scale` about its
    /// center and blended at `opacity` (0–1) in one pass, so a translucent card does not show its
    /// own borders. Pixels outside the scaled corners stay. Scaling samples bilinearly: each row
    /// is mixed vertically first, then sampled horizontally. Does nothing unless `area` lies
    /// within the canvas and `layer` matches it.
    pub(crate) fn blend_layer(
        &mut self,
        area: IRect,
        layer: &[u32],
        opacity: f32,
        scale: f32,
        radius: f32,
    ) {
        let all = IRect::new(0, 0, self.width as i32, self.height as i32);
        let (w, h) = (area.width(), area.height());
        if area.intersect(all) != area || area.is_empty() || layer.len() != w * h {
            return;
        }
        // Writable columns, relative to `area`.
        let lo = (self.region.x0 - area.x0).clamp(0, w as i32) as usize;
        let hi = (self.region.x1 - area.x0).clamp(lo as i32, w as i32) as usize;
        let opacity = opacity.clamp(0.0, 1.0);
        let scale = scale.max(0.01);
        let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
        // The scaled rectangle keeps its center.
        let (hw, hh, r) = (cx * scale, cy * scale, radius * scale);
        // Per column or row: the sampled pixel, its neighbor and the neighbor's weight (1/256).
        let samples = |n: usize, c: f32| -> Vec<(usize, usize, u32)> {
            (0..n)
                .map(|i| {
                    let s = (c + (i as f32 + 0.5 - c) / scale - 0.5).clamp(0.0, (n - 1) as f32);
                    let i0 = s.floor() as usize;
                    (i0, (i0 + 1).min(n - 1), ((s - i0 as f32) * 256.0) as u32)
                })
                .collect()
        };
        let (xs, ys) = (samples(w, cx), samples(h, cy));
        let scaled = (scale - 1.0).abs() >= 1e-4;
        let full = (opacity * 256.0).round() as u32;
        // Coverage (1/256) at the edge and corners, from the distance of the pixel center.
        let edge = |px: f32, py: f32| {
            let qx = px - (hw - r);
            let qy = py - (hh - r);
            let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r;
            (opacity * (0.5 - d).clamp(0.0, 1.0) * 256.0).round() as u32
        };
        let columns = if scaled { w } else { 0 };
        let (mut blended, mut before, mut after) = (
            vec![0u32; columns],
            vec![0u32; columns],
            vec![0u32; columns],
        );
        let weights: Vec<u32> = xs.iter().map(|&(_, _, fx)| fx).collect();

        for (y, &(y0, y1, fy)) in ys.iter().enumerate() {
            let line = area.y0 + y as i32;
            let py = (y as f32 + 0.5 - cy).abs();
            if line < self.region.y0 || line >= self.region.y1 || py > hh + 1.0 {
                continue;
            }
            // Columns more than a pixel inside the edges and outside the corners.
            let half = if py >= hh - 1.0 {
                0.0
            } else if py < hh - r - 1.0 {
                hw - 1.0
            } else {
                hw - r - 1.0
            };
            let inner = if half > 0.0 {
                let from = ((cx - half - 0.5).floor() as isize + 1).clamp(0, w as isize) as usize;
                let to = ((cx + half - 0.5).ceil() as isize).clamp(0, w as isize) as usize;
                (from, to.max(from))
            } else {
                (w, w)
            };
            let (m0, m1) = (inner.0.clamp(lo, hi), inner.1.clamp(lo, hi));
            let source: &[u32] = if scaled {
                let (top, bottom) = (&layer[y0 * w..][..w], &layer[y1 * w..][..w]);
                wide::lerp_rows(&mut blended, top, bottom, fy);
                &blended
            } else {
                &layer[y * w..][..w]
            };
            let sample = |x: usize| {
                if scaled {
                    let (x0, x1, fx) = xs[x];
                    lerp(source[x0], source[x1], fx)
                } else {
                    source[x]
                }
            };
            let start = (line as usize - self.top) * self.stride + area.x0 as usize;
            let row = &mut self.px[start..][..w];

            let middle = &mut row[m0..m1];
            if scaled {
                // Gather both neighbors first, so the blending loop reads contiguous memory.
                let (span, fxs) = (&xs[m0..m1], &weights[m0..m1]);
                let (first, second) = (&mut before[..span.len()], &mut after[..span.len()]);
                for ((a, b), &(x0, x1, _)) in first.iter_mut().zip(&mut *second).zip(span) {
                    (*a, *b) = (source[x0], source[x1]);
                }
                wide::lerp_pairs_onto(middle, first, second, fxs, full);
            } else {
                wide::lerp_onto(middle, &source[m0..m1], full);
            }
            for x in (lo..m0).chain(m1..hi) {
                let px = (x as f32 + 0.5 - cx).abs();
                if px > hw + 1.0 {
                    continue;
                }
                let a = edge(px, py);
                if a > 0 {
                    row[x] = lerp(row[x], sample(x), a);
                }
            }
        }
    }

    /// Fills `area` with a checkerboard of `cell`-pixel squares, `first` at the top left.
    ///
    /// Both colors must be opaque. Each row is filled in runs, square by square.
    pub(crate) fn checker(
        &mut self,
        area: IRect,
        cell: usize,
        (first, second): (u32, u32),
        clip: IRect,
    ) {
        let Some(v) = self.visible(area, clip) else {
            return;
        };
        let cell = cell.max(1);
        for y in v.y0..v.y1 {
            let parity = (y - area.y0) as usize / cell;
            let row = self.span(y, v.x0, v.x1);
            let mut x = v.x0;
            while x < v.x1 {
                let col = (x - area.x0) as usize / cell;
                let end = (area.x0 + ((col + 1) * cell) as i32).min(v.x1);
                let color = if (col + parity).is_multiple_of(2) {
                    first
                } else {
                    second
                };
                row[(x - v.x0) as usize..(end - v.x0) as usize].fill(color);
                x = end;
            }
        }
    }
}

#[cfg(test)]
mod tests;
