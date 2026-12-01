//! Ligatures in monospaced cells: a run of symbols shaped with the font's contextual
//! alternates and ligatures (OpenType `calt`, `liga`), its glyphs kept on their characters'
//! cells.

use std::rc::Rc;

use super::{GlyphCache, SEQUENCE_ENTRIES};
use crate::FontKind;
use crate::cache::FastMap;

/// The features programming fonts implement their ligatures with.
const FEATURES: [(&str, u16); 2] = [("calt", 1), ("liga", 1)];

/// One generation: (slot, run) to the shaped run; `None` if the font substitutes nothing.
pub(super) type Cache = FastMap<(u8, Box<str>), Option<Rc<Ligated>>>;

/// A run shaped with ligatures, in units of the font size.
#[derive(Debug)]
pub(crate) struct Ligated {
    pub(crate) slot: u8,
    /// (index of the character in the run, glyph ID, x offset, y offset).
    pub(crate) glyphs: Vec<(usize, u16, f32, f32)>,
}

impl GlyphCache {
    /// Returns `run` in `kind` shaped with ligatures, cached.
    ///
    /// `None`, to draw per character, unless one font draws every character and substitutes some
    /// glyph.
    pub(crate) fn ligatures(
        &mut self,
        kind: FontKind,
        italic: bool,
        run: &str,
    ) -> Option<Rc<Ligated>> {
        let mut slot = None;
        let mut plain = Vec::with_capacity(run.len());
        for c in run.chars() {
            let (found, glyph) = self.fonts.resolve(kind, italic, c);
            if glyph == 0 || slot.is_some_and(|slot| slot != found) {
                return None;
            }
            slot = Some(found);
            plain.push(glyph);
        }
        let key = (slot?, Box::<str>::from(run));
        if let Some(found) = self.ligated[0].get(&key) {
            return found.clone();
        }
        if self.ligated[0].len() >= SEQUENCE_ENTRIES {
            self.ligated.swap(0, 1);
            self.ligated[0].clear();
        }
        let ligated = match self.ligated[1].remove(&key) {
            Some(kept) => kept,
            None => self.ligate(key.0, run, &plain).map(Rc::new),
        };
        self.ligated[0].insert(key, ligated.clone());
        ligated
    }

    /// Shapes `run` with the font of `slot`; `None` if it gives the per-character glyphs `plain`.
    fn ligate(&mut self, slot: u8, run: &str, plain: &[u16]) -> Option<Ligated> {
        let face = self.fonts.face(slot)?;
        // Clusters give byte offsets; glyphs keep character indices.
        let starts: Vec<usize> = run.char_indices().map(|(at, _)| at).collect();
        let mut shaper = self
            .shaper
            .builder(face.font())
            .size(1.0)
            .normalized_coords(&face.coords)
            .features(FEATURES)
            .build();
        shaper.add_str(run);
        let mut glyphs = Vec::with_capacity(plain.len());
        shaper.shape_with(|cluster| {
            let at = starts.partition_point(|&start| start < cluster.source.start as usize);
            glyphs.extend(cluster.glyphs.iter().map(|g| (at, g.id, g.x, g.y)));
        });
        let same = glyphs.iter().map(|g| g.1).eq(plain.iter().copied());
        (!same && !glyphs.is_empty()).then_some(Ligated { slot, glyphs })
    }
}
