//! Emoji sequence rules: which characters combine into one image and which show as emoji by
//! default. Text layout uses them for columns and wrapping, the renderer to compose sequences.

/// Variation selector 15: requests text presentation.
pub const VS15: char = '\u{fe0e}';
/// Variation selector 16: requests emoji presentation.
pub const VS16: char = '\u{fe0f}';
/// Zero-width joiner: joins the emoji before and after it into one image.
pub const ZWJ: char = '\u{200d}';
/// Keycap: combines with a preceding digit, `#` or `*` into a key image.
pub const KEYCAP: char = '\u{20e3}';

/// Sorted inclusive ranges of Unicode 16 `Emoji_Presentation`. U+1FA70–U+1FAFF is listed whole;
/// its unassigned code points have no glyphs.
const PRESENTATION: &[(u32, u32)] = &[
    (0x231A, 0x231B),
    (0x23E9, 0x23EC),
    (0x23F0, 0x23F0),
    (0x23F3, 0x23F3),
    (0x25FD, 0x25FE),
    (0x2614, 0x2615),
    (0x2648, 0x2653),
    (0x267F, 0x267F),
    (0x2693, 0x2693),
    (0x26A1, 0x26A1),
    (0x26AA, 0x26AB),
    (0x26BD, 0x26BE),
    (0x26C4, 0x26C5),
    (0x26CE, 0x26CE),
    (0x26D4, 0x26D4),
    (0x26EA, 0x26EA),
    (0x26F2, 0x26F3),
    (0x26F5, 0x26F5),
    (0x26FA, 0x26FA),
    (0x26FD, 0x26FD),
    (0x2705, 0x2705),
    (0x270A, 0x270B),
    (0x2728, 0x2728),
    (0x274C, 0x274C),
    (0x274E, 0x274E),
    (0x2753, 0x2755),
    (0x2757, 0x2757),
    (0x2795, 0x2797),
    (0x27B0, 0x27B0),
    (0x27BF, 0x27BF),
    (0x2B1B, 0x2B1C),
    (0x2B50, 0x2B50),
    (0x2B55, 0x2B55),
    (0x1F004, 0x1F004),
    (0x1F0CF, 0x1F0CF),
    (0x1F18E, 0x1F18E),
    (0x1F191, 0x1F19A),
    (0x1F1E6, 0x1F1FF),
    (0x1F201, 0x1F201),
    (0x1F21A, 0x1F21A),
    (0x1F22F, 0x1F22F),
    (0x1F232, 0x1F236),
    (0x1F238, 0x1F23A),
    (0x1F250, 0x1F251),
    (0x1F300, 0x1F320),
    (0x1F32D, 0x1F335),
    (0x1F337, 0x1F37C),
    (0x1F37E, 0x1F393),
    (0x1F3A0, 0x1F3CA),
    (0x1F3CF, 0x1F3D3),
    (0x1F3E0, 0x1F3F0),
    (0x1F3F4, 0x1F3F4),
    (0x1F3F8, 0x1F43E),
    (0x1F440, 0x1F440),
    (0x1F442, 0x1F4FC),
    (0x1F4FF, 0x1F53D),
    (0x1F54B, 0x1F54E),
    (0x1F550, 0x1F567),
    (0x1F57A, 0x1F57A),
    (0x1F595, 0x1F596),
    (0x1F5A4, 0x1F5A4),
    (0x1F5FB, 0x1F64F),
    (0x1F680, 0x1F6C5),
    (0x1F6CC, 0x1F6CC),
    (0x1F6D0, 0x1F6D2),
    (0x1F6D5, 0x1F6D7),
    (0x1F6DC, 0x1F6DF),
    (0x1F6EB, 0x1F6EC),
    (0x1F6F4, 0x1F6FC),
    (0x1F7E0, 0x1F7EB),
    (0x1F7F0, 0x1F7F0),
    (0x1F90C, 0x1F93A),
    (0x1F93C, 0x1F945),
    (0x1F947, 0x1F9FF),
    (0x1FA70, 0x1FAFF),
];

/// Returns whether `c` shows as emoji by default (not `☺` or `✔`).
pub fn presentation(c: char) -> bool {
    let code = c as u32;
    code >= PRESENTATION[0].0
        && PRESENTATION
            .binary_search_by(|&(start, end)| {
                if code < start {
                    std::cmp::Ordering::Greater
                } else if code > end {
                    std::cmp::Ordering::Less
                } else {
                    std::cmp::Ordering::Equal
                }
            })
            .is_ok()
}

/// Returns whether `c` is a skin tone modifier (U+1F3FB to U+1F3FF).
pub fn modifier(c: char) -> bool {
    matches!(c, '\u{1f3fb}'..='\u{1f3ff}')
}

/// Returns whether `c` is a regional indicator (U+1F1E6 to U+1F1FF); two form a flag.
pub fn regional(c: char) -> bool {
    matches!(c, '\u{1f1e6}'..='\u{1f1ff}')
}

/// Tag characters, which spell regional flags.
fn tag(c: char) -> bool {
    matches!(c, '\u{e0020}'..='\u{e007f}')
}

fn keycap_base(c: char) -> bool {
    matches!(c, '0'..='9' | '#' | '*')
}

/// Returns whether `c` is treated as pictographic: emoji, or symbols that can become emoji.
///
/// Tests only the ranges U+2190–U+2BFF and U+1F000–U+1FAFF, so it accepts other characters too.
pub fn pictographic(c: char) -> bool {
    // Covers all of `PRESENTATION`.
    matches!(c, '\u{2190}'..='\u{2bff}' | '\u{1f000}'..='\u{1faff}')
}

/// Whether a zero-width joiner may follow `c`.
fn ends_emoji(c: char) -> bool {
    presentation(c) || c == VS16 || modifier(c) || c == '\u{e007f}'
}

/// Returns whether `c` continues the emoji sequence after the two characters `before` it (farther
/// first, `None` when absent).
///
/// - A variation selector follows any visible character.
/// - A skin tone follows a pictographic symbol or VS16.
/// - A keycap follows a digit, `#` or `*`, optionally with VS16 between.
/// - A tag character follows U+1F3F4 or another tag character.
/// - A zero-width joiner follows an emoji, and joins a pictographic symbol after it. Joiners in
///   Indic scripts do not count.
///
/// For regional indicator pairs see [`sequence_len`].
pub fn joined(before: (Option<char>, Option<char>), c: char) -> bool {
    let (Some(previous), earlier) = (before.1, before.0) else {
        return false;
    };
    // Everything that continues a sequence is at least ZWJ.
    if c < ZWJ {
        return false;
    }
    match c {
        VS15 | VS16 => !(previous.is_whitespace() || previous.is_control() || previous == ZWJ),
        ZWJ => ends_emoji(previous),
        KEYCAP => keycap_base(previous) || (previous == VS16 && earlier.is_some_and(keycap_base)),
        c if modifier(c) => pictographic(previous) || previous == VS16,
        c if tag(c) => tag(previous) || previous == '\u{1f3f4}',
        c => previous == ZWJ && pictographic(c) && earlier.is_some_and(ends_emoji),
    }
}

/// Returns the length in characters of the emoji sequence at the start of `chars`: 1 without a
/// multi-character sequence, 0 when empty.
pub fn sequence_len(chars: impl IntoIterator<Item = char>) -> usize {
    let mut chars = chars.into_iter();
    let Some(base) = chars.next() else {
        return 0;
    };
    if regional(base) {
        return 1 + usize::from(chars.next().is_some_and(regional));
    }
    let mut before = (None, Some(base));
    let mut len = 1;
    for c in chars {
        if !joined(before, c) {
            break;
        }
        before = (before.1, Some(c));
        len += 1;
    }
    len
}

/// Returns whether `c` right after `previous` may belong to the same emoji sequence.
///
/// A cheap filter: confirm a true result with [`sequence_len`] or [`joined`].
#[inline]
pub fn may_join(previous: char, c: char) -> bool {
    c >= ZWJ
        && (previous == ZWJ
            || matches!(c, VS15 | VS16 | ZWJ | KEYCAP)
            || modifier(c)
            || tag(c)
            || (regional(previous) && regional(c)))
}

/// Returns whether the sequence `unit` shows as emoji.
///
/// Sequences with VS15 show as text. ASCII is emoji only in a keycap.
pub fn presents_as_emoji(unit: &str) -> bool {
    let base = unit.chars().next().unwrap_or(' ');
    !unit.contains(VS15) && (!base.is_ascii() || unit.contains(KEYCAP))
}

/// Returns whether `c` is not drawn on its own within a sequence.
pub fn ignorable(c: char) -> bool {
    matches!(c, VS15 | VS16 | ZWJ) || tag(c)
}

/// One drawing unit of a text: a single character or an emoji sequence.
pub enum Unit<'a> {
    /// A single character.
    Char(char),
    /// An emoji sequence of several characters.
    Sequence(&'a str),
}

/// Splits `text` into drawing units.
pub fn units(text: &str) -> impl Iterator<Item = Unit<'_>> {
    indexed_units(text).map(|(_, unit)| unit)
}

/// Splits text into drawing units with their starting byte offsets.
pub(crate) fn indexed_units(text: &str) -> impl Iterator<Item = (usize, Unit<'_>)> {
    let mut chars = text.char_indices().peekable();
    std::iter::from_fn(move || {
        let (start, c) = chars.next()?;
        if !chars.peek().is_some_and(|&(_, next)| may_join(c, next)) {
            return Some((start, Unit::Char(c)));
        }
        let len = sequence_len(text[start..].chars());
        let mut end = start + c.len_utf8();
        for _ in 1..len {
            end += chars.next().map_or(0, |(_, c)| c.len_utf8());
        }
        let unit = match len {
            1 => Unit::Char(c),
            _ => Unit::Sequence(&text[start..end]),
        };
        Some((start, unit))
    })
}

#[cfg(test)]
mod tests;
