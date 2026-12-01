//! Shaped lines: bidirectional reordering and shaping by font and script.
//!
//! Complex text (see [`is_complex`]) goes through here. Other left-to-right text (digits,
//! punctuation, CJK, emoji) is laid out per character.
//!
//! Eligible left-to-right pieces are shaped in cached words and individual spaces. Kerning
//! across an ASCII space is not applied in those pieces.

use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::rc::Rc;

use swash::shape::{Direction as ShapeDirection, ShapeContext};
use swash::text::{BidiClass, Category, Codepoint, Script};
use unicode_bidi::{BidiInfo, Level};
use unicode_segmentation::UnicodeSegmentation;

use crate::text::emoji as sequence;

use crate::FontKind;
use crate::cache::{FastMap, FxHasher, Generations};
use crate::text::FontStyle;
use crate::text::font::Face;
use crate::text::glyphs::GlyphCache;
use crate::text::glyphs::widening;
use crate::text::punctuation::{Glyph, PunctuationContext, contextual, is_cjk};
use crate::text::squeeze::{self, Mark};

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
#[cfg_attr(test, derive(PartialEq))]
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
#[cfg_attr(test, derive(PartialEq))]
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
    /// The fonts chosen for punctuation from the surrounding text, by byte position. Another
    /// context reuses the line only if it chooses the same.
    context: Box<[(u32, Option<Glyph>)]>,
    /// Whether the line was shaped with its own text as the context.
    own_context: bool,
    /// The mark placed last, which may be squeezed against the text after the line.
    pub(crate) last: Option<Mark>,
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
    /// Reusable shapes shared by lines and font sizes.
    words: WordCache,
}

impl LineCache {
    /// Starts a frame, rotating if the new generation holds more than [`LINE_ENTRIES`] lines.
    pub(crate) fn new_frame(&mut self) {
        self.words.0.new_frame();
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
struct Piece {
    range: Range<usize>,
    slot: u8,
    script: Script,
    /// Synthesis for contextual glyphs already resolved at their requested weight.
    widen: Option<u8>,
}

/// Part of a bidi run, by byte range: text or an emoji sequence.
enum Segment {
    Text(Range<usize>),
    Emoji(Range<usize>),
}

/// A shaped glyph's ID, x offset, y offset and advance.
type RawGlyph = (u16, f32, f32, f32);

/// A cluster with source and glyph ranges relative to the fragment.
struct RawCluster {
    /// Bytes covered in the UTF-8 source.
    source: Range<u32>,
    /// Glyphs in the fragment's shared buffer.
    glyphs: Range<usize>,
    /// First character, for drawing and squeezing.
    base: char,
    /// Last character, for squeezing against the next cluster.
    last: char,
    /// Whether missing glyphs can be placeholders for selectors and joiners.
    marked: bool,
}

/// Shape data stored contiguously so placement needs no per-cluster allocations.
#[derive(Default)]
struct RawShape {
    /// Clusters and their ranges in the source and glyph buffers.
    clusters: Vec<RawCluster>,
    /// Glyphs referenced by the clusters.
    glyphs: Vec<RawGlyph>,
}

/// The soft byte limit per generation, with fourfold slack during a frame.
const WORD_CACHE_BYTES: usize = 2 << 20;

/// Longer words are shaped directly to keep single entries small.
const MAX_CACHED_WORD_BYTES: usize = 256;

/// Shaping settings for left-to-right words. A slot fixes the face and its variation coordinates.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct WordStyle {
    /// The selected slot after weight resolution.
    slot: u8,
    /// The script passed to the shaper.
    script: Script,
    /// The value of both the `liga` and `calt` features.
    ligatures: u16,
}

/// A word in font units, with its original inputs to check hash collisions.
struct CachedWord {
    /// Font and shaping features.
    style: WordStyle,
    /// The UTF-8 source, including a space when shaped on its own.
    text: Box<str>,
    /// Shape with byte ranges relative to the word.
    shape: Rc<RawShape>,
}

/// Two generations of word shapes, keyed by the hash of the settings and UTF-8 text.
struct WordCache(Generations<u64, CachedWord>);

impl Default for WordCache {
    /// Creates an empty cache with per-frame rotation and a hard byte limit.
    fn default() -> Self {
        Self(Generations::per_frame(WORD_CACHE_BYTES))
    }
}

impl WordCache {
    /// Returns the shape of a left-to-right word in font units.
    fn get(
        &mut self,
        shaper: &mut ShapeContext,
        face: &Face,
        style: WordStyle,
        text: &str,
    ) -> Rc<RawShape> {
        let mut shape =
            || shape_clusters(shaper, face, style, ShapeDirection::LeftToRight, 0.0, text);
        if text.len() > MAX_CACHED_WORD_BYTES {
            return Rc::new(shape());
        }
        let mut hasher = FxHasher::default();
        style.hash(&mut hasher);
        text.hash(&mut hasher);
        let entry = self.0.get_or_insert_with(
            hasher.finish(),
            |word| {
                word.text.len()
                    + std::mem::size_of::<(u64, CachedWord)>()
                    + std::mem::size_of::<RawShape>()
                    + word.shape.clusters.capacity() * std::mem::size_of::<RawCluster>()
                    + word.shape.glyphs.capacity() * std::mem::size_of::<RawGlyph>()
            },
            || CachedWord {
                style,
                text: text.into(),
                shape: Rc::new(shape()),
            },
        );
        if entry.style == style && *entry.text == *text {
            entry.shape.clone()
        } else {
            Rc::new(shape())
        }
    }
}

/// Shapes one fragment with ranges relative to its start.
fn shape_clusters(
    shaper: &mut ShapeContext,
    face: &Face,
    style: WordStyle,
    direction: ShapeDirection,
    size: f32,
    text: &str,
) -> RawShape {
    let mut shaper = shaper
        .builder(face.font())
        .script(style.script)
        .direction(direction)
        .size(size)
        .normalized_coords(&face.coords)
        .features([("liga", style.ligatures), ("calt", style.ligatures)])
        .build();
    shaper.add_str(text);
    let mut shape = RawShape::default();
    shaper.shape_with(|c| {
        let start = shape.glyphs.len();
        shape.glyphs.extend(c.glyphs.iter().map(|g| (g.id, g.x, g.y, g.advance)));
        let cluster = &text[c.source.to_range()];
        shape.clusters.push(RawCluster {
            source: c.source.start..c.source.end,
            glyphs: start..shape.glyphs.len(),
            base: cluster.chars().next().unwrap_or(' '),
            last: cluster.chars().next_back().unwrap_or(' '),
            marked: cluster.chars().any(sequence::ignorable),
        });
    });
    shape
}

/// Whether a character needs to be shaped with its neighbours.
fn needs_whole_piece(c: char) -> bool {
    complex_char(c)
        || matches!(
            c.properties().category(),
            Category::NonspacingMark
                | Category::EnclosingMark
                | Category::SpacingMark
                | Category::Format
        )
}

/// Yields spaces separately. Han, Hiragana and Katakana pieces yield individual characters.
fn words(text: &str, individual: bool) -> impl Iterator<Item = (usize, &str)> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let rest = &text[at..];
        let first = rest.chars().next()?;
        let len = if individual || first == ' ' {
            first.len_utf8()
        } else {
            rest.find(' ').unwrap_or(rest.len())
        };
        let start = at;
        at += len;
        Some((start, &rest[..len]))
    })
}

/// Position and squeezing state shared by all fragments of a line.
struct Placement<'a> {
    /// The source used for font selection and shaping.
    text: &'a str,
    context: PunctuationContext<'a>,
    start: usize,
    /// Quantised size in logical pixels.
    size: f32,
    /// Current horizontal position.
    pen: f32,
    /// Last punctuation glyph in left-to-right order.
    prev: Option<Mark>,
    /// Fonts chosen from the surrounding text, for [`ShapedLine::context`].
    decisions: Vec<(u32, Option<Glyph>)>,
    /// Glyphs and clusters already placed.
    line: ShapedLine,
}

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
        self.line_in((kind, style, size), text, (text, 0), dir)
    }

    pub(crate) fn line_in(
        &mut self,
        (kind, style, size): (FontKind, FontStyle, f32),
        text: &str,
        (context, start): (&str, usize),
        dir: Option<Direction>,
    ) -> Rc<ShapedLine> {
        let (quarters, size) = crate::text::quantize(size);
        let params = (kind, style, quarters, dir);
        if let Some(found) = self.cached_line(0, params, text, (context, start)) {
            return found;
        }
        if self.lines.count >= LINE_HARD_LIMIT {
            self.lines.rotate();
        }
        let line = match self.cached_line(1, params, text, (context, start)) {
            Some(kept) => kept,
            None => Rc::new(self.shape_line((kind, style, size), text, (context, start), dir)),
        };
        let entry = self.lines.generations[0].entry(text.into()).or_default();
        entry.push((params, line.clone()));
        self.lines.count += 1;
        line
    }

    /// Returns a line of `generation` shaped from `text` with `params` whose punctuation fonts
    /// hold in `context`.
    fn cached_line(
        &mut self,
        generation: usize,
        params: LineParams,
        text: &str,
        (context, start): (&str, usize),
    ) -> Option<Rc<ShapedLine>> {
        let whole = text.len() == context.len();
        let mut index = 0;
        loop {
            let line = {
                let (found, line) = self.lines.generations[generation].get(text)?.get(index)?;
                index += 1;
                if *found != params {
                    continue;
                }
                line.clone()
            };
            if line.context.is_empty() || (whole && line.own_context) {
                return Some(line);
            }
            let (kind, style, ..) = params;
            let mut punctuation = PunctuationContext::new(context);
            let same = line.context.iter().all(|&(at, glyph)| {
                let at = at as usize;
                text[at..].chars().next().is_some_and(|c| {
                    punctuation.glyph(&mut self.fonts, (kind, style), start + at, c) == glyph
                })
            });
            if same {
                return Some(line);
            }
        }
    }

    fn shape_line(
        &mut self,
        (kind, style, size): (FontKind, FontStyle, f32),
        text: &str,
        (context, start): (&str, usize),
        dir: Option<Direction>,
    ) -> ShapedLine {
        let mut placement = Placement {
            text,
            context: PunctuationContext::new(context),
            start,
            size,
            pen: 0.0,
            prev: None,
            decisions: Vec::new(),
            line: ShapedLine::default(),
        };
        if dir != Some(Direction::Rtl) && text.bytes().all(|b| (b' '..=b'~').contains(&b)) {
            // Printable ASCII in an LTR paragraph has one bidi run and no emoji sequences.
            placement.line.glyphs.reserve(text.len());
            placement.line.clusters.reserve(text.len());
            if let Some(piece) = self.ascii_piece((kind, style.italic), text) {
                self.shape_piece((kind, style), &piece, false, &mut placement);
            } else {
                self.shape_text((kind, style), 0..text.len(), false, &mut placement);
            }
        } else {
            let level = dir.map(|d| {
                if d.is_rtl() {
                    Level::rtl()
                } else {
                    Level::ltr()
                }
            });
            let info = BidiInfo::new(text, level);
            placement.line.dir = match info.paragraphs.first() {
                Some(p) if p.level.is_rtl() => Direction::Rtl,
                Some(_) => Direction::Ltr,
                None => dir.unwrap_or_default(),
            };
            for para in &info.paragraphs {
                let (levels, runs) = info.visual_runs(para, para.range.clone());
                for run in runs {
                    let rtl = levels[run.start].is_rtl();
                    let segments = self.segments(text, run);
                    for i in 0..segments.len() {
                        match &segments[if rtl { segments.len() - 1 - i } else { i }] {
                            Segment::Emoji(range) => {
                                placement.pen = self.place_sequence(
                                    size,
                                    text,
                                    range.clone(),
                                    rtl,
                                    placement.pen,
                                    &mut placement.line,
                                );
                                placement.prev = None;
                            }
                            Segment::Text(range) => {
                                self.shape_text((kind, style), range.clone(), rtl, &mut placement);
                            }
                        }
                    }
                }
            }
        }
        let mut line = placement.line;
        line.width = placement.pen;
        line.context = placement.decisions.into_boxed_slice();
        line.own_context = text.len() == context.len();
        line.last = placement.prev;
        line.glyphs.shrink_to_fit();
        line.clusters.shrink_to_fit();
        line
    }

    /// Finds a single-font piece by resolving each distinct printable ASCII byte once.
    fn ascii_piece(&mut self, (kind, italic): (FontKind, bool), text: &str) -> Option<Piece> {
        let first = text.bytes().next()?;
        let slot = self.fonts.resolve(kind, italic, char::from(first)).0;
        let mut seen = [false; 128];
        seen[usize::from(first)] = true;
        let mut latin = first.is_ascii_alphabetic();
        for b in text.bytes() {
            if !seen[usize::from(b)] {
                seen[usize::from(b)] = true;
                if self.fonts.resolve(kind, italic, char::from(b)).0 != slot {
                    return None;
                }
                latin |= b.is_ascii_alphabetic();
            }
        }
        let script = if latin { Script::Latin } else { Script::Common };
        Some(Piece {
            range: 0..text.len(),
            slot,
            script,
            widen: None,
        })
    }

    /// Places the font and script pieces of one bidi text segment.
    fn shape_text(
        &mut self,
        (kind, style): (FontKind, FontStyle),
        range: Range<usize>,
        rtl: bool,
        placement: &mut Placement<'_>,
    ) {
        let pieces = self.pieces((kind, style), placement, range);
        for i in 0..pieces.len() {
            let piece = &pieces[if rtl { pieces.len() - 1 - i } else { i }];
            self.shape_piece((kind, style), piece, rtl, placement);
        }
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
    /// Marks and format characters follow the preceding one. Ambiguous-width punctuation uses
    /// the same bounded quote and neighbour rules as unshaped text. Other script-neutral
    /// characters stay in the current piece if its font has them, except after CJK text, where
    /// they take the first font that has them.
    fn pieces(
        &mut self,
        (kind, style): (FontKind, FontStyle),
        placement: &mut Placement<'_>,
        run: Range<usize>,
    ) -> Vec<Piece> {
        let mut pieces: Vec<Piece> = Vec::new();
        let mut cjk_piece = false;
        // Monospaced text keeps its own punctuation, as per-character layout does.
        let mono = self.fonts.monospaced(kind);
        for (i, c) in placement.text[run.clone()].char_indices() {
            let at = run.start + i;
            let end = at + c.len_utf8();
            let props = c.properties();
            let script = props.script();
            let common = matches!(script, Script::Common | Script::Inherited);
            let contextual = contextual(c) && !mono;
            if let Some(Piece {
                range,
                slot,
                script: piece_script,
                widen,
            }) = pieces.last_mut()
            {
                let attached = matches!(
                    props.category(),
                    Category::NonspacingMark
                        | Category::EnclosingMark
                        | Category::SpacingMark
                        | Category::Format
                );
                let kept = common
                    && !contextual
                    && !cjk_piece
                    && widen.is_none()
                    && self.fonts.face(*slot).is_some_and(|f| f.font().charmap().map(c) != 0);
                if attached || kept {
                    if kept
                        && !c.is_ascii()
                        && matches!(piece_script, Script::Common | Script::Inherited)
                    {
                        cjk_piece = is_cjk(c, props);
                    }
                    range.end = end;
                    continue;
                }
            }
            let selected = contextual
                .then(|| {
                    let glyph = placement.context.glyph(
                        &mut self.fonts,
                        (kind, style),
                        placement.start + at,
                        c,
                    );
                    placement.decisions.push((at as u32, glyph));
                    glyph
                })
                .flatten();
            let (next, widen) = if let Some((slot, _, widen)) = selected {
                (slot, (style.step != 0).then_some(widen))
            } else if contextual && style.step != 0 {
                let (slot, _, widen) =
                    self.fonts.resolve_weighted(kind, style.step, style.italic, c);
                (slot, Some(widen))
            } else {
                (self.fonts.resolve(kind, style.italic, c).0, None)
            };
            if let Some(Piece {
                range,
                slot,
                script: piece_script,
                widen: previous,
            }) = pieces.last_mut()
                && next == *slot
                && widen == *previous
            {
                let neutral_piece = matches!(piece_script, Script::Common | Script::Inherited);
                if common || *piece_script == script || neutral_piece {
                    if !common {
                        *piece_script = script;
                        cjk_piece = !c.is_ascii() && is_cjk(c, props);
                    } else if neutral_piece && !cjk_piece && !c.is_ascii() {
                        cjk_piece = is_cjk(c, props);
                    }
                    range.end = end;
                    continue;
                }
            }
            cjk_piece = !c.is_ascii() && is_cjk(c, props);
            pieces.push(Piece {
                range: at..end,
                slot: next,
                script,
                widen,
            });
        }
        pieces
    }

    /// Selects the weight and shapes a piece with the context its script needs.
    fn shape_piece(
        &mut self,
        (kind, style): (FontKind, FontStyle),
        Piece {
            range,
            slot,
            script,
            widen,
        }: &Piece,
        rtl: bool,
        placement: &mut Placement<'_>,
    ) {
        let source = &placement.text[range.clone()];
        // Shape with the font's own weight where it covers the piece, else widen the strokes.
        let (slot, widen) = if let Some(widen) = widen {
            (*slot, *widen)
        } else {
            let step = if self.fonts.is_emoji_slot(*slot) {
                0
            } else {
                style.step
            };
            let own = (step != 0).then(|| self.fonts.weighted(*slot, step)).flatten();
            match own.filter(|&own| self.fonts.covers(*slot, own, source)) {
                Some(own) => (own, 0),
                None => (*slot, step.max(0) as u8),
            }
        };
        let Some(face) = self.fonts.face(slot) else {
            return;
        };
        // No ligatures in monospaced text: `->` and `!=` stay literal and aligned. Only for the
        // alphabets code is written in: other scripts need these features to join letters and
        // place marks.
        let literal = matches!(
            script,
            Script::Latin | Script::Greek | Script::Cyrillic | Script::Common | Script::Inherited
        );
        let ligatures = u16::from(!(literal && self.fonts.monospaced(kind)));
        let shape = WordStyle {
            slot,
            script: *script,
            ligatures,
        };
        let size = placement.size;
        let wider = size * widening(widen);
        if rtl
            || script.is_complex()
            || (!source.is_ascii() && source.chars().any(needs_whole_piece))
        {
            let direction = if rtl {
                ShapeDirection::RightToLeft
            } else {
                ShapeDirection::LeftToRight
            };
            let mut fragment =
                shape_clusters(&mut self.shaper, face, shape, direction, size, source);
            if rtl {
                fragment.clusters.reverse();
            }
            self.place_clusters(placement, &fragment, (range.start, slot, rtl), (1.0, wider));
        } else {
            let upem = face.font().glyph_metrics(&face.coords).units_per_em();
            let scale = if upem == 0 || size == 0.0 {
                1.0
            } else {
                size / f32::from(upem)
            };
            let individual = matches!(script, Script::Han | Script::Hiragana | Script::Katakana);
            for (at, word) in words(source, individual) {
                let face = self.fonts.face(slot).expect("the selected slot is loaded");
                let fragment = self.lines.words.get(&mut self.shaper, face, shape, word);
                let at = (range.start + at, slot, false);
                self.place_clusters(placement, &fragment, at, (scale, wider));
            }
        }
    }

    /// Appends clusters in visual order, applying squeezing across fragment boundaries.
    #[inline]
    fn place_clusters(
        &mut self,
        placement: &mut Placement<'_>,
        fragment: &RawShape,
        (offset, slot, rtl): (usize, u8, bool),
        (scale, wider): (f32, f32),
    ) {
        let Placement {
            size,
            pen,
            prev,
            line,
            ..
        } = placement;
        let offset = offset as u32;
        for cluster in &fragment.clusters {
            let glyphs = &fragment.glyphs[cluster.glyphs.clone()];
            let base = cluster.base;
            let source = cluster.source.start + offset..cluster.source.end + offset;
            let mut x = *pen;
            // Right-to-left pieces are placed out of logical order: nothing squeezes against them.
            let mark = |c, glyph: Option<&RawGlyph>| {
                let &(id, _, _, advance) = glyph.filter(|_| !rtl && squeeze::candidate(c))?;
                Some((slot, id, advance * scale + wider))
            };
            if prev.is_some()
                && let Some(trim) = self.trim(*size, *prev, mark(base, glyphs.first()))
            {
                *pen -= trim.width;
                if trim.first {
                    x = *pen;
                    if let Some(last) = line.clusters.last_mut() {
                        last.w -= trim.width;
                    }
                }
            }
            *prev = mark(cluster.last, glyphs.last());
            for &(id, dx, dy, advance) in glyphs {
                if cluster.marked && id == 0 {
                    continue;
                }
                line.glyphs.push(LineGlyph {
                    slot,
                    id,
                    x: *pen + dx * scale,
                    y: dy * scale,
                    base,
                });
                *pen += advance * scale;
            }
            if !base.is_whitespace() {
                *pen += wider;
            }
            line.clusters.push(LineCluster {
                range: source,
                x,
                w: *pen - x,
                rtl,
            });
        }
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
        let face = (kind, style, size);
        let mut context = PunctuationContext::new(text);
        for (at, g) in text.grapheme_indices(true) {
            let mut left = pen;
            if let Some(trim) = self.trim_at(face, &mut context, text, at) {
                pen -= trim.width;
                if trim.first {
                    left = pen;
                }
            }
            let right = pen + self.measure_run(face, &mut context, at, g).0;
            if x < (left + right) / 2.0 {
                return at;
            }
            pen = right;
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

    /// Returns the caret boundary using glyphs resolved in the full run.
    fn prefix(
        &mut self,
        kind: FontKind,
        style: FontStyle,
        size: f32,
        text: &str,
        index: usize,
    ) -> f32 {
        let face = (kind, style, size);
        let mut context = PunctuationContext::new(text);
        let (width, _) = self.measure_run(face, &mut context, 0, &text[..index]);
        let trim = self.trim_at(face, &mut context, text, index);
        width - trim.filter(|trim| trim.first).map_or(0.0, |trim| trim.width)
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
