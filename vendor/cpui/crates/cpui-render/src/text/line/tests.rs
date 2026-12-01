//! Tests of bidi and shaped lines.

use super::*;
use crate::{Color, Font, Renderer};

fn renderer() -> Renderer {
    Renderer::offscreen(200.0, 40.0, 1.0, Color::hex(0xffffff)).unwrap()
}

const FACE: Font = Font::ui(16.0);

#[test]
fn only_text_that_needs_it_is_complex() {
    // Laid out per character.
    for simple in ["中文，标点。", "12:30, 45%", "😀 ✓ →", "（１２３）", ""] {
        assert!(!is_complex(simple), "{simple}");
    }
    // Letters need kerning and ligatures.
    for letters in ["Hello", "中文和English", "Привет", "γειά", "é"] {
        assert!(is_complex(letters), "{letters}");
    }
    for complex in ["שלום", "مرحبا", "1\u{200F}2", "नमस्ते", "١٢٣"] {
        assert!(is_complex(complex), "{complex}");
    }
}

/// Kerning never widens `AV`, and digit widths are unchanged.
#[test]
fn letters_are_kerned_and_digits_keep_their_widths() {
    let r = renderer();
    let width = |text: &str| r.font_system().measure(FACE, text);
    let (a, v, pair) = (width("A"), width("V"), width("AV"));
    // Equal if the system font lacks this kerning pair.
    assert!(pair <= a + v + 0.01, "{pair} {a} {v}");
    let (one, seven, both) = (width("1"), width("7"), width("17"));
    assert!((both - one - seven).abs() < 0.01, "{both} {one} {seven}");
}

/// Monospaced `->` and `!=` form no ligatures: one cell per character.
#[test]
fn monospace_text_keeps_one_cell_per_character() {
    let r = renderer();
    let size = FACE.size;
    let width = |text: &str| r.font_system().measure(Font::mono(size), text);
    let cell = width("a");
    for code in ["->", "!=", ">=", "fi", "a -> b != c"] {
        let cells = code.chars().count() as f32;
        assert!((width(code) - cell * cells).abs() < 0.01, "{code}");
    }
}

#[test]
fn a_paragraph_takes_the_direction_of_its_first_strong_letter() {
    assert_eq!(Direction::of("Hello שלום"), Direction::Ltr);
    assert_eq!(Direction::of("שלום Hello"), Direction::Rtl);
    assert_eq!(Direction::of("123 مرحبا"), Direction::Rtl);
    assert_eq!(Direction::of("123 ..."), Direction::Ltr);
}

#[test]
fn hebrew_runs_right_to_left_inside_a_latin_line() {
    let r = renderer();
    let text = "abc אבג";
    let x = |i: usize| r.font_system().caret_x(FACE, text, Direction::Ltr, i);
    // `a` is leftmost. The first Hebrew letter `א` is right of `ג`, with the caret after it on
    // its left.
    assert!(x(0) < x(1));
    let after = |c: char| text.find(c).unwrap() + c.len_utf8();
    assert!(x(after('א')) > x(after('ג')));
    assert!(x(after('ג')) > x(text.find(' ').unwrap()));
}

#[test]
fn the_caret_starts_at_the_right_of_a_right_to_left_paragraph() {
    let r = renderer();
    let text = "אבג";
    let width = r.font_system().measure(Font::ui(16.0), text);
    assert!((r.font_system().caret_x(FACE, text, Direction::Rtl, 0) - width).abs() < 0.01);
    assert!(r.font_system().caret_x(FACE, text, Direction::Rtl, text.len()).abs() < 0.01);
}

#[test]
fn hit_testing_finds_the_caret_it_drew() {
    let r = renderer();
    for (text, dir) in [
        ("אבג def", Direction::Rtl),
        ("abc אבג def", Direction::Ltr),
        ("مرحبا 123", Direction::Rtl),
    ] {
        for (i, _) in text.char_indices() {
            let x = r.font_system().caret_x(FACE, text, dir, i);
            let back = r.font_system().index_at(FACE, text, dir, x);
            // At a direction boundary one x maps to two positions.
            let again = r.font_system().caret_x(FACE, text, dir, back);
            assert!(
                (again - x).abs() < 0.01,
                "{text} at {i}: {x} -> {back} -> {again}"
            );
        }
    }
}

#[test]
fn a_selection_across_both_directions_is_two_pieces() {
    let r = renderer();
    let text = "abc אבג";
    // Select `c`, the space and `א`, which is at the far right of the Hebrew.
    let end = text.find('ב').unwrap();
    let mut pieces = Vec::new();
    r.font_system().selection_spans(FACE, text, Direction::Ltr, 2..end, |a, b| {
        pieces.push((a, b))
    });
    assert_eq!(pieces.len(), 2, "{pieces:?}");
    assert!(pieces[0].1 < pieces[1].0);
}

#[test]
fn arabic_letters_join() {
    let r = renderer();
    let one = r.font_system().measure(Font::ui(16.0), "ب");
    let four = r.font_system().measure(Font::ui(16.0), "بببب");
    assert!((four - 4.0 * one).abs() > 0.5, "{one} x 4 vs {four}");
}

#[test]
fn the_line_cache_is_bounded() {
    let r = renderer();
    for i in 0..LINE_HARD_LIMIT * 3 {
        r.font_system().measure(Font::ui(16.0), &format!("שלום {i}"));
    }
    let glyphs = r.fonts.0.borrow();
    assert!(glyphs.lines.count <= LINE_HARD_LIMIT);
}

/// One text at many sizes stays within the line cache limit.
#[test]
fn one_text_at_many_sizes_is_bounded_too() {
    let r = renderer();
    for i in 0..LINE_HARD_LIMIT * 3 {
        r.font_system().measure(Font::ui(8.0 + i as f32 * 0.25), "שלום עולם");
    }
    let glyphs = r.fonts.0.borrow();
    let variants: usize =
        glyphs.lines.generations.iter().flat_map(|g| g.values()).map(Vec::len).sum();
    assert!(variants <= 2 * LINE_HARD_LIMIT, "{variants}");
}

/// A frame that shows more lines than a generation holds shapes them once, not every frame.
#[test]
fn lines_of_a_large_frame_stay_cached_across_frames() {
    let r = renderer();
    let texts: Vec<String> = (0..LINE_ENTRIES * 2).map(|i| format!("Item {i}")).collect();
    let shape = || -> Vec<Rc<ShapedLine>> {
        let mut glyphs = r.fonts.0.borrow_mut();
        glyphs.new_frame();
        let style = FontStyle::default();
        (texts.iter())
            .map(|t| glyphs.line(FontKind::Ui, style, 16.0, t, None))
            .collect()
    };
    let first = shape();
    for _ in 0..3 {
        let again = shape();
        assert!(first.iter().zip(&again).all(|(a, b)| Rc::ptr_eq(a, b)));
    }
}
