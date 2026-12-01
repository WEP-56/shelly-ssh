//! Tests of `Renderer`.

use std::path::PathBuf;

use super::*;
use crate::text::{self, FontStyle};
#[cfg(target_os = "macos")]
use crate::{FontKind, FontStack};
use crate::{FontSpec, FontWeight, FontWeights, Stroke};

/// Returns the default fonts with `ui` and `mono` set.
fn fonts(ui: &[FontSpec], mono: &[FontSpec]) -> FontSet {
    FontSet {
        ui: ui.to_vec(),
        mono: mono.to_vec(),
        ..FontSet::default()
    }
}

/// Draws `c` in `font` and returns the mean ink x of its upper and lower halves.
#[cfg(target_os = "macos")]
fn lean(font: &str, italic: bool, c: char) -> (f32, f32) {
    let spec = FontSpec::Path(font.into());
    let black = Color::hex(0x000000);
    let mono = std::slice::from_ref(&spec);
    let mut renderer = Renderer::offscreen_with(40.0, 40.0, 1.0, black, &fonts(&[], mono)).unwrap();
    renderer.draw(|frame| {
        let all = frame.bounds();
        let style = FontStyle { step: 0, italic };
        let text = c.to_string();
        frame.text(
            Font {
                weight: FontWeight((400 + i16::from(style.step) * 100) as u16),
                italic: style.italic,
                ..Font::mono(30.0)
            },
            (5.0, 32.0),
            &text,
            Color::hex(0xffffff),
            all,
        );
    });
    let image = renderer.snapshot().unwrap();
    let w = image.width as usize;
    let mean_x = |rows: std::ops::Range<usize>| {
        let (mut sum, mut n) = (0.0, 0.0);
        for y in rows {
            for x in 0..w {
                let ink = (image.pixels[y * w + x] & 0xff) as f32;
                sum += ink * x as f32;
                n += ink;
            }
        }
        sum / n
    };
    (mean_x(6..18), mean_x(18..30))
}

#[test]
fn opacity_fades_everything_drawn_inside_it() {
    let mut renderer = Renderer::offscreen(20.0, 10.0, 1.0, Color::hex(0x000000)).unwrap();
    renderer.draw(|frame| {
        frame.with_opacity(0.5, |frame| {
            frame.rect(Rect::new(0.0, 0.0, 10.0, 10.0), Color::hex(0xffffff));
            // Nested opacities multiply.
            frame.with_opacity(0.5, |frame| {
                frame.rect(Rect::new(10.0, 0.0, 10.0, 10.0), Color::hex(0xffffff));
            });
        });
    });
    let image = renderer.snapshot().unwrap();
    let red = |x: usize| image.pixels[5 * 20 + x] & 0xff;
    assert!((126..=129).contains(&red(5)), "{}", red(5));
    assert!((62..=66).contains(&red(15)), "{}", red(15));
}

#[test]
fn bold_is_heavier_and_not_narrower() {
    // Both the Latin UI font and the CJK fallback get heavier; Latin also gets wider.
    for c in ['H', '中'] {
        let ink = |bold: bool| {
            let mut renderer = Renderer::offscreen(60.0, 40.0, 1.0, Color::hex(0x000000)).unwrap();
            let mut advance = 0.0;
            renderer.draw(|frame| {
                let all = frame.bounds();
                let style = FontStyle {
                    step: if bold { 3 } else { 0 },
                    italic: false,
                };
                advance = frame.advance(
                    Font {
                        weight: FontWeight((400 + i16::from(style.step) * 100) as u16),
                        italic: style.italic,
                        ..Font::ui(30.0)
                    },
                    c,
                );
                let text = c.to_string();
                frame.text(
                    Font {
                        weight: FontWeight((400 + i16::from(style.step) * 100) as u16),
                        italic: style.italic,
                        ..Font::ui(30.0)
                    },
                    (5.0, 32.0),
                    &text,
                    Color::hex(0xffffff),
                    all,
                );
            });
            let image = renderer.snapshot().unwrap();
            let sum: u32 = image.pixels.iter().map(|p| p & 0xff).sum();
            (sum, advance)
        };
        let (regular, regular_advance) = ink(false);
        let (bold, bold_advance) = ink(true);
        assert!(
            bold as f32 > regular as f32 * 1.15,
            "{c}：{regular} → {bold}"
        );
        assert!(bold_advance >= regular_advance, "{c}");
        if c.is_ascii() {
            assert!(bold_advance > regular_advance, "{c}");
        }
    }
}

/// Includes composite glyphs such as `i` and `j`. `JetBrains Mono` is checked only if installed.
#[test]
fn faux_bold_thickens_every_letter() {
    let black = Color::hex(0x000000);
    let check = |ui: &[FontSpec]| {
        for c in ('a'..='z').chain('A'..='Z').chain('0'..='9') {
            let ink = |bold: bool| {
                let mut renderer =
                    Renderer::offscreen_with(60.0, 50.0, 2.0, black, &fonts(ui, &[])).unwrap();
                renderer.draw(|frame| {
                    let all = frame.bounds();
                    let style = FontStyle {
                        step: if bold { 3 } else { 0 },
                        italic: false,
                    };
                    let text = c.to_string();
                    let white = Color::hex(0xffffff);
                    frame.text(
                        Font {
                            weight: FontWeight((400 + i16::from(style.step) * 100) as u16),
                            italic: style.italic,
                            ..Font::ui(30.0)
                        },
                        (5.0, 35.0),
                        &text,
                        white,
                        all,
                    );
                });
                let image = renderer.snapshot().unwrap();
                image.pixels.iter().map(|p| p & 0xff).sum::<u32>()
            };
            let (regular, bold) = (ink(false), ink(true));
            assert!(
                bold as f32 > regular as f32 * 1.1,
                "{ui:?} {c}：{regular} → {bold}"
            );
        }
    };
    check(&[]);
    let jetbrains = FontSpec::Name("JetBrains Mono".into());
    if jetbrains.resolve().is_some() {
        check(std::slice::from_ref(&jetbrains));
    }
}

#[test]
#[cfg(target_os = "macos")]
fn fonts_without_italics_are_slanted_to_the_right() {
    let monaco = "/System/Library/Fonts/Monaco.ttf";
    let (top, bottom) = lean(monaco, false, '|');
    assert!(
        (top - bottom).abs() < 0.5,
        "upright is vertical: {top} {bottom}"
    );
    let (top, bottom) = lean(monaco, true, '|');
    assert!(top > bottom + 1.0, "italic slants right: {top} {bottom}");
    // CJK from the fallback font slants too.
    let (upright_top, upright_bottom) = lean(monaco, false, '中');
    let (top, bottom) = lean(monaco, true, '中');
    assert!(
        top - bottom > upright_top - upright_bottom + 1.0,
        "Chinese slants right too: {top} {bottom}"
    );
}

#[test]
fn cached_strokes_look_the_same_as_direct_ones() {
    use std::f32::consts::PI;
    // Icons whole pixels apart share a mask and match direct stroking.
    let icon = |x: f32| {
        [
            Stroke::Circle(x + 6.0, 7.3, 4.5),
            Stroke::Arc(x + 6.0, 7.3, 2.0, 0.0, 1.75 * PI),
            Stroke::Line(x + 1.0, 13.3, x + 11.0, 13.3),
        ]
    };
    let color = Color::hex(0xffcc00).alpha(0.8);
    let background = Color::hex(0x202020);
    let mut renderer = Renderer::offscreen(40.0, 20.0, 2.0, background).unwrap();
    for _ in 0..2 {
        renderer.draw(|frame| {
            let all = frame.bounds();
            frame.stroke(&icon(2.25), 1.25, color, all);
            frame.stroke(&icon(22.25), 1.25, color, all);
        });
    }
    let image = renderer.snapshot().unwrap();

    let (w, h) = (image.width as usize, image.height as usize);
    let mut px = vec![0; w * h];
    let mut canvas = Canvas::new(&mut px, w, h, w);
    canvas.fill(background.argb());
    let all = IRect::new(0, 0, w as i32, h as i32);
    let mut buffers = crate::draw::canvas::RasterBuffers::default();
    for x in [2.25, 22.25] {
        canvas.stroke(&icon(x), 1.25, 2.0, color.argb(), all, &mut buffers);
    }
    assert!(image.pixels == px);
}

#[test]
fn nothing_is_drawn_outside_within() {
    let mut renderer = Renderer::offscreen(40.0, 40.0, 1.0, Color::hex(0x000000))
        .expect("the test machine has system fonts");
    let clip = Rect::new(10.0, 10.0, 20.0, 20.0);
    renderer.draw(|frame| {
        frame.within(clip, |frame| {
            // Every call passes a clip larger than the `within` area.
            let all = frame.bounds();
            frame.rect_clipped(all, 0.0, Color::hex(0xffffff), all);
            frame.rect_clipped(all, 4.0, Color::hex(0xffffff), all);
            let line = [Stroke::Line(0.0, 20.0, 40.0, 20.0)];
            frame.stroke(&line, 2.0, Color::hex(0xffffff), all);
            frame.text(
                Font::ui(30.0),
                (0.0, 35.0),
                "WWW",
                Color::hex(0xffffff),
                all,
            );
            // A nested `within` cannot grow.
            frame.within(all, |frame| frame.rect(all, Color::hex(0xffffff)));
        });
        frame.rect(Rect::new(0.0, 0.0, 2.0, 2.0), Color::hex(0xff0000));
    });

    let image = renderer.snapshot().unwrap();
    let at = |x: u32, y: u32| image.pixels[(y * image.width + x) as usize] & 0xff_ffff;
    assert_eq!(at(0, 0), 0xff0000);
    for (x, y) in [(5, 20), (35, 20), (20, 5), (20, 35), (9, 9), (30, 30)] {
        assert_eq!(at(x, y), 0, "({x}, {y}) is outside the clip");
    }
    assert_eq!(at(20, 20), 0xffffff);
}

#[cfg(target_os = "macos")]
#[test]
fn system_outline_glyphs_sit_on_the_baseline() {
    // `中` spans about 0.82 em above to 0.11 em below the baseline, `一` 0.33 to 0.40 em above.
    let file = FontSpec::Name("苹方-简".into()).resolve().unwrap();
    let face = text::font::Face::open(&file).unwrap();
    let Some(system) = &face.system else {
        return; // Older macOS PingFang is read by swash.
    };
    let charmap = face.font().charmap();
    let zhong = system.fill(charmap.map('中'), 100.0, 0.0, 0.0, 0.0).unwrap();
    assert!((80..=84).contains(&zhong.top), "{}", zhong.top);
    assert!((92..=96).contains(&zhong.height), "{}", zhong.height);
    let yi = system.fill(charmap.map('一'), 100.0, 0.0, 0.0, 0.0).unwrap();
    assert!((40..=41).contains(&yi.top), "{}", yi.top);
    assert!(system.fill(charmap.map(' '), 100.0, 0.0, 0.0, 0.0).is_none());
    // Stroke interiors are solid.
    assert!(zhong.data.iter().any(|&a| a > 250));
}

#[cfg(target_os = "macos")]
#[test]
fn pingfang_draws_as_the_ui_font() {
    // PingFang draws even though its glyphs are only in `hvgl`.
    let ui = FontSpec::Name("苹方-简".into());
    assert_eq!(ui.check(), Ok(()));
    let mut renderer = Renderer::offscreen_with(80.0, 40.0, 1.0, Color::hex(0), &fonts(&[ui], &[]))
        .expect("the test machine has system fonts");
    renderer.draw(|frame| {
        let all = frame.bounds();
        frame.text(
            Font::ui(24.0),
            (4.0, 30.0),
            "中文",
            Color::hex(0xffffff),
            all,
        );
    });
    let image = renderer.snapshot().unwrap();
    let lit = image.pixels.iter().filter(|&&p| p & 0xff_ffff != 0).count();
    assert!(lit > 100, "only {lit} pixels are colored");
}

/// CJK is rasterized once across subpixel positions, Latin once per position.
#[test]
fn cjk_glyphs_are_rasterized_once_across_subpixel_positions() {
    let mut renderer = Renderer::offscreen(80.0, 30.0, 2.0, Color::hex(0)).unwrap();
    let mut cached_after = |text: &str| {
        renderer.draw(|frame| {
            let all = frame.bounds();
            for k in 0..4 {
                let x = 2.0 + k as f32 * 10.0 + k as f32 * 0.125;
                frame.text(Font::ui(16.0), (x, 20.0), text, Color::hex(0xffffff), all);
            }
        });
        renderer.fonts.0.borrow().cached()
    };
    let before = cached_after("");
    assert_eq!(cached_after("中") - before, 1);
    assert!(cached_after("W") - before > 2);
}

#[test]
fn base_rects_look_the_same_declared_or_not() {
    let new = || Renderer::offscreen(20.0, 10.0, 2.0, Color::hex(0x101010)).unwrap();
    // Draws `base` plus a rectangle on top, declaring `declared` if given.
    let draw = |declared: Option<&[(Rect, Color)]>, base: &[(Rect, Color)]| {
        let mut renderer = new();
        if let Some(rects) = declared {
            renderer.base_next_frame(rects);
        }
        renderer.draw(|frame| {
            frame.base(base);
            frame.rect(Rect::new(4.0, 4.0, 8.0, 2.0), Color::hex(0xffffff));
        });
        renderer.snapshot().unwrap().pixels.clone()
    };
    let base = [
        (Rect::new(0.0, 0.0, 6.5, 10.0), Color::hex(0x112233)),
        (Rect::new(5.0, 2.0, 15.0, 6.0), Color::hex(0x445566)),
    ];
    let plain = draw(None, &base);
    assert_eq!(plain[0] & 0xff_ffff, 0x112233);
    assert_eq!(plain[2 * 40 + 39] & 0xff_ffff, 0x101010);
    assert_eq!(plain[5 * 40 + 39] & 0xff_ffff, 0x445566);
    assert_eq!(draw(Some(&base), &base), plain);
    // A mismatch leaves no trace of the declared rectangles.
    let other = [(Rect::new(0.0, 0.0, 20.0, 10.0), Color::hex(0xff0000))];
    assert_eq!(draw(Some(&other), &base), plain);
    // Translucent colors are not declared.
    let sheer = [base[0], (base[1].0, base[1].1.alpha(0.5))];
    assert_eq!(draw(Some(&sheer), &sheer), draw(None, &sheer));
}

#[test]
fn declared_base_rects_are_painted_for_one_frame_only() {
    let mut renderer = Renderer::offscreen(20.0, 10.0, 2.0, Color::hex(0x101010)).unwrap();
    let colors = |renderer: &Renderer| {
        let px = &renderer.snapshot().unwrap().pixels;
        (px[0] & 0xff_ffff, px[px.len() - 1] & 0xff_ffff)
    };
    // Declared rectangles are drawn even if `paint` draws nothing.
    renderer.base_next_frame(&[(Rect::new(0.0, 0.0, 6.0, 10.0), Color::hex(0x112233))]);
    renderer.draw(|_| {});
    assert_eq!(colors(&renderer), (0x112233, 0x101010));
    // A declaration lasts one frame.
    renderer.draw(|_| {});
    assert_eq!(colors(&renderer), (0x101010, 0x101010));
}

#[test]
fn scaled_pixels_take_the_nearest_source_pixel() {
    // Red, green, blue and white, scaled to 8 × 8.
    let rgba = [
        255, 0, 0, 255, 0, 255, 0, 255, //
        0, 0, 255, 255, 255, 255, 255, 255,
    ];
    let mut renderer = Renderer::offscreen(12.0, 12.0, 1.0, Color::hex(0x000000)).unwrap();
    renderer.draw(|frame| {
        let clip = Rect::new(0.0, 0.0, 12.0, 9.0);
        frame.pixels_scaled(Rect::new(2.0, 2.0, 8.0, 8.0), 2, 2, &rgba, clip);
    });
    let image = renderer.snapshot().unwrap();
    let at = |x: usize, y: usize| image.pixels[y * image.width as usize + x] & 0xff_ffff;
    assert_eq!((at(2, 2), at(5, 5)), (0xff0000, 0xff0000));
    assert_eq!((at(6, 2), at(9, 5)), (0x00ff00, 0x00ff00));
    assert_eq!((at(2, 6), at(5, 8)), (0x0000ff, 0x0000ff));
    assert_eq!(at(9, 8), 0xffffff);
    assert_eq!((at(1, 2), at(10, 2), at(5, 9)), (0, 0, 0));
}

/// Boundaries stay exact when scaling tens of thousands of pixels wide.
#[test]
fn scaled_pixels_stay_aligned_far_from_the_left_edge() {
    // The green to blue boundary falls at pixel 60000.
    let rgba = [255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255];
    let mut renderer = Renderer::offscreen(8.0, 1.0, 1.0, Color::hex(0x000000)).unwrap();
    renderer.draw(|frame| {
        let rect = Rect::new(-59_996.0, 0.0, 90_000.0, 1.0);
        frame.pixels_scaled(rect, 3, 1, &rgba, Rect::new(0.0, 0.0, 8.0, 1.0));
    });
    let image = renderer.snapshot().unwrap();
    let row: Vec<u32> = image.pixels[..8].iter().map(|p| p & 0xff_ffff).collect();
    assert_eq!(row[..4], [0x00ff00; 4]);
    assert_eq!(row[4..], [0x0000ff; 4]);
}

/// A hinted monospaced font of this platform, if present.
fn hinted_font() -> Option<FontSpec> {
    let path = if cfg!(target_os = "macos") {
        PathBuf::from("/System/Library/Fonts/Supplemental/Andale Mono.ttf")
    } else if cfg!(windows) {
        text::font_path::windows_fonts().join("consola.ttf")
    } else {
        PathBuf::from("/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf")
    };
    path.is_file().then_some(FontSpec::Path(path))
}

/// Hinting leaves fewer partial pixels and keeps advances.
#[test]
fn hinting_sharpens_horizontal_stems_and_keeps_advances() {
    let Some(font) = hinted_font() else {
        return;
    };
    // Returns the end x and the ink's total distance from empty or full; lower is sharper.
    let draw = |hinting: bool| {
        let black = Color::hex(0x000000);
        let mut renderer = Renderer::offscreen_with(
            120.0,
            24.0,
            1.0,
            black,
            &fonts(&[], std::slice::from_ref(&font)),
        )
        .unwrap();
        renderer.set_hinting(hinting);
        let mut end = 0.0;
        renderer.draw(|frame| {
            let (all, white) = (frame.bounds(), Color::hex(0xffffff));
            end = frame.text(Font::mono(13.0), (4.0, 17.0), "EFHLTZ=_-+", white, all);
        });
        let image = renderer.snapshot().unwrap();
        let ink = |p: &u32| (p & 0xff).min(255 - (p & 0xff));
        (end, image.pixels.iter().map(ink).sum::<u32>())
    };
    let (plain_end, plain) = draw(false);
    let (hinted_end, hinted) = draw(true);
    assert_eq!(hinted_end, plain_end);
    assert!(
        (hinted as f32) < plain as f32 * 0.9,
        "unhinted {plain}, hinted {hinted}"
    );
}

#[test]
fn emoji_are_rasterized_once_whatever_the_pen_position() {
    let mut renderer = Renderer::offscreen(200.0, 60.0, 1.0, Color::hex(0xffffff)).unwrap();
    // Skip without a color emoji font; fontconfig may substitute one lacking emoji.
    let has_emoji = (renderer.fonts.0.borrow_mut().fonts.emoji_face())
        .is_some_and(|(_, face)| face.font().charmap().map('😀') != 0);
    if !has_emoji {
        return;
    }
    let draw = |renderer: &mut Renderer, text: &str| {
        let before = renderer.fonts.0.borrow().cached();
        renderer.draw(|frame| {
            let all = frame.bounds();
            for step in 0..4 {
                let x = 10.0 + 40.0 * step as f32 + 0.25 * step as f32;
                frame.text(Font::ui(20.0), (x, 30.0), text, Color::hex(0x000000), all);
            }
        });
        renderer.fonts.0.borrow().cached() - before
    };
    // Letters cache per quarter pixel; emoji snap to whole pixels.
    assert_eq!(draw(&mut renderer, "a"), 4);
    assert_eq!(draw(&mut renderer, "😀"), 1);
    assert_eq!(draw(&mut renderer, "👍\u{1f3fd}"), 1);
}

/// Results for a size do not depend on which nearby size came first.
#[test]
fn nearby_sizes_measure_the_same_whatever_came_first() {
    let text = "Measure this sentence";
    let fresh = Renderer::offscreen(200.0, 40.0, 1.0, Color::hex(0)).unwrap();
    let alone = fresh.font_system().measure(Font::ui(14.2), text);
    let warmed = Renderer::offscreen(200.0, 40.0, 1.0, Color::hex(0)).unwrap();
    let _ = warmed.font_system().measure(Font::ui(14.0), text);
    assert_eq!(warmed.font_system().measure(Font::ui(14.2), text), alone);

    let draw = |renderer: &mut Renderer| {
        renderer.draw(|frame| {
            let all = frame.bounds();
            frame.text(Font::ui(14.2), (2.0, 20.0), text, Color::hex(0xffffff), all);
        });
        renderer.snapshot().unwrap().pixels.clone()
    };
    let mut first = Renderer::offscreen(200.0, 40.0, 1.0, Color::hex(0)).unwrap();
    let mut second = Renderer::offscreen(200.0, 40.0, 1.0, Color::hex(0)).unwrap();
    second.draw(|frame| {
        let all = frame.bounds();
        frame.text(Font::ui(14.0), (2.0, 20.0), text, Color::hex(0xffffff), all);
    });
    assert_eq!(draw(&mut first), draw(&mut second));
}

#[test]
fn extreme_input_draws_nothing_wrong_and_never_panics() {
    let mut renderer = Renderer::offscreen(40.0, 20.0, 1.5, Color::hex(0)).unwrap();
    renderer.draw(|frame| {
        let all = frame.bounds();
        let white = Color::hex(0xffffff);
        frame.rounded(Rect::new(-2e9, 0.0, 4e9, 10.0), 4.0, white);
        frame.shadow(Rect::new(-3e9, -3e9, 6e9, 6e9), 4.0, 8.0, 0.0, white, None);
        frame.rect(Rect::new(f32::NAN, 0.0, 10.0, 10.0), white);
        frame.stroke(&[Stroke::Line(0.0, 10.0, 40.0, 10.0)], -4.0, white, all);
        frame.stroke(&[Stroke::Line(0.0, 10.0, 40.0, 10.0)], f32::NAN, white, all);
        let face = Font::ui(14.0);
        let mut spans = 0;
        frame.selection_spans(face, "abc", Direction::Ltr, 5..7, |_, _| spans += 1);
        assert_eq!(spans, 0, "selection entirely past the text: no spans");
        frame.selection_spans(face, "中文", Direction::Ltr, 1..9, |_, _| spans += 1);
        assert_eq!(spans, 1, "selection snaps back to a char boundary");
    });
    let image = renderer.snapshot().unwrap();
    assert_eq!(
        image.pixels[(image.width * 2 + 30) as usize] & 0xffffff,
        0xffffff
    );
}

/// Draws `c` with `fonts` at 30 logical pixels and returns its total ink and advance.
#[cfg(target_os = "macos")]
fn ink_of(fonts: &FontSet, kind: FontKind, style: FontStyle, c: char) -> (u32, f32) {
    let black = Color::hex(0x000000);
    let mut renderer = Renderer::offscreen_with(60.0, 40.0, 1.0, black, fonts).unwrap();
    let mut advance = 0.0;
    renderer.draw(|frame| {
        let all = frame.bounds();
        let text = c.to_string();
        let white = Color::hex(0xffffff);
        advance = frame.text(
            Font {
                weight: FontWeight((400 + i16::from(style.step) * 100) as u16),
                italic: style.italic,
                ..Font::new(kind, 30.0)
            },
            (5.0, 32.0),
            &text,
            white,
            all,
        ) - 5.0;
    });
    let image = renderer.snapshot().unwrap();
    (image.pixels.iter().map(|p| p & 0xff).sum(), advance)
}

/// A font that cannot get heavier is widened: more ink, and the advance grows by the widening.
#[cfg(target_os = "macos")]
#[test]
fn faux_bold_is_heavier_and_wider() {
    let monaco = fonts(
        &[FontSpec::Path("/System/Library/Fonts/Monaco.ttf".into())],
        &[],
    );
    let bold = FontStyle {
        step: 3,
        italic: false,
    };
    let (regular, regular_advance) = ink_of(&monaco, FontKind::Ui, FontStyle::default(), 'H');
    let (heavy, heavy_advance) = ink_of(&monaco, FontKind::Ui, bold, 'H');
    assert!(heavy as f32 > regular as f32 * 1.15, "{regular} → {heavy}");
    let widened = heavy_advance - regular_advance;
    assert!(
        (widened - 30.0 * text::BOLD_RATIO).abs() < 1e-3,
        "{widened}"
    );
}

/// Every weight step is its own weight: ink grows from thin to black on a font with a weight
/// axis, and on one without, where widened strokes stand in.
#[cfg(target_os = "macos")]
#[test]
fn ink_grows_with_each_weight() {
    for path in [
        "/System/Library/Fonts/SFNS.ttf",
        "/System/Library/Fonts/Monaco.ttf",
    ] {
        let set = fonts(&[FontSpec::Path(path.into())], &[]);
        let ink = |step: i8| {
            let style = FontStyle {
                step,
                italic: false,
            };
            ink_of(&set, FontKind::Ui, style, 'H').0
        };
        let (regular, medium, bold, black) = (ink(0), ink(1), ink(3), ink(5));
        assert!(regular < medium && medium < bold && bold < black, "{path}");
        // Strokes are never thinned: a font without lighter weights stays as it is.
        assert!(ink(-3) <= regular, "{path}");
    }
}

/// Fonts given as bytes take another weight from the others given so, and widen for the rest.
#[test]
fn built_in_fonts_reach_other_weights() {
    const INTER: &[u8] = include_bytes!("../../../../assets/fonts/Inter-Regular.ttf");
    const SEMIBOLD: &[u8] = include_bytes!("../../../../assets/fonts/Inter-SemiBold.ttf");
    let set = fonts(&[FontSpec::Bytes(INTER), FontSpec::Bytes(SEMIBOLD)], &[]);
    let renderer = Renderer::offscreen_with(40.0, 40.0, 1.0, Color::hex(0), &set).unwrap();
    let width =
        |weight: FontWeight| renderer.font_system().measure(Font::ui(30.0).weight(weight), "H");
    let regular = width(FontWeight::NORMAL);
    // Semibold is the other font: its own advance, nothing added.
    let semibold = width(FontWeight::SEMIBOLD);
    assert!(semibold > regular, "{regular} {semibold}");
    // No font lies at medium: the regular one, a hundred units wider.
    let medium = width(FontWeight::MEDIUM) - regular;
    assert!(
        (medium - 30.0 * text::BOLD_RATIO / 3.0).abs() < 1e-3,
        "{medium}"
    );
    // Nothing is lighter than regular.
    assert_eq!(width(FontWeight::LIGHT), regular);
    // Weights are rounded to a hundred.
    assert_eq!(width(FontWeight(640)), semibold);
}

/// Monospaced italics without an italic face slant the upright glyphs, fallback CJK included.
#[cfg(target_os = "macos")]
#[test]
fn monospaced_italics_slant_without_an_italic_face() {
    let monaco = fonts(
        &[],
        &[FontSpec::Path("/System/Library/Fonts/Monaco.ttf".into())],
    );
    let lean = |italic: bool, c: char| {
        let black = Color::hex(0x000000);
        let mut renderer = Renderer::offscreen_with(40.0, 40.0, 1.0, black, &monaco).unwrap();
        renderer.draw(|frame| {
            let (all, white) = (frame.bounds(), Color::hex(0xffffff));
            let style = FontStyle { step: 0, italic };
            let at = (5.0, 32.0);
            frame.cell_char(
                Font {
                    weight: FontWeight((400 + i16::from(style.step) * 100) as u16),
                    italic: style.italic,
                    ..Font::mono(30.0)
                },
                at,
                30.0,
                1,
                c,
                white,
                all,
            );
        });
        let image = renderer.snapshot().unwrap();
        let w = image.width as usize;
        let mean_x = |rows: std::ops::Range<usize>| {
            let (mut sum, mut n) = (0.0, 0.0);
            for y in rows {
                for x in 0..w {
                    let ink = (image.pixels[y * w + x] & 0xff) as f32;
                    sum += ink * x as f32;
                    n += ink;
                }
            }
            sum / n
        };
        (mean_x(6..18), mean_x(18..30))
    };
    let (top, bottom) = lean(false, '|');
    assert!(
        (top - bottom).abs() < 0.5,
        "upright is vertical: {top} {bottom}"
    );
    let (top, bottom) = lean(true, '|');
    assert!(top > bottom + 1.0, "italic slants right: {top} {bottom}");
    let (upright_top, upright_bottom) = lean(false, '中');
    let (top, bottom) = lean(true, '中');
    assert!(
        top - bottom > upright_top - upright_bottom + 1.0,
        "Chinese slants right too: {top} {bottom}"
    );
}

/// The weight applies to fonts with an axis, without one and with system outlines, keeping
/// advances; an axis or named instances also make text lighter.
#[cfg(target_os = "macos")]
#[test]
fn font_weight_changes_the_ink_of_every_kind_of_font() {
    let sf = FontSpec::Path("/System/Library/Fonts/SFNSMono.ttf".into());
    let monaco = FontSpec::Path("/System/Library/Fonts/Monaco.ttf".into());
    let ink = |spec: &FontSpec, weight: u16, c: char| {
        let mut set = fonts(&[], std::slice::from_ref(spec));
        set.weights = FontWeights::uniform(FontWeight(weight));
        let mut renderer = Renderer::offscreen(60.0, 40.0, 1.0, Color::hex(0)).unwrap();
        renderer.set_fonts(&set).unwrap();
        let mut advance = 0.0;
        renderer.draw(|frame| {
            let all = frame.bounds();
            let text = c.to_string();
            let white = Color::hex(0xffffff);
            advance = frame.text(Font::mono(30.0), (5.0, 32.0), &text, white, all);
        });
        let image = renderer.snapshot().unwrap();
        let sum: u32 = image.pixels.iter().map(|p| p & 0xff).sum();
        (sum, advance)
    };
    // Chinese falls on PingFang, outlined by the system, which takes named instances.
    for (spec, c, thinner) in [(&sf, 'H', true), (&monaco, 'H', false), (&sf, '中', true)] {
        let (regular, width) = ink(spec, 400, c);
        let (bold, bold_width) = ink(spec, 700, c);
        let (light, light_width) = ink(spec, 300, c);
        assert!(
            bold as f32 > regular as f32 * 1.15,
            "{c}：{regular} → {bold}"
        );
        assert_eq!((bold_width, light_width), (width, width), "{c}");
        if thinner {
            assert!(
                (light as f32) < regular as f32 * 0.95,
                "{c}：{regular} → {light}"
            );
        } else {
            assert_eq!(light, regular, "{c}");
        }
    }
}

/// The weights of interface text, monospaced text and a stack are independent, fallback CJK
/// included; at equal weights the stack draws as monospaced text.
#[cfg(target_os = "macos")]
#[test]
fn each_kind_of_text_keeps_its_own_weight() {
    const TERMINAL: FontKind = FontKind::Custom(0);
    let sf = FontSpec::Path("/System/Library/Fonts/SFNSMono.ttf".into());
    let ink = |(ui, mono, terminal): (u16, u16, u16), kind: FontKind, c: char| {
        let mut set = fonts(&[], std::slice::from_ref(&sf));
        set.weights = FontWeights {
            ui: FontWeight(ui),
            mono: FontWeight(mono),
        };
        assert_eq!(
            set.add(FontStack::monospaced(Vec::new()).weight(FontWeight(terminal))),
            TERMINAL
        );
        ink_of(&set, kind, FontStyle::default(), c).0
    };
    let bolder = |bold: u32, regular: u32| bold as f32 > regular as f32 * 1.15;
    for c in ['H', '中'] {
        let regular = |kind| ink((400, 400, 400), kind, c);
        let (mono, ui, terminal) = (
            regular(FontKind::Mono),
            regular(FontKind::Ui),
            regular(TERMINAL),
        );
        assert_eq!(terminal, mono, "{c}");
        // Only the terminal is heavier.
        assert!(bolder(ink((400, 400, 700), TERMINAL, c), terminal), "{c}");
        assert_eq!(ink((400, 400, 700), FontKind::Mono, c), mono, "{c}");
        // Only monospaced text is heavier.
        assert!(bolder(ink((400, 700, 400), FontKind::Mono, c), mono), "{c}");
        assert_eq!(ink((400, 700, 400), FontKind::Ui, c), ui, "{c}");
        assert_eq!(ink((400, 700, 400), TERMINAL, c), terminal, "{c}");
        // Only interface text is heavier.
        assert!(bolder(ink((700, 400, 400), FontKind::Ui, c), ui), "{c}");
        assert_eq!(ink((700, 400, 400), FontKind::Mono, c), mono, "{c}");
        assert_eq!(ink((700, 400, 400), TERMINAL, c), terminal, "{c}");
    }
}

/// Replacing fonts takes effect at once and for every renderer sharing them.
#[test]
fn set_fonts_changes_shared_renderers_too() {
    let black = Color::hex(0);
    let mut first = Renderer::offscreen(80.0, 40.0, 1.0, black).unwrap();
    let mut second = Renderer::offscreen(80.0, 40.0, 1.0, black).unwrap();
    second.set_font_system(first.font_system().clone());
    let regular = second.font_system().measure(Font::ui(20.0), "Hello");
    let set = FontSet {
        weights: FontWeights::uniform(FontWeight::BLACK),
        ..FontSet::default()
    };
    first.set_fonts(&set).unwrap();
    let heavy = second.font_system().measure(Font::ui(20.0), "Hello");
    // Heavier glyphs are never narrower; widened ones are wider.
    assert!(heavy >= regular, "{regular} {heavy}");
    let ink = |renderer: &mut Renderer| {
        renderer.draw(|frame| {
            let all = frame.bounds();
            frame.text(
                Font::ui(20.0),
                (4.0, 28.0),
                "Hello",
                Color::hex(0xffffff),
                all,
            );
        });
        renderer.snapshot().unwrap().pixels.iter().map(|p| p & 0xff).sum::<u32>()
    };
    let heavier = ink(&mut second);
    first.set_fonts(&FontSet::default()).unwrap();
    assert!(
        heavier > ink(&mut second),
        "the default weight has less ink"
    );
}

/// Clusters follow the script: a letter with its marks, a conjunct and a kinzi with its
/// consonant are one each, cover the text without gaps, and lie left to right.
#[cfg(target_os = "macos")]
#[test]
fn clusters_keep_what_a_script_joins() {
    let renderer = Renderer::offscreen(10.0, 10.0, 1.0, Color::hex(0xffffff)).unwrap();
    let font = Font::mono(20.0);
    let clusters = |text: &str| {
        let mut found = Vec::new();
        renderer.font_system().clusters(font, text, Direction::of(text), |cluster| {
            found.push(cluster)
        });
        found
    };
    for whole in ["ที่", "क्ष", "င်္က", "ខ្ម"] {
        let found = clusters(whole);
        assert_eq!(found.len(), 1, "{whole}: {found:?}");
        assert_eq!(found[0].range, 0..whole.len(), "{whole}");
        assert!(found[0].width > 0.0, "{whole}");
    }
    let line = "ab ที่นี่ हिन्दी";
    let found = clusters(line);
    let mut end = 0;
    for pair in found.windows(2) {
        assert!(pair[1].x >= pair[0].x, "{pair:?}");
    }
    for cluster in &found {
        assert_eq!(cluster.range.start, end, "{found:?}");
        assert!(line.is_char_boundary(cluster.range.end));
        end = cluster.range.end;
    }
    assert_eq!(end, line.len());
    // The same from the fonts alone, before any renderer exists.
    let fonts = renderer.font_system().clone();
    let mut count = 0;
    fonts.clusters(font, line, Direction::Ltr, |_| count += 1);
    assert_eq!(count, found.len());
}

/// A shaped cluster is drawn inside its cells, centered when narrower.
#[test]
fn cell_text_stays_in_its_cells() {
    let mut renderer = Renderer::offscreen(120.0, 40.0, 1.0, Color::hex(0xffffff)).unwrap();
    let font = Font::mono(20.0);
    let cell = renderer.font_system().metrics(font).cell;
    renderer.draw(|frame| {
        let clip = frame.bounds();
        frame.cell_text(font, (40.0, 28.0), cell, 3, "i", Color::hex(0x000000), clip);
    });
    let snapshot = renderer.snapshot().unwrap();
    let inked: Vec<usize> = (0..snapshot.width as usize)
        .filter(|&x| {
            (0..snapshot.height as usize)
                .any(|y| snapshot.pixels[y * snapshot.width as usize + x] & 0xff < 0x80)
        })
        .collect();
    let (left, right) = (*inked.first().expect("ink"), *inked.last().expect("ink"));
    let middle = 40.0 + 1.5 * cell;
    assert!(
        left as f32 >= 40.0 + cell && (right as f32) < 40.0 + 2.0 * cell,
        "{left} {right}"
    );
    assert!(
        ((left + right) as f32 / 2.0 - middle).abs() < 2.0,
        "{left} {right} {middle}"
    );
}
