//! Glyph cache: rasterized glyphs, advances, emoji sequences, and synthesized italic and bold.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use crate::text::emoji as sequence;
use swash::FontRef;
use swash::scale::image::Content;
use swash::scale::{Render, ScaleContext, Source, StrikeWith};
use swash::shape::ShapeContext;
use swash::zeno::{Angle, Format, Transform, Vector};
use swash::zeno::{Fill, Join, Placement, Stroke, Style};

use crate::FontKind;
use crate::cache::{FastMap, Generations};
use crate::text::font::Fonts;
use crate::text::line::{LineCache, LineCluster, is_complex};
use crate::text::punctuation::{PunctuationContext, contextual};
use crate::text::squeeze::{self, Blank, Mark};
use crate::text::{BOLD_RATIO, FontStyle, Metrics, OBLIQUE_DEGREES};

/// Soft limit of one glyph cache generation, in bytes.
///
/// The two generations swap at frame start. A frame needing more (dense CJK) keeps all of it, up
/// to four times this per generation.
pub(crate) const GLYPH_CACHE_BYTES: usize = 2 << 20;

/// Maximum advance cache entries; cleared when full.
pub(crate) const ADVANCE_CACHE_ENTRIES: usize = 1 << 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct GlyphKey {
    pub(crate) slot: u8,
    pub(crate) glyph: u16,
    /// Physical pixel font size in quarter pixels. `u16` would saturate past 16383 px.
    pub(crate) size: u32,
    /// Horizontal subpixel step: quarters of a pixel.
    pub(crate) subpixel: u8,
    /// Synthesized italic: slanted upright glyphs.
    pub(crate) oblique: bool,
    /// Synthesized weight: strokes widened by this many hundreds of weight units.
    pub(crate) widen: u8,
    /// Coverage mapped for a dark background (see [`GlyphCache::get`]).
    pub(crate) dark: bool,
}

pub(crate) struct Glyph {
    /// In physical pixels, like the three fields below.
    pub(crate) width: u16,
    pub(crate) height: u16,
    /// Offset of the left edge from the pen, rightward.
    pub(crate) left: i16,
    /// Height of the top edge above the baseline.
    pub(crate) top: i16,
    pub(crate) color: bool,
    /// 8-bit coverage, or RGBA8 for color glyphs; shared by blending threads.
    pub(crate) data: Arc<[u8]>,
}

/// Platform default for hinting, matching system text: off on macOS, on elsewhere.
const HINTING: bool = cfg!(not(target_vendor = "apple"));

pub(crate) struct GlyphCache {
    pub(crate) fonts: Fonts,
    /// Different for every font system and every change of its fonts.
    pub(crate) revision: u64,
    /// Whether outlines are hinted. Only vertical positions move, so layout is unaffected. One
    /// value per cache, hence not in [`GlyphKey`].
    pub(crate) hinting: bool,
    pub(crate) scaler: ScaleContext,
    /// Each generation is limited to [`GLYPH_CACHE_BYTES`].
    glyphs: Generations<GlyphKey, Glyph>,
    /// (slot, glyph, size × 4) to advance in logical pixels.
    pub(crate) advances: FastMap<(u8, u16, u32), f32>,
    pub(crate) shaper: ShapeContext,
    /// Shaped lines of complex text; see [`crate::text::line`].
    pub(crate) lines: LineCache,
    /// Shaped emoji sequences in new and old generations; `None` if the emoji font cannot compose
    /// one. Old hits move to the new generation.
    sequences: [FastMap<Box<str>, Option<Rc<Shaped>>>; 2],
    /// Cached because measuring [`heights`] may read outlines.
    metrics: RefCell<FastMap<(FontKind, u32), Metrics>>,
    /// (slot, glyph) to the blank half of full-width punctuation (see [`crate::text::squeeze`]).
    /// Naturally bounded.
    pub(crate) blanks: FastMap<(u8, u16), Blank>,
    /// (slot, run) to the run shaped with ligatures, in generations as `sequences`; `None` if the
    /// font substitutes nothing.
    ligated: [ligature::Cache; 2],
}

/// A number no font system has had, for [`GlyphCache::revision`].
fn next_revision() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// Maximum cached metrics; cleared when full.
const METRICS_ENTRIES: usize = 64;

/// Maximum emoji sequences per generation.
const SEQUENCE_ENTRIES: usize = 1024;

/// An emoji sequence shaped by the emoji font, in units of the font size.
#[derive(Debug)]
pub(crate) struct Shaped {
    pub(crate) slot: u8,
    /// (glyph ID, x offset, y offset, advance).
    pub(crate) glyphs: Vec<(u16, f32, f32, f32)>,
}

impl Shaped {
    /// Returns the rightmost glyph edge. Some fonts layer a picture from overlapping glyphs, so
    /// summing advances overshoots.
    pub(crate) fn advance(&self) -> f32 {
        let mut pen = 0.0;
        let mut right = 0.0f32;
        for &(_, dx, _, advance) in &self.glyphs {
            right = right.max(pen + dx + advance);
            pen += advance;
        }
        right
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Resolved {
    pub(crate) slot: u8,
    pub(crate) glyph: u16,
    /// In logical pixels, including synthesized widening.
    pub(crate) advance: f32,
    /// Font advance before synthesized widening, in logical pixels.
    pub(crate) font_advance: f32,
    /// Hundreds of weight units asked for that the font lacks: strokes are widened by them.
    pub(crate) widen: u8,
}

impl Resolved {
    pub(crate) fn mark(self, c: char) -> Option<Mark> {
        squeeze::candidate(c).then_some((self.slot, self.glyph, self.advance))
    }
}

impl GlyphCache {
    pub(crate) fn new(fonts: Fonts) -> Self {
        Self {
            fonts,
            revision: next_revision(),
            hinting: HINTING,
            scaler: ScaleContext::new(),
            glyphs: Generations::per_frame(GLYPH_CACHE_BYTES),
            advances: FastMap::default(),
            shaper: ShapeContext::new(),
            lines: Default::default(),
            sequences: Default::default(),
            metrics: RefCell::default(),
            blanks: FastMap::default(),
            ligated: Default::default(),
        }
    }

    /// Replaces the fonts, dropping everything cached for the old ones.
    pub(crate) fn set_fonts(&mut self, fonts: Fonts) {
        self.fonts = fonts;
        self.revision = next_revision();
        self.glyphs.clear();
        self.advances = FastMap::default();
        self.lines = LineCache::default();
        self.sequences = Default::default();
        self.metrics.borrow_mut().clear();
        self.blanks = FastMap::default();
        self.ligated = Default::default();
    }

    /// Returns the sequence `unit` shaped by the emoji font, cached.
    ///
    /// `None`, to draw per character, if it has text presentation (see
    /// [`sequence::presents_as_emoji`]), there is no emoji font or it lacks the first character.
    /// Without a composed glyph the result has several glyphs side by side.
    pub(crate) fn shaped(&mut self, unit: &str) -> Option<Rc<Shaped>> {
        if let Some(found) = self.sequences[0].get(unit) {
            return found.clone();
        }
        if self.sequences[0].len() >= SEQUENCE_ENTRIES {
            self.sequences.swap(0, 1);
            self.sequences[0].clear();
        }
        let shaped = match self.sequences[1].remove(unit) {
            Some(kept) => kept,
            None => sequence::presents_as_emoji(unit)
                .then(|| self.shape(unit))
                .flatten()
                .map(Rc::new),
        };
        self.sequences[0].insert(unit.into(), shaped.clone());
        shaped
    }

    fn shape(&mut self, unit: &str) -> Option<Shaped> {
        let (slot, face) = self.fonts.emoji_face()?;
        let font = face.font();
        if font.charmap().map(unit.chars().next()?) == 0 {
            return None;
        }
        let mut shape = |text: &str| {
            // Shaping at size 1 yields units of the font size.
            let mut shaper =
                self.shaper.builder(font).size(1.0).normalized_coords(&face.coords).build();
            shaper.add_str(text);
            let mut glyphs = Vec::new();
            shaper.shape_with(|cluster| {
                glyphs.extend(cluster.glyphs.iter().map(|g| (g.id, g.x, g.y, g.advance)));
            });
            // Some fonts leave empty zero-width glyphs for selectors and joiners.
            glyphs.retain(|&(id, .., advance)| id != 0 || advance > 0.0);
            glyphs
        };
        // Keycap rules vary: some fonts reject the variation selector, others require it. Try
        // without, then with, and keep the result with fewer glyphs.
        let mut glyphs = if unit.contains(sequence::KEYCAP) && unit.contains(sequence::VS16) {
            let bare = shape(&unit.replace(sequence::VS16, ""));
            let full = if bare.len() > 1 {
                shape(unit)
            } else {
                Vec::new()
            };
            if full.is_empty() || bare.len() <= full.len() {
                bare
            } else {
                full
            }
        } else {
            shape(unit)
        };
        glyphs.shrink_to_fit();
        (!glyphs.is_empty()).then_some(Shaped { slot, glyphs })
    }

    /// Returns the width of `text` in logical pixels, accounting for shaping, emoji sequences and
    /// squeezed punctuation (see [`crate::text::squeeze`]).
    pub(crate) fn measure(
        &mut self,
        kind: FontKind,
        style: FontStyle,
        size: f32,
        text: &str,
    ) -> f32 {
        self.measure_in((kind, style, size), text, 0..text.len())
    }

    pub(crate) fn measure_in(
        &mut self,
        face: (FontKind, FontStyle, f32),
        text: &str,
        range: Range<usize>,
    ) -> f32 {
        let slice = &text[range.clone()];
        let mut context = PunctuationContext::new(text);
        let (width, last) = if is_complex(slice) {
            let line = self.line_in(face, slice, (text, range.start), None);
            (line.width, line.last)
        } else {
            self.measure_run(face, &mut context, range.start, slice)
        };
        width - self.trim_after(face, &mut context, text, range.end, last)
    }

    /// Measures a slice from byte `start` using its neighbours in the full run. Also returns the
    /// last mark, which may be squeezed against what follows.
    pub(super) fn measure_run(
        &mut self,
        face: (FontKind, FontStyle, f32),
        context: &mut PunctuationContext<'_>,
        start: usize,
        slice: &str,
    ) -> (f32, Option<Mark>) {
        let mut width = 0.0;
        let mut prev = None;
        for (at, unit) in sequence::indexed_units(slice) {
            width += match unit {
                sequence::Unit::Char(c) => {
                    let resolved = self.lookup_run(face, context, start + at, c);
                    let mark = resolved.mark(c);
                    let trim = self.trim(face.2, prev, mark);
                    prev = mark;
                    resolved.advance - trim.map_or(0.0, |t| t.width)
                }
                sequence::Unit::Sequence(unit) => {
                    prev = None;
                    self.sequence_advance(face, context, start + at, unit)
                }
            };
        }
        (width, prev)
    }

    /// Returns the blank squeezed from mark `last`, which ends a range at byte `end` of `text`,
    /// against the character after it, as if that character were drawn in `face` too.
    pub(crate) fn trim_after(
        &mut self,
        face: (FontKind, FontStyle, f32),
        context: &mut PunctuationContext<'_>,
        text: &str,
        end: usize,
        last: Option<Mark>,
    ) -> f32 {
        if last.is_none() {
            return 0.0;
        }
        let Some((_, sequence::Unit::Char(c))) = sequence::indexed_units(&text[end..]).next()
        else {
            return 0.0;
        };
        if !squeeze::candidate(c) {
            return 0.0;
        }
        let next = self.lookup_run(face, context, end, c).mark(c);
        self.trim(face.2, last, next).map_or(0.0, |trim| trim.width)
    }

    /// Appends the advance of each of `chars` in logical pixels to `out`, placing them as
    /// [`Self::measure`] and drawing do, so that the entries add up to the measured width.
    ///
    /// Shaped text gives each cluster's advance to its first character; an emoji sequence also
    /// counts on its first character. The others get 0. A squeezed blank comes off the character
    /// before it, so that each running sum is where the next character starts.
    pub(crate) fn advances(
        &mut self,
        kind: FontKind,
        style: FontStyle,
        size: f32,
        chars: &[char],
        out: &mut Vec<f32>,
    ) {
        let text: String = chars.iter().collect();
        let start = out.len();
        out.resize(start + chars.len(), 0.0);
        self.fill_advances((kind, style, size), &text, 0..text.len(), &mut out[start..]);
    }

    pub(crate) fn fill_advances(
        &mut self,
        face: (FontKind, FontStyle, f32),
        text: &str,
        range: Range<usize>,
        entries: &mut [f32],
    ) {
        let (start, end) = (range.start, range.end);
        let slice = &text[range];
        let mut context = PunctuationContext::new(text);
        if is_complex(slice) {
            let line = self.line_in(face, slice, (text, start), None);
            let starts: Vec<usize> = slice.char_indices().map(|(at, _)| at).collect();
            let entry = |cluster: &LineCluster| {
                starts.partition_point(|&at| at < cluster.range.start as usize)
            };
            for cluster in &line.clusters {
                if let Some(entry) = entries.get_mut(entry(cluster)) {
                    *entry += cluster.w;
                }
            }
            // The last mark is the last cluster placed.
            let trim = self.trim_after(face, &mut context, text, end, line.last);
            if let Some(entry) = line.clusters.last().and_then(|c| entries.get_mut(entry(c))) {
                *entry -= trim;
            }
            return;
        }
        let mut index = 0;
        let mut prev = None;
        for (at, unit) in sequence::indexed_units(slice) {
            match unit {
                sequence::Unit::Char(c) => {
                    let resolved = self.lookup_run(face, &mut context, start + at, c);
                    let mark = resolved.mark(c);
                    if let Some(trim) = self.trim(face.2, prev, mark) {
                        entries[index - 1] -= trim.width;
                    }
                    prev = mark;
                    entries[index] = resolved.advance;
                    index += 1;
                }
                sequence::Unit::Sequence(unit) => {
                    prev = None;
                    entries[index] = self.sequence_advance(face, &mut context, start + at, unit);
                    index += unit.chars().count();
                }
            }
        }
        if prev.is_some() {
            entries[index - 1] -= self.trim_after(face, &mut context, text, end, prev);
        }
    }

    /// Returns the sequence advance, using the visible characters when shaping fails.
    pub(crate) fn sequence_advance(
        &mut self,
        face: (FontKind, FontStyle, f32),
        context: &mut PunctuationContext<'_>,
        at: usize,
        unit: &str,
    ) -> f32 {
        match self.shaped(unit) {
            Some(shaped) => shaped.advance() * face.2,
            None => unit
                .char_indices()
                .filter(|&(_, c)| !sequence::ignorable(c))
                .map(|(i, c)| self.lookup_run(face, context, at + i, c).advance)
                .sum(),
        }
    }

    /// Starts a frame, rotating the glyph and line caches if due (see
    /// [`Generations::per_frame`]).
    pub(crate) fn new_frame(&mut self) {
        self.glyphs.new_frame();
        self.lines.new_frame();
    }

    /// Returns the metrics of `kind` at `size` logical pixels; see
    /// [`FontSystem::metrics`](crate::FontSystem::metrics). Italics share them, as an italic with
    /// other advances is never used.
    pub(crate) fn metrics(&self, kind: FontKind, size: f32) -> Metrics {
        let key = (kind, size.to_bits());
        if let Some(&found) = self.metrics.borrow().get(&key) {
            return found;
        }
        let metrics = self.compute_metrics(kind, size);
        let mut cache = self.metrics.borrow_mut();
        if cache.len() >= METRICS_ENTRIES {
            cache.clear();
        }
        cache.insert(key, metrics);
        metrics
    }

    fn compute_metrics(&self, kind: FontKind, size: f32) -> Metrics {
        let face = self.fonts.primary_face(kind).expect("the primary font is always loaded");
        let font = face.font();
        let metrics = font.metrics(&face.coords).scale(size);
        let cell = font
            .glyph_metrics(&face.coords)
            .scale(size)
            .advance_width(font.charmap().map('0'));

        let (x_height, cap_height) = heights(font, &face.coords, size);
        Metrics {
            ascent: metrics.ascent,
            descent: metrics.descent,
            cell,
            x_height,
            cap_height,
        }
    }

    /// Resolves a glyph using its neighbours for ambiguous-width punctuation, except in
    /// monospaced text, which keeps its own.
    #[inline]
    pub(crate) fn lookup_run(
        &mut self,
        (kind, style, size): (FontKind, FontStyle, f32),
        context: &mut PunctuationContext<'_>,
        at: usize,
        c: char,
    ) -> Resolved {
        if contextual(c)
            && !self.fonts.monospaced(kind)
            && let Some(found) = context.glyph(&mut self.fonts, (kind, style), at, c)
        {
            return self.glyph_advance(size, c, found);
        }
        self.lookup_styled(kind, style, size, c)
    }

    /// Returns the slot, glyph and advance of `c` at `size` logical pixels, cached.
    ///
    /// Other weights use the font's own (see [`Fonts::resolve_weighted`]); when the font cannot
    /// get heavier, strokes are widened and so is the advance.
    pub(crate) fn lookup_styled(
        &mut self,
        kind: FontKind,
        style: FontStyle,
        size: f32,
        c: char,
    ) -> Resolved {
        let found = if style.step != 0 {
            self.fonts.resolve_weighted(kind, style.step, style.italic, c)
        } else {
            let (slot, glyph) = self.fonts.resolve(kind, style.italic, c);
            (slot, glyph, 0)
        };
        self.glyph_advance(size, c, found)
    }

    fn glyph_advance(
        &mut self,
        size: f32,
        c: char,
        (slot, glyph, widen): (u8, u16, u8),
    ) -> Resolved {
        let fonts = &self.fonts;
        let (quarters, size) = crate::text::quantize(size);
        let key = (slot, glyph, quarters);

        if self.advances.len() >= ADVANCE_CACHE_ENTRIES && !self.advances.contains_key(&key) {
            self.advances = FastMap::default();
        }

        let font_advance = *self.advances.entry(key).or_insert_with(|| {
            fonts.face(slot).map_or(0.0, |face| {
                face.font().glyph_metrics(&face.coords).scale(size).advance_width(glyph)
            })
        });
        Resolved {
            slot,
            glyph,
            advance: if c.is_whitespace() {
                font_advance
            } else {
                font_advance + size * widening(widen)
            },
            font_advance,
            widen,
        }
    }

    /// Returns the cached glyph, rasterizing if needed; `None` if it has no visible pixels.
    ///
    /// `size_px` is in physical pixels and `subpixel` is 0 to 3. Monochrome coverage is mapped
    /// through `gamma`, so draws must not map it again; `gamma` must match `key.dark`.
    pub(crate) fn get(&mut self, key: GlyphKey, size_px: f32, gamma: &[u8; 256]) -> Option<&Glyph> {
        let (fonts, scaler, hinting) = (&self.fonts, &mut self.scaler, self.hinting);
        // Empty glyphs still occupy an entry.
        let cost = |g: &Glyph| g.data.len() + std::mem::size_of::<(GlyphKey, Glyph)>();
        // Failures are cached as empty to avoid retrying every frame.
        let make = || {
            let mut glyph = rasterize(fonts, scaler, key, size_px, hinting).unwrap_or(Glyph {
                width: 0,
                height: 0,
                left: 0,
                top: 0,
                color: false,
                data: Arc::default(),
            });
            // Mapping here avoids a per-pixel lookup when drawing.
            if !glyph.color
                && let Some(data) = Arc::get_mut(&mut glyph.data)
            {
                for coverage in data {
                    *coverage = gamma[usize::from(*coverage)];
                }
            }
            glyph
        };
        let glyph = self.glyphs.get_or_insert_with(key, cost, make);
        (glyph.width > 0 && glyph.height > 0).then_some(&*glyph)
    }
}

/// Returns the stroke widening, as a share of the font size, that stands for `hundreds` of
/// weight units.
pub(crate) fn widening(hundreds: u8) -> f32 {
    f32::from(hundreds) * BOLD_RATIO / 3.0
}

/// Returns x-height and cap height in logical pixels, measured from `x` and `H` if the OS/2 table
/// (versions 0 and 1) lacks them.
pub(crate) fn heights(font: FontRef<'_>, coords: &[i16], size: f32) -> (f32, f32) {
    let metrics = font.metrics(coords).scale(size);
    let top = |stated: f32, c: char| {
        if stated > 0.0 {
            return stated;
        }
        let glyph = font.charmap().map(c);
        let mut context = ScaleContext::new();
        let mut scaler = context.builder(font).size(size).normalized_coords(coords).build();
        scaler.scale_outline(glyph).map_or(0.0, |outline| outline.bounds().max.y)
    };
    (top(metrics.x_height, 'x'), top(metrics.cap_height, 'H'))
}

/// Rasterizes the glyph of `key`; `None` without a usable outline or bitmap. System outlines are
/// never hinted.
fn rasterize(
    fonts: &Fonts,
    scaler: &mut ScaleContext,
    key: GlyphKey,
    size_px: f32,
    hinting: bool,
) -> Option<Glyph> {
    let face = fonts.face(key.slot)?;
    let dx = key.subpixel as f32 / 4.0;
    // Total widening in physical pixels: weight the font lacks plus synthesized bold.
    let widen = size_px * (face.embolden + widening(key.widen));
    if let Some(system) = &face.system {
        let slant = if key.oblique {
            OBLIQUE_DEGREES.to_radians().tan()
        } else {
            0.0
        };
        let mask = system.fill(key.glyph, size_px, dx, slant, widen)?;
        return Some(Glyph {
            width: mask.width as u16,
            height: mask.height as u16,
            left: mask.left as i16,
            top: mask.top as i16,
            color: false,
            data: mask.data.into(),
        });
    }
    let mut scaler = scaler
        .builder(face.font())
        .size(size_px)
        .hint(hinting)
        .normalized_coords(&face.coords)
        .build();
    if widen > 0.0
        && !scaler.has_color_outlines()
        && !scaler.has_color_bitmaps()
        && let Some(glyph) = rasterize_bold(&mut scaler, key, widen, dx)
    {
        return Some(glyph);
    }
    let mut image = Render::new(&[
        Source::ColorOutline(0),
        Source::ColorBitmap(StrikeWith::BestFit),
        Source::Outline,
    ])
    .format(Format::Alpha)
    .offset(Vector::new(dx, 0.0))
    // swash widens each side by the given amount.
    .embolden(widen / 2.0)
    .transform(key.oblique.then(|| {
        Transform::skew(
            Angle::from_degrees(OBLIQUE_DEGREES),
            Angle::from_degrees(0.0),
        )
    }))
    .render(&mut scaler, key.glyph)?;

    // COLR output (e.g. Segoe UI Emoji) is premultiplied; the canvas blends straight alpha.
    if matches!(image.source, Source::ColorOutline(_)) {
        unpremultiply(&mut image.data);
    }
    let p = image.placement;
    Some(Glyph {
        width: p.width as u16,
        height: p.height as u16,
        left: p.left as i16,
        top: p.top as i16,
        color: image.content == Content::Color,
        data: image.data.into(),
    })
}

/// Converts premultiplied RGBA from swash to straight alpha.
///
/// swash divides with `>> 8`, so full coverage is alpha 254. Color errors cancel in the division;
/// alpha is rescaled by 256 / 255.
pub(crate) fn unpremultiply(data: &mut [u8]) {
    for pixel in data.as_chunks_mut::<4>().0 {
        let a = u32::from(pixel[3]);
        if a == 0 {
            continue;
        }
        for c in &mut pixel[..3] {
            *c = ((u32::from(*c) * 255 + a / 2) / a).min(255) as u8;
        }
        pixel[3] = ((a * 256 + 127) / 255).min(255) as u8;
    }
}

/// Emboldens by merging the fill with a stroke of width `widen`.
///
/// Outline offsetting is avoided: it misjudges direction in composite glyphs and thins them.
fn rasterize_bold(
    scaler: &mut swash::scale::Scaler,
    key: GlyphKey,
    widen: f32,
    dx: f32,
) -> Option<Glyph> {
    let mut render = |style: Style<'_>| {
        Render::new(&[Source::Outline])
            .format(Format::Alpha)
            .style(style)
            .offset(Vector::new(dx, 0.0))
            .transform(key.oblique.then(|| {
                Transform::skew(
                    Angle::from_degrees(OBLIQUE_DEGREES),
                    Angle::from_degrees(0.0),
                )
            }))
            .render(scaler, key.glyph)
    };
    let mut stroke = Stroke::new(widen);
    stroke.join(Join::Miter);
    let mut image = render(Style::Stroke(stroke))?;
    let fill = render(Style::Fill(Fill::NonZero))?;
    let placement = image.placement;
    merge_coverage(&mut image.data, placement, &fill.data, fill.placement);
    Some(Glyph {
        width: placement.width as u16,
        height: placement.height as u16,
        left: placement.left as i16,
        top: placement.top as i16,
        color: false,
        data: image.data.into(),
    })
}

/// Merges coverage `src` into `dst` by maximum, clipping to `dst`.
fn merge_coverage(dst: &mut [u8], at: Placement, src: &[u8], from: Placement) {
    let width = at.width as usize;
    for (row, line) in src.chunks_exact((from.width as usize).max(1)).enumerate() {
        let y = i64::from(at.top) - i64::from(from.top) + row as i64;
        if y < 0 || y >= i64::from(at.height) {
            continue;
        }
        for (column, &coverage) in line.iter().enumerate() {
            let x = i64::from(from.left) - i64::from(at.left) + column as i64;
            if x < 0 || x >= i64::from(at.width) {
                continue;
            }
            let pixel = &mut dst[y as usize * width + x as usize];
            *pixel = (*pixel).max(coverage);
        }
    }
}

mod ligature;

#[cfg(test)]
mod tests;
