//! Shaped lines: bidirectional reordering and shaping by font and script.
//!
//! Complex text (see [`is_complex`]) goes through here. Other left-to-right text (digits,
//! punctuation, CJK, emoji) is laid out per character.

use std::ops::Range;
use std::rc::Rc;

use swash::shape::Direction as ShapeDirection;
use swash::text::{BidiClass, Category, Codepoint, Script};
use unicode_bidi::{BidiInfo, Level};
use unicode_segmentation::UnicodeSegmentation;

use crate::text::emoji as sequence;

use crate::FontKind;
use crate::cache::FastMap;
use crate::text::FontStyle;
use crate::text::glyphs::GlyphCache;
use crate::text::glyphs::widening;

/// The direction of a paragraph: the order in which its text runs.
///
/// A paragraph takes the direction of its first letter with a strong direction; text without
/// such a letter runs left to right. A wrapped paragraph passes its direction to each of its
/// lines, so that a line starting with a Latin word in an Arabic paragraph still runs right to
/// left.
///
/// # Examples
///
/// ```
/// # use cpui_render::Direction;
/// assert_eq!(Direction::of("Hello"), Direction::Ltr);
/// assert_eq!(Direction::of("שלום world"), Direction::Rtl);
/// ```
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Direction {
    /// Left to right, as in English and Chinese.
    #[default]
    Ltr,
    /// Right to left, as in Arabic and Hebrew.
    Rtl,
}

impl Direction {
    /// The direction of the paragraph `text`: that of its first letter with a strong direction.
    pub fn of(text: &str) -> Direction {
        if !is_complex(text) {
            return Direction::Ltr;
        }
        match unicode_bidi::get_base_direction(text) {
            unicode_bidi::Direction::Rtl => Direction::Rtl,
            _ => Direction::Ltr,
        }
    }

    /// Whether the direction is right to left.
    pub fn is_rtl(self) -> bool {
        self == Direction::Rtl
    }
}

/// Returns whether `text` needs shaping.
pub(crate) fn is_complex(text: &str) -> bool {
    // Letters need kerning and ligatures. Non-ASCII UTF-8 lead bytes are at least 0xC2.
    text.bytes().any(|b| b.is_ascii_alphabetic())
        || (text.bytes().any(|b| b >= 0xC2) && text.chars().any(complex_char))
}

fn complex_char(c: char) -> bool {
    match c as u32 {
        0..0x80 => false,
        // Accented Latin, Greek, Cyrillic and other alphabets.
        0x80..0x590 => c.is_alphabetic(),
        // CJK, kana, Hangul syllables, full-width forms and emoji.
        0x2E80..0xA000 | 0xAC00..0xD7B0 | 0xF900..0xFB00 | 0xFE30..0xFE50 | 0xFF00..0xFFF0 => false,
        0x1F000..0x1FB00 | 0x20000..0x40000 => false,
        // Thai and Lao: vowel and tone marks sit on their base letter.
        0x0E00..0x0F00 => true,
        0x2000..0x2070 => matches!(c as u32, 0x200E | 0x200F | 0x202A..0x202F | 0x2066..0x206A),
        _ => {
            let props = c.properties();
            matches!(
                props.bidi_class(),
                BidiClass::R | BidiClass::AL | BidiClass::AN
            ) || props.script().is_complex()
        }
    }
}

/// A glyph of a shaped line, in logical pixels.
#[derive(Debug, Clone, Copy)]
pub(crate) struct LineGlyph {
    pub(crate) slot: u8,
    pub(crate) id: u16,
    /// From the line start.
    pub(crate) x: f32,
    /// Upward from the baseline.
    pub(crate) y: f32,
    /// First character of the cluster.
    pub(crate) base: char,
}

/// An indivisible piece of the source text and its place in the line.
#[derive(Debug, Clone)]
pub(crate) struct LineCluster {
    /// Byte range in the source.
    pub(crate) range: Range<u32>,
    /// Left edge from the line start.
    pub(crate) x: f32,
    pub(crate) w: f32,
    /// In a right-to-left run.
    pub(crate) rtl: bool,
}

/// A piece of shaped text that cannot be divided: what a caret steps over and what a cell of
/// a grid holds.
///
/// It follows the script, not only the characters: a base letter with its marks, the letters
/// of an Indic conjunct, or a Myanmar kinzi with the consonant it sits on are one cluster each,
/// where grapheme rules alone would split some of them.
///
/// # Examples
///
/// ```
/// use cpui_render::{Direction, Font, FontSet, FontSystem, TextCluster};
///
/// # fn main() -> Result<(), cpui_render::Error> {
/// let fonts = FontSystem::new(&FontSet::default())?;
/// let mut clusters: Vec<TextCluster> = Vec::new();
/// fonts.clusters(Font::ui(14.0), "ab", Direction::Ltr, |cluster| clusters.push(cluster));
/// assert_eq!(clusters.len(), 2);
/// assert_eq!(clusters[1].range, 1..2);
/// assert!(clusters[1].x >= clusters[0].x + clusters[0].width - 0.5);
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct TextCluster {
    /// The bytes of the text it covers.
    pub range: Range<usize>,
    /// Its left edge from the left end of the line, in logical pixels.
    pub x: f32,
    /// Its width in logical pixels.
    pub width: f32,
    /// Whether it lies in a right-to-left run.
    pub rtl: bool,
}

/// A shaped line in visual order.
#[derive(Debug, Default)]
pub(crate) struct ShapedLine {
    /// Paragraph direction.
    pub(crate) dir: Direction,
    pub(crate) width: f32,
    /// Left to right.
    pub(crate) glyphs: Vec<LineGlyph>,
    /// Left to right.
    pub(crate) clusters: Vec<LineCluster>,
}

/// Lines per cache generation, counting each parameter set separately. A fuller generation
/// rotates when the renderer draws its next frame, so a frame that shapes more keeps what it
/// needs.
const LINE_ENTRIES: usize = 512;

/// Lines that rotate a generation at once, bounding memory when one frame shapes more, or when
/// text is measured without frames being drawn.
const LINE_HARD_LIMIT: usize = 4 * LINE_ENTRIES;

/// Kind, style style, quarter-pixel size and forced direction (`None`: from content).
type LineParams = (FontKind, FontStyle, u32, Option<Direction>);

type Generation = FastMap<Box<str>, Vec<(LineParams, Rc<ShapedLine>)>>;

/// Two-generation cache, rotated per frame like the glyph cache; reused old lines move back.
#[derive(Default)]
pub(crate) struct LineCache {
    generations: [Generation; 2],
    /// Lines, not texts, so one text at many sizes (animation) is bounded too.
    count: usize,
}

impl LineCache {
    /// Starts a frame, rotating if the new generation holds more than [`LINE_ENTRIES`] lines.
    pub(crate) fn new_frame(&mut self) {
        if self.count > LINE_ENTRIES {
            self.rotate();
        }
    }

    fn rotate(&mut self) {
        self.generations.swap(0, 1);
        self.generations[0].clear();
        self.count = 0;
    }
}

/// Returns the x of byte `index` in cluster `c`, dividing it evenly among its characters.
fn edge(text: &str, c: &LineCluster, index: usize) -> f32 {
    let range = c.range.start as usize..c.range.end as usize;
    let total = text[range.clone()].chars().count().max(1);
    let before = text[range.start..index.clamp(range.start, range.end)].chars().count();
    let f = before as f32 / total as f32;
    if c.rtl {
        c.x + c.w * (1.0 - f)
    } else {
        c.x + c.w * f
    }
}

impl ShapedLine {
    /// Returns the caret x at byte `index`, on the side of the preceding character; at 0, the
    /// leading side of the first.
    pub(crate) fn caret_x(&self, text: &str, index: usize) -> f32 {
        let at =
            |c: &&LineCluster| (c.range.start as usize) < index && index <= c.range.end as usize;
        if let Some(c) = self.clusters.iter().find(at) {
            return edge(text, c, index);
        }
        let start = |c: &&LineCluster| c.range.start as usize == index;
        if let Some(c) = self.clusters.iter().find(start) {
            return edge(text, c, index);
        }
        if self.dir.is_rtl() { self.width } else { 0.0 }
    }

    /// Returns the caret byte position nearest to `x`.
    pub(crate) fn index_at(&self, text: &str, x: f32) -> usize {
        let Some(c) = self.clusters.iter().find(|c| x < c.x + c.w).or(self.clusters.last()) else {
            return 0;
        };
        let range = c.range.start as usize..c.range.end as usize;
        let mut f = if c.w > 0.0 {
            ((x - c.x) / c.w).clamp(0.0, 1.0)
        } else {
            0.0
        };
        if c.rtl {
            f = 1.0 - f;
        }
        let chars = &text[range.clone()];
        let k = (f * chars.chars().count() as f32).round() as usize;
        chars.char_indices().nth(k).map_or(range.end, |(i, _)| range.start + i)
    }

    /// Passes the horizontal spans of byte `range` to `span`, left to right, merged if adjacent.
    pub(crate) fn spans(&self, text: &str, range: Range<usize>, mut span: impl FnMut(f32, f32)) {
        let mut open: Option<(f32, f32)> = None;
        for c in &self.clusters {
            let (lo, hi) = (
                range.start.max(c.range.start as usize),
                range.end.min(c.range.end as usize),
            );
            if lo >= hi {
                continue;
            }
            let (a, b) = (edge(text, c, lo), edge(text, c, hi));
            let (a, b) = (a.min(b), a.max(b));
            open = match open {
                Some((x0, x1)) if (a - x1).abs() < 0.01 => Some((x0, b)),
                Some((x0, x1)) => {
                    span(x0, x1);
                    Some((a, b))
                }
                None => Some((a, b)),
            };
        }
        if let Some((x0, x1)) = open {
            span(x0, x1);
        }
    }
}

/// A run of one font and script: byte range, slot, script.
type Piece = (Range<usize>, u8, Script);

/// Part of a bidi run, by byte range: text or an emoji sequence.
enum Segment {
    Text(Range<usize>),
    Emoji(Range<usize>),
}

/// A cluster from swash: byte range and glyphs (ID, x offset, y offset, advance).
type RawCluster = (Range<u32>, Vec<(u16, f32, f32, f32)>);

impl GlyphCache {
    /// Passes the clusters of `text`, shaped as one line in direction `dir`, to `each`, from
    /// left to right.
    pub(crate) fn clusters(
        &mut self,
        (kind, style, size): (FontKind, FontStyle, f32),
        text: &str,
        dir: Direction,
        mut each: impl FnMut(TextCluster),
    ) {
        let line = self.line(kind, style, size, text, Some(dir));
        for cluster in &line.clusters {
            each(TextCluster {
                range: cluster.range.start as usize..cluster.range.end as usize,
                x: cluster.x,
                width: cluster.w,
                rtl: cluster.rtl,
            });
        }
    }

    /// Returns `text` shaped in direction `dir` (`None`: from content), cached.
    pub(crate) fn line(
        &mut self,
        kind: FontKind,
        style: FontStyle,
        size: f32,
        text: &str,
        dir: Option<Direction>,
    ) -> Rc<ShapedLine> {
        let (quarters, size) = crate::text::quantize(size);
        let params = (kind, style, quarters, dir);
        let find = |v: &Vec<(LineParams, Rc<ShapedLine>)>| {
            v.iter().find(|(p, _)| *p == params).map(|(_, l)| l.clone())
        };
        if let Some(found) = self.lines.generations[0].get(text).and_then(find) {
            return found;
        }
        if self.lines.count >= LINE_HARD_LIMIT {
            self.lines.rotate();
        }
        let line = match self.lines.generations[1].get(text).and_then(find) {
            Some(kept) => kept,
            None => Rc::new(self.shape_line(kind, style, size, text, dir)),
        };
        let entry = self.lines.generations[0].entry(text.into()).or_default();
        entry.push((params, line.clone()));
        self.lines.count += 1;
        line
    }

    fn shape_line(
        &mut self,
        kind: FontKind,
        style: FontStyle,
        size: f32,
        text: &str,
        dir: Option<Direction>,
    ) -> ShapedLine {
        let level = dir.map(|d| {
            if d.is_rtl() {
                Level::rtl()
            } else {
                Level::ltr()
            }
        });
        let info = BidiInfo::new(text, level);
        let mut line = ShapedLine {
            dir: match info.paragraphs.first() {
                Some(p) if p.level.is_rtl() => Direction::Rtl,
                Some(_) => Direction::Ltr,
                None => dir.unwrap_or_default(),
            },
            ..ShapedLine::default()
        };
        let mut pen = 0.0;
        // Previous character for punctuation squeezing, tracked in left-to-right runs only.
        let mut prev = None;
        for para in &info.paragraphs {
            let (levels, runs) = info.visual_runs(para, para.range.clone());
            for run in runs {
                let rtl = levels[run.start].is_rtl();
                let face = (kind, style, size);
                let segments = self.segments(text, run);
                for i in 0..segments.len() {
                    match &segments[if rtl { segments.len() - 1 - i } else { i }] {
                        Segment::Emoji(range) => {
                            pen =
                                self.place_sequence(size, text, range.clone(), rtl, pen, &mut line);
                            prev = None;
                        }
                        Segment::Text(range) => {
                            let pieces = self.pieces((kind, style.italic), text, range.clone());
                            for i in 0..pieces.len() {
                                let piece = &pieces[if rtl { pieces.len() - 1 - i } else { i }];
                                let at = (rtl, pen);
                                pen = self.shape_piece(face, text, piece, at, &mut prev, &mut line);
                            }
                        }
                    }
                }
            }
        }
        line.width = pen;
        line.glyphs.shrink_to_fit();
        line.clusters.shrink_to_fit();
        line
    }

    /// Splits `run` into text and composed emoji sequences, in logical order, as per-character
    /// layout does (see [`GlyphCache::shaped`]).
    fn segments(&mut self, text: &str, run: Range<usize>) -> Vec<Segment> {
        let mut segments: Vec<Segment> = Vec::new();
        let mut at = run.start;
        for unit in sequence::units(&text[run]) {
            let (len, emoji) = match unit {
                sequence::Unit::Char(c) => (c.len_utf8(), false),
                sequence::Unit::Sequence(unit) => (unit.len(), self.shaped(unit).is_some()),
            };
            let range = at..at + len;
            at += len;
            match segments.last_mut() {
                Some(Segment::Text(text)) if !emoji => text.end = range.end,
                _ if emoji => segments.push(Segment::Emoji(range)),
                _ => segments.push(Segment::Text(range)),
            }
        }
        segments
    }

    /// Places an emoji sequence at `pen` and returns the new pen position.
    fn place_sequence(
        &mut self,
        size: f32,
        text: &str,
        range: Range<usize>,
        rtl: bool,
        pen: f32,
        line: &mut ShapedLine,
    ) -> f32 {
        let unit = &text[range.clone()];
        let Some(shaped) = self.shaped(unit) else {
            return pen;
        };
        let base = unit.chars().next().unwrap_or(' ');
        let mut x = pen;
        for &(id, dx, dy, advance) in &shaped.glyphs {
            line.glyphs.push(LineGlyph {
                slot: shaped.slot,
                id,
                x: x + dx * size,
                y: dy * size,
                base,
            });
            x += advance * size;
        }
        let width = shaped.advance() * size;
        line.clusters.push(LineCluster {
            range: range.start as u32..range.end as u32,
            x: pen,
            w: width,
            rtl,
        });
        pen + width
    }

    /// Splits `run` by font and script, in logical order.
    ///
    /// Marks and format characters follow the preceding one; script-neutral characters stay in
    /// the current piece if its font has them.
    fn pieces(
        &mut self,
        (kind, italic): (FontKind, bool),
        text: &str,
        run: Range<usize>,
    ) -> Vec<Piece> {
        let mut pieces: Vec<Piece> = Vec::new();
        for (i, c) in text[run.clone()].char_indices() {
            let at = run.start + i;
            let end = at + c.len_utf8();
            let props = c.properties();
            let script = props.script();
            let common = matches!(script, Script::Common | Script::Inherited);
            if let Some((range, slot, piece_script)) = pieces.last_mut() {
                let attached = matches!(
                    props.category(),
                    Category::NonspacingMark
                        | Category::EnclosingMark
                        | Category::SpacingMark
                        | Category::Format
                );
                let kept = common
                    && self.fonts.face(*slot).is_some_and(|f| f.font().charmap().map(c) != 0);
                if attached || kept {
                    range.end = end;
                    continue;
                }
                let (next, _) = self.fonts.resolve(kind, italic, c);
                let same_script = common || *piece_script == script;
                if next == *slot && same_script {
                    range.end = end;
                    continue;
                }
                if next == *slot && matches!(piece_script, Script::Common | Script::Inherited) {
                    *piece_script = script;
                    range.end = end;
                    continue;
                }
                pieces.push((at..end, next, script));
            } else {
                let (slot, _) = self.fonts.resolve(kind, italic, c);
                pieces.push((at..end, slot, script));
            }
        }
        pieces
    }

    /// Shapes a piece, appends it in visual order and returns the new pen position. `prev` drives
    /// punctuation squeezing (see [`crate::text::squeeze`]).
    fn shape_piece(
        &mut self,
        (kind, style, size): (FontKind, FontStyle, f32),
        text: &str,
        (range, slot, script): &Piece,
        (rtl, mut pen): (bool, f32),
        prev: &mut Option<char>,
        line: &mut ShapedLine,
    ) -> f32 {
        // Shape with the font's own weight where it covers the piece, else widen the strokes.
        let source = &text[range.clone()];
        let step = if self.fonts.is_emoji_slot(*slot) {
            0
        } else {
            style.step
        };
        let own = (step != 0).then(|| self.fonts.weighted(*slot, step)).flatten();
        let (slot, widen) = match own.filter(|&own| self.fonts.covers(*slot, own, source)) {
            Some(own) => (own, 0),
            None => (*slot, step.max(0) as u8),
        };
        let Some(face) = self.fonts.face(slot) else {
            return pen;
        };
        let direction = if rtl {
            ShapeDirection::RightToLeft
        } else {
            ShapeDirection::LeftToRight
        };
        // No ligatures in monospaced text: `->` and `!=` stay literal and aligned. Only for the
        // alphabets code is written in: other scripts need these features to join letters and
        // place marks.
        let literal = matches!(
            script,
            Script::Latin | Script::Greek | Script::Cyrillic | Script::Common | Script::Inherited
        );
        let ligatures = u16::from(!(literal && self.fonts.monospaced(kind)));
        let mut shaper = self
            .shaper
            .builder(face.font())
            .script(*script)
            .direction(direction)
            .size(size)
            .normalized_coords(&face.coords)
            .features([("liga", ligatures), ("calt", ligatures)])
            .build();
        shaper.add_str(source);
        let mut clusters: Vec<RawCluster> = Vec::new();
        shaper.shape_with(|c| {
            let source = c.source.start + range.start as u32..c.source.end + range.start as u32;
            let glyphs = c.glyphs.iter().map(|g| (g.id, g.x, g.y, g.advance));
            clusters.push((source, glyphs.collect()));
        });
        if rtl {
            clusters.reverse();
        }
        let wider = size * widening(widen);
        for (source, glyphs) in clusters {
            let cluster = &text[source.start as usize..source.end as usize];
            let base = cluster.chars().next().unwrap_or(' ');
            let mut x = pen;
            // Trimming the previous mark's right blank also moves the boundary back.
            let trim = (!rtl)
                .then(|| prev.and_then(|p| self.trim(kind, style, size, p, base)))
                .flatten();
            if let Some(trim) = trim {
                pen -= trim.width;
                if trim.first {
                    x = pen;
                    if let Some(last) = line.clusters.last_mut() {
                        last.w -= trim.width;
                    }
                }
            }
            // Right-to-left pieces are placed out of logical order: nothing squeezes against them.
            *prev = cluster.chars().next_back().filter(|_| !rtl);
            // Skip selectors and joiners: fonts lacking them shape missing-glyph boxes.
            let marked = cluster.chars().any(sequence::ignorable);
            for (id, dx, dy, advance) in glyphs {
                if marked && id == 0 {
                    continue;
                }
                line.glyphs.push(LineGlyph {
                    slot,
                    id,
                    x: pen + dx,
                    y: dy,
                    base,
                });
                pen += advance;
            }
            if !base.is_whitespace() {
                pen += wider;
            }
            line.clusters.push(LineCluster {
                range: source,
                x,
                w: pen - x,
                rtl,
            });
        }
        pen
    }

    /// Returns the caret byte position nearest to `x` from the line start.
    pub(crate) fn index_at(
        &mut self,
        kind: FontKind,
        style: FontStyle,
        size: f32,
        text: &str,
        dir: Direction,
        x: f32,
    ) -> usize {
        if needs_line(text, dir) {
            return self.line(kind, style, size, text, Some(dir)).index_at(text, x);
        }
        // `pen` is where the next cluster draws; squeezing moves the boundary with it.
        let mut pen = 0.0;
        let mut prev: Option<char> = None;
        for (at, g) in text.grapheme_indices(true) {
            let first = g.chars().next().unwrap_or(' ');
            let mut left = pen;
            if let Some(trim) = prev.and_then(|p| self.trim(kind, style, size, p, first)) {
                pen -= trim.width;
                if trim.first {
                    left = pen;
                }
            }
            let right = pen + self.measure(kind, style, size, g);
            if x < (left + right) / 2.0 {
                return at;
            }
            pen = right;
            prev = g.chars().next_back();
        }
        text.len()
    }

    /// Returns the caret x at byte `index`, from the line start.
    pub(crate) fn caret_x(
        &mut self,
        kind: FontKind,
        style: FontStyle,
        size: f32,
        text: &str,
        dir: Direction,
        index: usize,
    ) -> f32 {
        if needs_line(text, dir) {
            return self.line(kind, style, size, text, Some(dir)).caret_x(text, index);
        }
        let index = index.min(text.len());
        self.prefix(kind, style, size, text, index)
    }

    /// Returns the width of `text[..index]` less the blank squeezed from the previous character
    /// at `index` (see [`crate::text::squeeze`]).
    fn prefix(
        &mut self,
        kind: FontKind,
        style: FontStyle,
        size: f32,
        text: &str,
        index: usize,
    ) -> f32 {
        self.measure(kind, style, size, &text[..index])
            - self.trim_before(kind, style, size, text, index)
    }

    /// Passes the horizontal spans of byte `range`, from the line start, to `span`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn spans(
        &mut self,
        kind: FontKind,
        style: FontStyle,
        size: f32,
        text: &str,
        dir: Direction,
        range: Range<usize>,
        mut span: impl FnMut(f32, f32),
    ) {
        // A selection may predate shorter text: clamp both ends to character boundaries.
        let boundary = |at: usize| {
            let mut at = at.min(text.len());
            while !text.is_char_boundary(at) {
                at -= 1;
            }
            at
        };
        let range = boundary(range.start)..boundary(range.end);
        if range.is_empty() {
            return;
        }
        if needs_line(text, dir) {
            let line = self.line(kind, style, size, text, Some(dir));
            line.spans(text, range, span);
            return;
        }
        let x0 = self.prefix(kind, style, size, text, range.start);
        let x1 = self.prefix(kind, style, size, text, range.end);
        span(x0, x1);
    }
}

/// Returns whether positioning requires shaping: complex text or a right-to-left paragraph.
pub(crate) fn needs_line(text: &str, dir: Direction) -> bool {
    !text.is_empty() && (dir.is_rtl() || is_complex(text))
}

#[cfg(test)]
mod tests;
