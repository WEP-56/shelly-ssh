//! Linux font queries through libfontconfig.
//!
//! The library is loaded at run time; without it every function returns empty and callers use the
//! usual font paths. Queries use the safe API of the `fontconfig` crate, and [`raw`] calls C
//! where that API is missing or wrong.

use std::ffi::CString;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

use ::fontconfig::{
    FC_FAMILY, FC_SLANT, FC_SLANT_ITALIC, FC_WEIGHT, FC_WEIGHT_BOLD, Fontconfig, Pattern,
    list_fonts,
};

use super::font_path::FontFile;

pub(super) struct Match {
    pub(super) file: FontFile,
    /// All family names of the result, to tell whether the queried name matched.
    families: Vec<String>,
}

/// Maximum fallback candidates, so a missing font does not make us open every one.
const SORTED_FONTS: usize = 64;

/// Maximum results examined for one character.
const CHAR_FONTS: usize = 8;

/// Maximum fonts in a generic family's chain ([`chain`]), the best match included.
///
/// Users configure a few fonts per family and distributions add some more; each is opened only
/// when the fonts before it lack a character.
const CHAIN_FONTS: usize = 8;

/// Maximum wait for [`sorted`], which blocks the interface during a draw.
///
/// On timeout (e.g. a cache rebuild) fixed candidates are used.
const SORT_TIMEOUT: Duration = Duration::from_secs(2);

/// A family name that cannot exist, to tell aliases from substitutions applied to any name.
const PROBE: &str = "cpui fontconfig probe 2f6d9a";

/// Generic family names, including accepted old spellings.
const GENERIC: [&str; 13] = [
    "serif",
    "sans-serif",
    "monospace",
    "cursive",
    "fantasy",
    "system-ui",
    "emoji",
    "math",
    "fangsong",
    "sans",
    "sans serif",
    "mono",
    "system ui",
];

/// Returns the initialized fontconfig, or `None` if the library is unavailable.
///
/// The configuration loads once, so a private one needs `FONTCONFIG_FILE` set before the first
/// call; its tests run in a child process (see `test_fonts`).
fn current() -> Option<&'static Fontconfig> {
    static CONFIG: OnceLock<Option<Fontconfig>> = OnceLock::new();
    CONFIG.get_or_init(Fontconfig::new).as_ref()
}

/// Returns the best match for `pattern`, such as `monospace:lang=zh-cn`.
pub(super) fn best(pattern: &str) -> Option<Match> {
    let config = current()?;
    let mut pattern = raw::parse(config, pattern)?;
    Match::from_pattern(&raw::font_match(config, &mut pattern)?)
}

/// Returns up to [`SORTED_FONTS`] fonts for `pattern`, best first, trimmed as by [`covering`].
///
/// Queries on another thread; returns nothing after [`SORT_TIMEOUT`].
pub(super) fn sorted(pattern: &str) -> Vec<FontFile> {
    let pattern = pattern.to_owned();
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = sender.send(sorted_files(&pattern));
    });
    receiver.recv_timeout(SORT_TIMEOUT).unwrap_or_default()
}

fn sorted_files(pattern: &str) -> Vec<FontFile> {
    covering(pattern, SORTED_FONTS)
}

/// Returns the fallback chain of a generic family `pattern`, such as `monospace:lang=zh-cn`: the
/// best match, then the other fonts configured for it, trimmed as by [`covering`], at most
/// [`CHAIN_FONTS`]. Empty without fontconfig or a match.
pub(super) fn chain(pattern: &str) -> Vec<FontFile> {
    covering(pattern, CHAIN_FONTS)
}

/// Returns the first font sorted for `pattern` (such as `sans-serif`) that contains `c`.
pub(super) fn for_char(pattern: &str, c: char) -> Option<FontFile> {
    let config = current()?;
    let mut pattern = raw::parse(config, pattern)?;
    raw::sort_for_char(config, &mut pattern, c, CHAR_FONTS)
}

/// Returns the first `limit` sorted fonts, keeping those that add characters (`FcFontSort` trim).
fn covering(pattern: &str, limit: usize) -> Vec<FontFile> {
    let Some(config) = current() else {
        return Vec::new();
    };
    let Some(mut pattern) = raw::parse(config, pattern) else {
        return Vec::new();
    };
    raw::sort(config, &mut pattern, limit)
}

/// Returns all listed font files, sorted and deduplicated; `None` if unavailable.
pub(super) fn files() -> Option<Vec<PathBuf>> {
    let pattern = Pattern::new(current()?).ok()?;
    let set = list_fonts(&pattern, None).ok()?;
    // An empty set has a null `fonts`; `FontSet::iter` then yields nothing without making a slice.
    let mut paths: Vec<PathBuf> = set.iter().filter_map(|font| raw::path(&font)).collect();
    paths.sort_unstable();
    paths.dedup();
    Some(paths)
}

pub(super) fn available() -> bool {
    current().is_some()
}

/// Looks up a literal family name with the given style.
///
/// Matches only installed families, generic names and configured aliases, not fontconfig's
/// fallback for unknown names.
pub(super) fn lookup(family: &str, bold: bool, italic: bool) -> Option<Match> {
    let family = family.trim();
    if family.is_empty() {
        return None;
    }
    let config = current()?;
    let mut matching = request(config, family, bold, italic)?;
    let found = Match::from_pattern(&raw::font_match(config, &mut matching)?)?;
    if is_generic(family) || names_family(&found.families, family) {
        return Some(found);
    }

    // Substitution inserts alias targets. Generic fallbacks also appear for [`PROBE`], so only
    // rules specific to this name make the lists differ.
    let mut substituted = request(current()?, family, bold, italic)?;
    substituted.config_substitute().ok()?;
    let requested = without_family(raw::families(&substituted), family);
    let mut probe = request(current()?, PROBE, bold, italic)?;
    probe.config_substitute().ok()?;
    let probe = without_family(raw::families(&probe), PROBE);
    let added = families_added(&requested, &probe);
    let installed =
        added.iter().any(|name| is_generic(name) || names_family(&found.families, name));
    (!added.is_empty() && installed).then_some(found)
}

fn request<'a>(
    config: &'a Fontconfig,
    family: &str,
    bold: bool,
    italic: bool,
) -> Option<Pattern<'a>> {
    let mut pattern = Pattern::new(config).ok()?;
    add_string(&mut pattern, FC_FAMILY, family)?;
    if bold {
        pattern.add_integer(FC_WEIGHT, FC_WEIGHT_BOLD).ok()?;
    }
    if italic {
        pattern.add_integer(FC_SLANT, FC_SLANT_ITALIC).ok()?;
    }
    Some(pattern)
}

fn add_string(pattern: &mut Pattern<'_>, name: &std::ffi::CStr, value: &str) -> Option<()> {
    let value = CString::new(value).ok()?;
    pattern.add_string(name, &value).ok()
}

impl Match {
    fn from_pattern(pattern: &Pattern<'_>) -> Option<Match> {
        Some(Match {
            file: raw::file(pattern)?,
            families: raw::families(pattern),
        })
    }
}

/// Returns whether `found` contains `family`, ignoring case and whitespace as fontconfig does,
/// but not hyphens or underscores.
fn names_family(found: &[String], family: &str) -> bool {
    let family = family_key(family);
    found.iter().any(|name| family_key(name) == family)
}

fn is_generic(family: &str) -> bool {
    let family = family_key(family);
    GENERIC.iter().any(|generic| family_key(generic) == family)
}

fn family_key(family: &str) -> String {
    family
        .chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect()
}

fn without_family(families: Vec<String>, family: &str) -> Vec<String> {
    let family = family_key(family);
    families.into_iter().filter(|name| family_key(name) != family).collect()
}

/// Returns the names `requested` has beyond `probe`, keeping order and multiplicity.
fn families_added(requested: &[String], probe: &[String]) -> Vec<String> {
    let mut remaining = probe.to_vec();
    requested
        .iter()
        .filter(|family| {
            let key = family_key(family);
            match remaining.iter().position(|name| family_key(name) == key) {
                Some(at) => {
                    remaining.remove(at);
                    false
                }
                None => true,
            }
        })
        .cloned()
        .collect()
}

/// Calls the safe API lacks, limits to UTF-8 or gets wrong.
///
/// [`Pattern`] manages new patterns; new font and character sets are destroyed after use.
// `unsafe` is confined to this module's libfontconfig calls.
#[allow(unsafe_code)]
mod raw {
    use std::ffi::{CStr, CString, c_char, c_int};
    use std::os::unix::ffi::OsStrExt;
    use std::path::PathBuf;
    use std::ptr::{self, NonNull};

    use ::fontconfig::{FC_FAMILY, FC_FILE, FC_POSTSCRIPT_NAME, Fontconfig, Pattern};
    use fontconfig_sys as sys;
    use fontconfig_sys::constants::FC_CHARSET;
    use fontconfig_sys::statics::{LIB, LIB_RESULT};

    use crate::text::font_path::FontFile;

    /// Parses fontconfig pattern syntax.
    pub(super) fn parse<'a>(config: &'a Fontconfig, pattern: &str) -> Option<Pattern<'a>> {
        if LIB_RESULT.is_err() {
            return None;
        }
        let pattern = CString::new(pattern).ok()?;
        // SAFETY: the library is loaded, `pattern` is NUL-terminated and the result is
        // null-checked.
        let raw = unsafe { (LIB.FcNameParse)(pattern.as_ptr().cast::<u8>()) };
        let raw = NonNull::new(raw)?;
        // SAFETY: `FcNameParse` returns a new pattern owned here; `raw` is not used again.
        Some(unsafe { adopt(config, raw) })
    }

    /// Substitutes configuration and defaults, then returns the best match.
    ///
    /// Calls `FcFontMatch` because `Pattern::font_match` adds a reference, leaking the result.
    pub(super) fn font_match<'a>(
        config: &'a Fontconfig,
        pattern: &mut Pattern<'_>,
    ) -> Option<Pattern<'a>> {
        if LIB_RESULT.is_err() {
            return None;
        }
        pattern.config_substitute().ok()?;
        pattern.default_substitute();
        let mut result = sys::FcResultNoMatch;
        // SAFETY: the library is loaded, `pattern` is valid, a null config means the current one
        // and `result` is a writable local. The return value is null-checked.
        let raw = unsafe { (LIB.FcFontMatch)(ptr::null_mut(), pattern.as_mut_ptr(), &mut result) };
        let raw = NonNull::new(raw)?;
        // SAFETY: `FcFontMatch` returns a new pattern owned here; `raw` is not used again.
        Some(unsafe { adopt(config, raw) })
    }

    /// Substitutes configuration and defaults, then returns the first `limit` sorted fonts, trimmed
    /// to those adding characters.
    ///
    /// Calls `FcFontSort` because `Pattern::sort_fonts` passes `UnicodeCoverage` as `FcBool`,
    /// inverting `Trim` and `NoTrim`.
    pub(super) fn sort(
        config: &Fontconfig,
        pattern: &mut Pattern<'_>,
        limit: usize,
    ) -> Vec<FontFile> {
        if LIB_RESULT.is_err() {
            return Vec::new();
        }
        if pattern.config_substitute().is_err() {
            return Vec::new();
        }
        pattern.default_substitute();
        let mut result = sys::FcResultNoMatch;
        // SAFETY: the library is loaded and `pattern` valid; null config means the current one,
        // no charset is collected and `result` is writable. The return value is null-checked.
        let set = unsafe {
            (LIB.FcFontSort)(
                ptr::null_mut(),
                pattern.as_mut_ptr(),
                1,
                ptr::null_mut(),
                &mut result,
            )
        };
        let Some(set) = NonNull::new(set) else {
            return Vec::new();
        };
        // SAFETY: the new set's `fonts` holds `nfont` valid patterns until it is destroyed below.
        let fonts = unsafe {
            let set = set.as_ref();
            let count = usize::try_from(set.nfont).unwrap_or(0);
            match set.fonts.is_null() {
                true => &[][..],
                false => std::slice::from_raw_parts(set.fonts, count),
            }
        };
        let files = (fonts.iter().take(limit))
            .filter_map(|&raw| {
                // SAFETY: `raw` is a valid pattern in the set; `from_pattern` adds a reference that
                // `Pattern` releases on drop, and the set keeps its own.
                let pattern = unsafe { Pattern::from_pattern(config, raw) };
                file(&pattern)
            })
            .collect();
        // SAFETY: `FcFontSort` created the set; destroyed once here, `fonts` unused afterwards.
        unsafe { (LIB.FcFontSetDestroy)(set.as_ptr()) };
        files
    }

    /// Hands a new pattern from C to [`Pattern`], which then holds exactly one reference.
    ///
    /// # Safety
    ///
    /// libfontconfig is loaded; `raw` is valid, the caller owns one reference and does not use
    /// `raw` afterwards.
    unsafe fn adopt(config: &Fontconfig, raw: NonNull<sys::FcPattern>) -> Pattern<'_> {
        // SAFETY: the caller guarantees `raw` is valid; `from_pattern` adds a reference.
        let pattern = unsafe { Pattern::from_pattern(config, raw.as_ptr()) };
        // SAFETY: `raw` is still valid; this releases the caller's reference, leaving `pattern`'s.
        unsafe { (LIB.FcPatternDestroy)(raw.as_ptr()) };
        pattern
    }

    /// Returns the font path, keeping non-UTF-8 bytes; `None` if the file is missing.
    pub(super) fn path(pattern: &Pattern<'_>) -> Option<PathBuf> {
        let path = string(pattern, FC_FILE, 0)?;
        let path = PathBuf::from(std::ffi::OsStr::from_bytes(path.to_bytes()));
        path.is_file().then_some(path)
    }

    pub(super) fn families(pattern: &Pattern<'_>) -> Vec<String> {
        let mut families = Vec::new();
        for index in 0.. {
            let Some(family) = string(pattern, FC_FAMILY, index) else {
                break;
            };
            families.push(family.to_string_lossy().into_owned());
        }
        families
    }

    /// Returns the pattern's font; only collection files keep the index.
    ///
    /// `FC_INDEX` gives the collection index in its low 16 bits (high bits: named instance).
    pub(super) fn file(pattern: &Pattern<'_>) -> Option<FontFile> {
        let path = path(pattern)?;
        let postscript = pattern
            .get_string(FC_POSTSCRIPT_NAME)
            .ok()
            .filter(|name| !name.is_empty())
            .map(str::to_owned);
        let collection = path
            .extension()
            .and_then(std::ffi::OsStr::to_str)
            .is_some_and(|ext| ext.eq_ignore_ascii_case("ttc") || ext.eq_ignore_ascii_case("otc"));
        let index = pattern.face_index().ok().and_then(|index| u32::try_from(index & 0xFFFF).ok());
        Some(FontFile {
            path,
            postscript,
            index: collection.then_some(index).flatten(),
        })
    }

    /// Requires `c` in `pattern`, sorts, and returns the first of `limit` results containing it.
    pub(super) fn sort_for_char(
        config: &Fontconfig,
        pattern: &mut Pattern<'_>,
        c: char,
        limit: usize,
    ) -> Option<FontFile> {
        if LIB_RESULT.is_err() {
            return None;
        }
        // SAFETY: the library is loaded; the new charset is null-checked, and the pattern keeps
        // its own reference when ours is released.
        unsafe {
            let wanted = NonNull::new((LIB.FcCharSetCreate)())?;
            (LIB.FcCharSetAddChar)(wanted.as_ptr(), u32::from(c));
            (LIB.FcPatternAddCharSet)(pattern.as_mut_ptr(), FC_CHARSET.as_ptr(), wanted.as_ptr());
            (LIB.FcCharSetDestroy)(wanted.as_ptr());
        }
        pattern.config_substitute().ok()?;
        pattern.default_substitute();
        let mut result = sys::FcResultNoMatch;
        // SAFETY: as in [`sort`].
        let set = unsafe {
            (LIB.FcFontSort)(
                ptr::null_mut(),
                pattern.as_mut_ptr(),
                1,
                ptr::null_mut(),
                &mut result,
            )
        };
        let set = NonNull::new(set)?;
        // SAFETY: as in [`sort`]: `fonts` holds `nfont` valid patterns until destroyed below.
        let fonts = unsafe {
            let set = set.as_ref();
            let count = usize::try_from(set.nfont).unwrap_or(0);
            match set.fonts.is_null() {
                true => &[][..],
                false => std::slice::from_raw_parts(set.fonts, count),
            }
        };
        let found = fonts.iter().take(limit).find_map(|&raw| {
            let mut charset: *mut sys::FcCharSet = ptr::null_mut();
            // SAFETY: `raw` is valid; `charset` is read only on `FcResultMatch`, when it points to
            // the pattern's charset, valid until the set is destroyed.
            let has = unsafe {
                (LIB.FcPatternGetCharSet)(raw, FC_CHARSET.as_ptr(), 0, &mut charset)
                    == sys::FcResultMatch
                    && !charset.is_null()
                    && (LIB.FcCharSetHasChar)(charset, u32::from(c)) != 0
            };
            if !has {
                return None;
            }
            // SAFETY: as in [`sort`]: the reference added here is released on drop.
            let pattern = unsafe { Pattern::from_pattern(config, raw) };
            file(&pattern)
        });
        // SAFETY: `FcFontSort` created the set; destroyed once here, `fonts` unused afterwards.
        unsafe { (LIB.FcFontSetDestroy)(set.as_ptr()) };
        found
    }

    fn string<'a>(pattern: &'a Pattern<'_>, name: &CStr, index: c_int) -> Option<&'a CStr> {
        if LIB_RESULT.is_err() {
            return None;
        }
        let mut value: *mut sys::FcChar8 = ptr::null_mut();
        // SAFETY: `pattern` is valid; `value` is read only on `FcResultMatch`, when it is a
        // NUL-terminated string owned by the pattern and outliving this borrow.
        let result = unsafe {
            (LIB.FcPatternGetString)(pattern.as_ptr() as *mut _, name.as_ptr(), index, &mut value)
        };
        if result != sys::FcResultMatch || value.is_null() {
            return None;
        }
        // SAFETY: as above; the string is NUL-terminated and freed with the pattern.
        Some(unsafe { CStr::from_ptr(value as *const c_char) })
    }
}

#[cfg(all(test, target_os = "linux"))]
pub(crate) mod test_fonts;

#[cfg(all(test, target_os = "linux"))]
mod tests;
