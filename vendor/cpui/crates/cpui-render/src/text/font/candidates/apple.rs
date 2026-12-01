//! Apple platforms: the fonts macOS and iOS ship, and CoreText's pick for other characters.

use super::{Candidates, Choices, Generics};
use crate::text::font::offers;
use crate::text::font_path::FontFile;

/// Returns the fonts of iOS. Their paths vary between releases, so CoreText is asked by name.
#[cfg(target_os = "ios")]
pub(super) fn defaults() -> Candidates {
    let (mut mono, mut ui_paths): (Vec<FontFile>, Vec<FontFile>) = (Vec::new(), Vec::new());
    let named = |names: &[&str]| -> Vec<FontFile> {
        names
            .iter()
            .filter_map(|name| crate::text::font_path::exact_font(name))
            .collect()
    };
    mono.extend(named(&["Menlo", "Courier"]));
    ui_paths.extend(named(&["Helvetica Neue", "Helvetica"]));
    let fallbacks = vec![
        named(&["PingFang SC", "Heiti SC"]),
        named(&["SF Arabic", "Geeza Pro"]),
        named(&["SF Hebrew", "Arial Hebrew"]),
        named(&["Apple Color Emoji"]),
    ];
    Candidates {
        mono,
        ui: ui_paths,
        math: named(&["STIX Two Math"]),
        mono_rest: Vec::new(),
        ui_rest: Vec::new(),
        fallbacks: fallbacks.into_iter().map(Choices::files).collect(),
        emoji: 3,
    }
}

/// File holding `PingFang` (macOS 15 and later).
#[cfg(not(target_os = "ios"))]
const PINGFANG: &str =
    "/System/Library/PrivateFrameworks/FontServices.framework/Resources/Reserved/PingFangUI.ttc";

/// Returns the fonts of macOS, by path.
#[cfg(not(target_os = "ios"))]
pub(super) fn defaults() -> Candidates {
    let (mut mono, mut ui_paths): (Vec<FontFile>, Vec<FontFile>) = (Vec::new(), Vec::new());
    let paths =
        |list: &[&str]| -> Vec<FontFile> { list.iter().copied().map(FontFile::first).collect() };
    mono.extend(paths(&[
        "/System/Library/Fonts/SFNSMono.ttf",
        "/System/Library/Fonts/Menlo.ttc",
        "/System/Library/Fonts/Monaco.ttf",
    ]));
    ui_paths.extend(paths(&[
        "/System/Library/Fonts/SFNS.ttf",
        "/System/Library/Fonts/Helvetica.ttc",
    ]));

    Candidates {
        mono,
        ui: ui_paths,
        math: paths(&["/System/Library/Fonts/Supplemental/STIXTwoMath.otf"]),
        mono_rest: Vec::new(),
        ui_rest: Vec::new(),
        fallbacks: vec![
            // Since macOS 15 PingFang glyphs are only in `hvgl`; older systems lack the
            // file and use the next fonts.
            std::iter::once(FontFile {
                path: PINGFANG.into(),
                postscript: Some("PingFangSC-Regular".to_owned()),
                index: None,
            })
            .chain(paths(&[
                "/System/Library/Fonts/Hiragino Sans GB.ttc",
                "/System/Library/Fonts/STHeiti Medium.ttc",
                "/System/Library/Fonts/STHeiti Light.ttc",
            ]))
            .collect(),
            paths(&[
                "/System/Library/Fonts/SFArabic.ttf",
                "/System/Library/Fonts/GeezaPro.ttc",
            ]),
            paths(&[
                "/System/Library/Fonts/SFHebrew.ttf",
                "/System/Library/Fonts/ArialHB.ttc",
            ]),
            paths(&["/System/Library/Fonts/Menlo.ttc"]),
            paths(&["/System/Library/Fonts/Apple Symbols.ttf"]),
            paths(&["/System/Library/Fonts/Apple Color Emoji.ttc"]),
            paths(&["/System/Library/Fonts/AppleSDGothicNeo.ttc"]),
        ]
        .into_iter()
        .map(Choices::files)
        .collect(),
        emoji: 5,
    }
}

/// The fonts of each generic family, by priority. CoreText does not return the interface font
/// by name; `exact_font` maps `SF Pro` to its file.
pub(super) const GENERIC: Generics = Generics {
    serif: &["Times", "Songti SC"],
    sans_serif: &[
        "Helvetica",
        "PingFang SC",
        "STHeitiSC-Light",
        "HiraginoSansGB-W3",
    ],
    monospace: &["Courier", "Menlo"],
    cursive: &["Apple Chancery"],
    fantasy: &["Papyrus"],
    system_ui: &["SF Pro", "Helvetica Neue", "PingFang SC"],
};

/// Fonts that stand in for a system pick whose marks cannot be placed here (see [`offers`]):
/// Thonburi, the pick for Thai, has such tables only. By priority; iOS keeps its fonts in
/// directories that changed between releases.
fn stand_ins() -> Vec<FontFile> {
    let named = |path: &str, postscript: &str| FontFile {
        path: path.into(),
        postscript: Some(postscript.to_owned()),
        index: None,
    };
    vec![
        named(
            "/System/Library/Fonts/Supplemental/SukhumvitSet.ttc",
            "SukhumvitSet-Text",
        ),
        FontFile::first("/System/Library/Fonts/Core/ThonburiUI.ttc"),
        FontFile::first("/System/Library/Fonts/LanguageSupport/ThonburiUI.ttc"),
        FontFile::first("/System/Library/Fonts/Supplemental/Ayuthaya.ttf"),
    ]
}

/// Returns the font CoreText substitutes for `c`, among every installed font, or a stand-in
/// when its marks cannot be placed here.
pub(super) fn font_for_char(c: char) -> Option<FontFile> {
    #[cfg(target_vendor = "apple")]
    let picked = crate::text::font_path::apple_font_for_char(c);
    #[cfg(not(target_vendor = "apple"))]
    let picked: Option<FontFile> = None;
    let usable = |file: &FontFile| offers(file, c) == Some((true, true));
    if picked.as_ref().is_some_and(usable) {
        return picked;
    }
    // A pick that cannot be shaped still shows the letters: better than nothing.
    stand_ins().into_iter().find(usable).or(picked)
}
