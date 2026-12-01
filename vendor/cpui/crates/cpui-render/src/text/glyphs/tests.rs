//! Tests of `glyphs`, with a glyph count helper for cache reuse tests.

use super::*;
use crate::FontSet;

impl GlyphCache {
    pub(crate) fn cached(&self) -> usize {
        self.glyphs.len()
    }
}

#[test]
fn emoji_sequences_are_composed_by_the_emoji_font() {
    let fonts = Fonts::load(&FontSet::default()).expect("the system has a monospace font");
    let mut cache = GlyphCache::new(fonts);
    // Nothing to compare without a color emoji font.
    if cache.fonts.emoji_face().is_none() || cache.shaped("😀\u{fe0f}").is_none() {
        return;
    }
    let size = 20.0;
    let single = cache.lookup_styled(FontKind::Ui, FontStyle::default(), size, '😀').advance;
    assert!(single > 0.0);
    for unit in [
        "❤\u{fe0f}",
        "👍\u{1f3fd}",
        "👨\u{200d}👩\u{200d}👧",
        "🇨🇳",
        "1\u{fe0f}\u{20e3}",
    ] {
        let Some(shaped) = cache.shaped(unit) else {
            continue;
        };
        // Only these two compose in every emoji font; others may yield several glyphs.
        if matches!(unit, "❤\u{fe0f}" | "👍\u{1f3fd}") {
            assert_eq!(shaped.glyphs.len(), 1, "{unit:?}");
        }
        assert!(shaped.advance() > 0.0, "{unit:?}");
        let width = cache.measure(FontKind::Ui, FontStyle::default(), size, unit);
        assert!((width - shaped.advance() * size).abs() < 0.01);
        // Surrounding text adds linearly: measure and draw segment alike.
        let around = cache.measure(
            FontKind::Ui,
            FontStyle::default(),
            size,
            &format!("a{unit}b"),
        );
        let ends = cache.measure(FontKind::Ui, FontStyle::default(), size, "ab");
        assert!((around - ends - width).abs() < 0.01, "{unit:?}");
    }
    // Two layers, the second moving back, take one layer's width.
    let layered = Shaped {
        slot: 0,
        glyphs: vec![(1, 0.0, 0.0, 1.0), (2, -1.0, 0.0, 1.0)],
    };
    assert!((layered.advance() - 1.0).abs() < 1e-6);
    // Text presentation is not composed; its width is that of the visible characters.
    assert!(cache.shaped("a\u{fe0f}").is_none());
    let plain = cache.measure(FontKind::Ui, FontStyle::default(), size, "a");
    let marked = cache.measure(FontKind::Ui, FontStyle::default(), size, "a\u{fe0f}");
    assert!((plain - marked).abs() < 0.01);
}

#[test]
fn the_sequence_cache_keeps_entries_in_use_across_generations() {
    let fonts = Fonts::load(&FontSet::default()).expect("the system has a monospace font");
    let mut cache = GlyphCache::new(fonts);
    let kept = "a\u{fe0f}";
    cache.shaped(kept);
    // `kept`, used while two generations fill, stays in the new one.
    for code in 0..2 * SEQUENCE_ENTRIES as u32 {
        let c = char::from_u32(0x4e00 + code).unwrap();
        cache.shaped(&format!("{c}\u{fe0f}"));
        cache.shaped(kept);
        assert!(cache.sequences[0].contains_key(kept));
    }
    assert!(cache.sequences[0].len() <= SEQUENCE_ENTRIES);
    assert!(cache.sequences[1].len() <= SEQUENCE_ENTRIES);
}

#[test]
fn colr_pixels_become_straight_alpha() {
    // swash edge pixel: true color about (255, 204, 75) at 37% coverage.
    let mut data = [95, 76, 28, 95, 0, 0, 0, 0, 254, 0, 0, 254];
    unpremultiply(&mut data);
    let [edge, empty, full] = [&data[0..4], &data[4..8], &data[8..12]];
    assert_eq!(edge[0], 255);
    assert!((200..=206).contains(&edge[1]), "{edge:?}");
    assert!((73..=77).contains(&edge[2]), "{edge:?}");
    assert_eq!(
        empty,
        [0, 0, 0, 0],
        "a fully transparent pixel is unchanged"
    );
    assert_eq!(full, [255, 0, 0, 255], "a fully covered pixel is opaque");
}

/// Per-character advances of shaped text come from the drawn line: they add up to the measured
/// width, and each running sum is where the next glyph is drawn.
#[test]
fn advances_of_shaped_text_follow_the_line() {
    let mut cache = GlyphCache::new(Fonts::load(&FontSet::default()).unwrap());
    let (kind, style, size) = (FontKind::Ui, FontStyle::default(), 24.0);
    let text = "AVATAR To";
    let chars: Vec<char> = text.chars().collect();
    let mut advances = Vec::new();
    cache.advances(kind, style, size, &chars, &mut advances);
    assert_eq!(advances.len(), chars.len());
    let sum: f32 = advances.iter().sum();
    let width = cache.measure(kind, style, size, text);
    assert!((sum - width).abs() < 1e-3, "{sum} {width}");

    let line = cache.line(kind, style, size, text, None);
    assert_eq!(line.glyphs.len(), chars.len(), "one glyph per letter");
    let mut pen = 0.0;
    for (glyph, advance) in line.glyphs.iter().zip(&advances) {
        assert!(
            (glyph.x - pen).abs() < 1e-3,
            "{} at {} not {pen}",
            glyph.base,
            glyph.x
        );
        pen += advance;
    }
    // System interface fonts kern these pairs, which per-character advances would miss.
    let plain: f32 = chars.iter().map(|&c| cache.lookup_styled(kind, style, size, c).advance).sum();
    if cfg!(target_vendor = "apple") {
        assert!(sum < plain - 1.0, "{sum} {plain}");
    }
}

/// Text laid out per character adds up to its measured width too, squeezed punctuation and
/// emoji sequences included.
#[test]
fn advances_of_unshaped_text_add_up_to_the_measured_width() {
    let mut cache = GlyphCache::new(Fonts::load(&FontSet::default()).unwrap());
    let (kind, style, size) = (FontKind::Ui, FontStyle::default(), 20.0);
    for text in ["你好，「世界」。", "1👍🏽2", "12:30"] {
        let chars: Vec<char> = text.chars().collect();
        let mut advances = Vec::new();
        cache.advances(kind, style, size, &chars, &mut advances);
        assert_eq!(advances.len(), chars.len(), "{text}");
        let sum: f32 = advances.iter().sum();
        let width = cache.measure(kind, style, size, text);
        assert!((sum - width).abs() < 1e-3, "{text}: {sum} {width}");
    }
}
