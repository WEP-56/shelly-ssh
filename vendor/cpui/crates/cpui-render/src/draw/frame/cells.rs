//! Drawing in monospaced cells: single characters, shaped clusters, emoji sequences and
//! ligature runs, each kept on its cells so that columns stay aligned.

use super::Frame;
use crate::geometry::pixel;
use crate::text::glyphs::GlyphKey;
use crate::{Color, Direction, Font, Rect, TextCluster};

impl Frame<'_> {
    /// Draws `c` in `cells` cells of `cell` logical pixels from `x`.
    ///
    /// A narrower glyph is centered in its cells. One whose advance exceeds them is kept inside
    /// them, shifting its ink to the center when it fits and scaling it down otherwise. Scaled
    /// letters and digits keep the baseline, while scaled symbols keep the vertical center of
    /// their ink. Box drawing and block elements keep their full size so lines join.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Font};
    /// # cpui_render::doctest::frame(|frame| {
    /// let clip = frame.bounds();
    /// let ink = Color::hex(0x18181b);
    /// let cell = frame.metrics(Font::mono(14.0)).cell;
    /// for (column, c) in "ls -a".chars().enumerate() {
    ///     let x = 10.0 + column as f32 * cell;
    ///     frame.cell_char(Font::mono(14.0), (x, 30.0), cell, 1, c, ink, clip);
    /// }
    /// // A wide character takes two cells.
    /// frame.cell_char(Font::mono(14.0), (10.0, 60.0), cell, 2, '中', ink, clip);
    /// # });
    /// ```
    #[allow(clippy::too_many_arguments)]
    pub fn cell_char(
        &mut self,
        font: Font,
        (x, baseline): (f32, f32),
        cell: f32,
        cells: usize,
        c: char,
        color: Color,
        clip: Rect,
    ) {
        let (kind, style, size) = font.parts();
        let width = cell * cells as f32;
        let resolved = self.glyphs.lookup_styled(kind, style, size, c);
        let synthesized = (self.slanted(style, resolved.slot), resolved.widen);
        let found = (resolved.slot, resolved.glyph);
        // Synthesized bold widens the advance, so a glyph filling its cell is judged without it.
        if resolved.font_advance <= width {
            let offset = ((width - resolved.advance) / 2.0).max(0.0);
            self.draw_glyph(
                synthesized,
                size,
                (x + offset, baseline),
                c,
                found,
                color,
                clip,
            );
        } else if joins_neighbors(c) {
            self.draw_glyph(synthesized, size, (x, baseline), c, found, color, clip);
        } else {
            self.draw_wide_cell_char(
                synthesized,
                size,
                (x, baseline),
                width,
                c,
                found,
                color,
                clip,
            );
        }
    }

    /// Fits a glyph whose advance exceeds its cells inside `x..x + width`, centering its ink when
    /// it fits and scaling down otherwise. Scaled letters and digits keep the baseline, while
    /// scaled symbols keep the vertical center of their ink.
    #[cold]
    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    fn draw_wide_cell_char(
        &mut self,
        (oblique, widen): (bool, u8),
        size: f32,
        (x, baseline): (f32, f32),
        width: f32,
        c: char,
        (slot, glyph): (u8, u16),
        color: Color,
        clip: Rect,
    ) {
        if self.faded(color).a <= 0.0 || c.is_whitespace() || c.is_control() {
            return;
        }
        let s = self.scale;
        let cell_x0 = pixel((x * s).round());
        let room = pixel(((x + width) * s).round()) - cell_x0;
        if room <= 0 {
            return;
        }
        let (orig_q, logical) = crate::text::quantize(size);
        let (quarters, size_px) = crate::text::quantize(logical * s);
        let mut key = GlyphKey {
            slot,
            glyph,
            size: quarters,
            subpixel: 0,
            oblique,
            widen,
            dark: self.dark,
        };
        let Some(measured) = self.glyphs.get(key, size_px, self.gamma) else {
            return;
        };
        let (mut left, mut width_px, mut draw_size) =
            (i32::from(measured.left), i32::from(measured.width), size);
        let orig_center = f32::from(measured.top) - f32::from(measured.height) / 2.0;
        let ink_x0 = pixel((x * s).floor()) + left;
        let ink_x1 = pixel((x * s).ceil()) + left + width_px;
        let at = if ink_x0 >= cell_x0 && ink_x1 <= cell_x0 + room {
            (x, baseline)
        } else {
            let mut draw_baseline = baseline;
            if width_px > room {
                let mut scaled_center = orig_center;
                let (q, _) = crate::text::quantize(logical * room as f32 / width_px as f32);
                let mut q = q.min(orig_q.saturating_sub(1)).max(1);
                for step in 0..3 {
                    draw_size = q as f32 / 4.0;
                    let (quarters, size_px) = crate::text::quantize(draw_size * s);
                    key.size = quarters;
                    let Some(scaled) = self.glyphs.get(key, size_px, self.gamma) else {
                        return;
                    };
                    (left, width_px) = (i32::from(scaled.left), i32::from(scaled.width));
                    scaled_center = f32::from(scaled.top) - f32::from(scaled.height) / 2.0;
                    if width_px <= room || q == 1 || step == 2 {
                        break;
                    }
                    q -= 1;
                }
                if !c.is_alphanumeric() {
                    // Keep scaled symbols vertically centered on their original ink, while letters
                    // and digits stay on the baseline.
                    let shift = pixel((scaled_center - orig_center).round());
                    draw_baseline = (pixel((baseline * s).round()) + shift) as f32 / s;
                }
            }
            let target = cell_x0 + (room - width_px) / 2;
            // Whole physical pixel pen position snaps to subpixel 0 in `draw_glyph`, reusing the
            // measured cache entry.
            ((target - left) as f32 / s, draw_baseline)
        };
        self.draw_glyph(
            (oblique, widen),
            draw_size,
            at,
            c,
            (slot, glyph),
            color,
            clip,
        );
    }

    /// Draws `text`, shaped, in `cells` cells of `cell` logical pixels from `x`, centered when
    /// narrower.
    ///
    /// For what one character cannot say: a letter with its marks, an Indic conjunct, or any
    /// cluster [`Self::clusters`] gives. The cells it needs come from its width, which its
    /// characters' widths do not tell.
    ///
    /// Scripts whose letters join, such as Devanagari, Khmer and Myanmar, read best when a
    /// whole word is drawn at once in the cells its width needs: cluster by cluster, each is
    /// centered in its own cells and gaps open inside the word.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Direction, Font};
    /// # cpui_render::doctest::frame(|frame| {
    /// let clip = frame.bounds();
    /// let ink = Color::hex(0x18181b);
    /// let font = Font::mono(14.0);
    /// let cell = frame.metrics(font).cell;
    /// let line = "ที่นี่ क्ष";
    /// let mut clusters = Vec::new();
    /// frame.clusters(font, line, Direction::of(line), |cluster| clusters.push(cluster));
    /// let mut column = 0;
    /// for cluster in clusters {
    ///     let cells = (cluster.width / cell).ceil().max(1.0) as usize;
    ///     let at = (10.0 + column as f32 * cell, 30.0);
    ///     frame.cell_text(font, at, cell, cells, &line[cluster.range], ink, clip);
    ///     column += cells;
    /// }
    /// # });
    /// ```
    #[allow(clippy::too_many_arguments)]
    pub fn cell_text(
        &mut self,
        font: Font,
        (x, baseline): (f32, f32),
        cell: f32,
        cells: usize,
        text: &str,
        color: Color,
        clip: Rect,
    ) {
        let (kind, style, size) = font.parts();
        let dir = Some(Direction::of(text));
        let natural = self.glyphs.line(kind, style, size, text, dir).width;
        let offset = ((cell * cells as f32 - natural) / 2.0).max(0.0);
        self.draw_line(
            kind,
            style,
            size,
            (x + offset, baseline),
            text,
            dir,
            color,
            clip,
        );
    }

    /// Passes the clusters of `text` to `each`, as
    /// [`FontSystem::clusters`](crate::FontSystem::clusters) does.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Direction, Font};
    /// # cpui_render::doctest::frame(|frame| {
    /// let mut count = 0;
    /// frame.clusters(Font::mono(14.0), "abc", Direction::Ltr, |_| count += 1);
    /// assert_eq!(count, 3);
    /// # });
    /// ```
    pub fn clusters(
        &mut self,
        font: Font,
        text: &str,
        dir: Direction,
        each: impl FnMut(TextCluster),
    ) {
        self.glyphs.clusters(font.parts(), text, dir, each);
    }

    /// Draws the emoji sequence `unit` in `cells` cells of `cell` logical pixels from `x`, and
    /// returns whether it was drawn.
    ///
    /// The emoji font composes it. A narrower picture is centered in the cells it needs, a wider
    /// one scaled down to fit. Returns `false`, to draw per character, for sequences with text
    /// presentation or without an emoji font.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Font};
    /// # cpui_render::doctest::frame(|frame| {
    /// let clip = frame.bounds();
    /// let ink = Color::hex(0x18181b);
    /// let cell = frame.metrics(Font::mono(14.0)).cell;
    /// let family = "👨\u{200d}👩\u{200d}👧";
    /// if !frame.cell_sequence(14.0, (10.0, 30.0), cell, 2, family, ink, clip) {
    ///     // Draw each character with `cell_char` instead.
    /// }
    /// # });
    /// ```
    #[allow(clippy::too_many_arguments)]
    pub fn cell_sequence(
        &mut self,
        size: f32,
        (x, baseline): (f32, f32),
        cell: f32,
        cells: usize,
        unit: &str,
        color: Color,
        clip: Rect,
    ) -> bool {
        let Some(shaped) = self.glyphs.shaped(unit) else {
            return false;
        };
        let room = cell * cells.max(1) as f32;
        let advance = shaped.advance() * size;
        let size = if advance > room {
            size * room / advance
        } else {
            size
        };
        let advance = advance.min(room);
        // A joined sequence may take more cells than its picture: center it in those it needs.
        let used = (advance / cell).ceil().max(1.0) * cell;
        let at = (x + (used.min(room) - advance) / 2.0, baseline);
        let base = unit.chars().next().unwrap_or(' ');
        self.draw_shaped(size, at, (&shaped, base), color, clip);
        true
    }

    /// Draws the symbol run `run` in the style `style` with the font's ligatures, one character
    /// per cell of `cell` logical pixels, and returns whether it was drawn.
    ///
    /// `(x, baseline)` is the left end of the first cell on the baseline. Ligature glyphs sit on
    /// their characters' cells, so columns stay put. Returns `false`, to draw per character, when
    /// the font has no ligature for the run or a character needs a fallback font.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Font};
    /// # cpui_render::doctest::frame(|frame| {
    /// let clip = frame.bounds();
    /// let ink = Color::hex(0x18181b);
    /// let cell = frame.metrics(Font::mono(14.0)).cell;
    /// let run = "=>";
    /// let at = (10.0, 30.0);
    /// if !frame.cell_ligatures(Font::mono(14.0), at, cell, run, ink, clip) {
    ///     for (column, c) in run.chars().enumerate() {
    ///         let x = 10.0 + column as f32 * cell;
    ///         frame.cell_char(Font::mono(14.0), (x, 30.0), cell, 1, c, ink, clip);
    ///     }
    /// }
    /// # });
    /// ```
    #[allow(clippy::too_many_arguments)]
    pub fn cell_ligatures(
        &mut self,
        font: Font,
        (x, baseline): (f32, f32),
        cell: f32,
        run: &str,
        color: Color,
        clip: Rect,
    ) -> bool {
        let (kind, style, size) = font.parts();
        let Some(ligated) = self.glyphs.ligatures(kind, style.italic, run) else {
            return false;
        };
        let chars: Vec<char> = run.chars().collect();
        for &(at, glyph, dx, dy) in &ligated.glyphs {
            let pen = (x + at as f32 * cell + dx * size, baseline - dy * size);
            let base = chars.get(at).copied().unwrap_or(' ');
            let synthesized = (self.slanted(style, ligated.slot), 0);
            self.draw_glyph(
                synthesized,
                size,
                pen,
                base,
                (ligated.slot, glyph),
                color,
                clip,
            );
        }
        true
    }
}

/// Whether `c` is drawn to reach the cell edges and join the next cell.
fn joins_neighbors(c: char) -> bool {
    matches!(
        c,
        '\u{2500}'..='\u{257f}'
            | '\u{2580}'..='\u{259f}'
            | '\u{e0a0}'..='\u{e0d7}'
            | '\u{1fb00}'..='\u{1fbff}'
    )
}

#[cfg(test)]
mod tests;
