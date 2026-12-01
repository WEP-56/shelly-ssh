//! Fixed fonts for the browser examples and the tests. A browser has no system fonts, so every
//! character an example shows comes from here; tests use them to render the same on every
//! machine. The site's rows are measured with the same fonts.
//!
//! Inter and Geist Mono are whole; the Noto fonts are cut down to the characters the examples
//! use by `scripts/site-fonts.sh`.

use cpui::{FontSet, FontSpec};

/// Returns the fonts of the browser examples.
pub fn set() -> FontSet {
    let mut fonts = FontSet::default();
    fonts.ui = vec![
        FontSpec::Bytes(include_bytes!("fonts/Inter-Regular.ttf")),
        FontSpec::Bytes(include_bytes!("fonts/Inter-SemiBold.ttf")),
        FontSpec::Bytes(include_bytes!("fonts/NotoSansSC-Subset.ttf")),
        FontSpec::Bytes(include_bytes!("fonts/NotoSansArabic-Subset.ttf")),
        FontSpec::Bytes(include_bytes!("fonts/NotoSansHebrew-Subset.ttf")),
    ];
    fonts.mono = vec![FontSpec::Bytes(include_bytes!(
        "fonts/GeistMono-Regular.ttf"
    ))];
    fonts
}
