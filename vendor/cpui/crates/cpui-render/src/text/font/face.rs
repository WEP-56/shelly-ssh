//! Opened fonts: selecting a font in a file, setting its weight, and sharing file contents.
//!
//! A weight shift moves along the `wght` axis, else switches to a sibling file of the family
//! (see [`weight::sibling`]) or, for system-outlined fonts, a named instance (see
//! [`weight::system_instance`]); what the font cannot reach is made up by widening strokes.

use std::fs::{File, Metadata};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::SystemTime;

use swash::{CacheKey, FontRef, StringId};

use super::weight;
use crate::text::font_path::FontFile;
use crate::text::system_outline::SystemOutlines;

pub(crate) struct Face {
    /// File contents, shared by faces of the same file.
    data: Arc<FontData>,
    /// Byte offset of the font in the file.
    offset: u32,
    /// swash cache key.
    key: CacheKey,
    /// Normalized variation coordinates: those of a named instance, else `wght` pinned to 400
    /// plus the requested shift (some fonts default lower). Empty for static fonts, for system
    /// outlines that are not a named instance, and for faces opened without a pinned weight.
    pub(crate) coords: Vec<i16>,
    /// Set when glyphs live only in the `hvgl` table; `None` means swash reads them.
    pub(crate) system: Option<SystemOutlines>,
    /// Stroke widening relative to the font size, making up weight the font cannot reach.
    pub(crate) embolden: f32,
    /// Weight units the font itself provides beyond its own weight (axis, sibling or named
    /// instance), without widening; negative when lighter.
    pub(crate) gained: f32,
}

impl Face {
    pub(crate) fn font(&self) -> FontRef<'_> {
        FontRef {
            data: &self.data,
            offset: self.offset,
            key: self.key,
        }
    }

    /// Opens the font that `file` names (by PostScript name or index in a collection), with the
    /// weight of [`Self::coords`].
    ///
    /// Returns `None` if it cannot be opened, mapped or parsed, or has no drawable glyphs.
    pub(crate) fn open(file: &FontFile) -> Option<Face> {
        Self::open_at(file, 0)
    }

    /// Like [`Self::open`], `shift` weight units heavier (lighter when negative).
    ///
    /// Strokes are only widened, so lightening stops where the font does.
    pub(crate) fn open_at(file: &FontFile, shift: i16) -> Option<Face> {
        let data = load(&file.path)?;
        let selected = select(&data, file.postscript.as_deref(), file.index)?;
        let font = selected.font;
        let (offset, key) = (font.offset, font.key);
        let wanted = f32::from(shift);
        // Without a weight axis: a sibling of the family nearer the weight.
        if wanted != 0.0
            && !selected.system
            && weight_range(&font).is_none()
            && let Some((sibling, reached)) = weight::sibling(file, &font, wanted)
            && let Some(mut face) = Self::open_at(&sibling, 0)
        {
            face.embolden = embolden(wanted, reached);
            face.gained = reached;
            return Some(face);
        }
        let name = file.postscript.clone().or_else(|| postscript_name(&font));
        // System outlines cannot follow the axis: a named instance of the family nearer the weight.
        if wanted != 0.0
            && selected.system
            && let Some(name) = &name
        {
            let own = selected.instance.as_ref().map_or(REGULAR, |i| i.weight(&font));
            if let Some(found) = weight::system_instance(&data, name, own, wanted) {
                let system = SystemOutlines::new(&file.path, &found.postscript, &found.font)?;
                let (offset, key) = (found.font.offset, found.font.key);
                return Some(Face {
                    data: data.clone(),
                    offset,
                    key,
                    coords: found.coords,
                    system: Some(system),
                    embolden: embolden(wanted, found.gained),
                    gained: found.gained,
                });
            }
        }
        // System outlines come from the requested (or default) CoreText instance, whose advances
        // must match: the weight is neither pinned nor shifted.
        let axis = weight_range(&font).filter(|_| !selected.system);
        let (coords, reached) = match (selected.instance, axis) {
            (Some(instance), Some(axis)) if wanted != 0.0 => {
                let (coords, weight) = instance.shifted(&font, wanted, axis);
                (coords, weight - instance.weight(&font))
            }
            (Some(instance), _) => (instance.coords, 0.0),
            (None, Some((min, max))) => {
                let weight = (REGULAR + wanted).clamp(min, max);
                let coords = font.variations().normalized_coords([("wght", weight)]);
                // The nearest value is the base if the axis excludes 400.
                (coords.collect(), weight - REGULAR.clamp(min, max))
            }
            (None, _) => (Vec::new(), 0.0),
        };
        let system = match selected.system {
            true => Some(SystemOutlines::new(&file.path, &name?, &font)?),
            false => None,
        };

        Some(Face {
            data,
            offset,
            key,
            coords,
            system,
            embolden: embolden(wanted, reached),
            gained: reached,
        })
    }
}

pub(super) fn weight_range(font: &FontRef) -> Option<(f32, f32)> {
    let axis = font.variations().find(|v| v.tag() == WGHT)?;
    Some((axis.min_value(), axis.max_value()))
}

/// Returns the widening that makes up the part of `wanted` the font did not reach.
fn embolden(wanted: f32, reached: f32) -> f32 {
    (wanted - reached).max(0.0) / BOLD_STEP * crate::text::BOLD_RATIO
}

pub(super) const WGHT: swash::Tag = swash::tag_from_bytes(b"wght");

const ITAL: swash::Tag = swash::tag_from_bytes(b"ital");

const SLNT: swash::Tag = swash::tag_from_bytes(b"slnt");

pub(super) const REGULAR: f32 = 400.0;

/// The weight difference [`BOLD_RATIO`](crate::text::BOLD_RATIO) stands for: regular 400 to
/// bold 700. Bold text is this much heavier than the text's weight.
pub(super) const BOLD_STEP: f32 = 300.0;

/// A named instance of a variable font.
pub(crate) struct Instance {
    coords: Vec<i16>,
    /// Values per axis, in the font's axis order.
    values: Vec<f32>,
}

impl Instance {
    /// Returns the instance's weight; 400 without a `wght` axis.
    fn weight(&self, font: &FontRef) -> f32 {
        let axis = font.variations().position(|v| v.tag() == WGHT);
        axis.and_then(|at| self.values.get(at).copied()).unwrap_or(REGULAR)
    }

    /// Returns the coordinates and weight with the weight moved by `shift` within `range`, other
    /// axes unchanged.
    fn shifted(&self, font: &FontRef, shift: f32, range: (f32, f32)) -> (Vec<i16>, f32) {
        let weight = (self.weight(font) + shift).clamp(range.0, range.1);
        let settings = font.variations().zip(&self.values).map(|(axis, &value)| {
            let value = if axis.tag() == WGHT { weight } else { value };
            (axis.tag(), value)
        });
        let coords = font.variations().normalized_coords(settings).collect();
        (coords, weight)
    }
}

/// Glyph tables swash can draw. Fonts with only other formats shape fine but render blank.
pub(super) const GLYPH_TABLES: [&[u8; 4]; 5] = [b"glyf", b"CFF ", b"CFF2", b"sbix", b"CBDT"];

/// Apple's undocumented glyph table. System `PingFang` has only this since macOS 15, so the system
/// provides the outlines.
const SYSTEM_GLYPH_TABLE: &[u8; 4] = b"hvgl";

pub(crate) struct Selected<'a> {
    /// The chosen font.
    pub font: FontRef<'a>,
    /// The named instance when the requested PostScript name is one; otherwise `None`.
    pub instance: Option<Instance>,
    /// The glyphs live only in `SYSTEM_GLYPH_TABLE` (the `hvgl` table), so the system must provide
    /// the outlines.
    pub system: bool,
}

/// Returns whether the font `file` names has `c`, and whether its marks and joins can be placed
/// here; `None` if it cannot be opened.
///
/// Some system fonts shape through `morx` alone, which only their own system reads in full:
/// marks then stay on the dotted circles their glyphs are drawn with.
pub(crate) fn offers(file: &FontFile, c: char) -> Option<(bool, bool)> {
    let data = load(&file.path)?;
    let font = select(&data, file.postscript.as_deref(), file.index)?.font;
    let table = |tag: &[u8; 4]| font.table(swash::tag_from_bytes(tag)).is_some();
    let shaped_here = table(b"GSUB") || !table(b"morx");
    Some((font.charmap().map(c) != 0, shaped_here))
}

/// Returns the font in `data` with the PostScript name `postscript`, matching named instances of
/// variable fonts too, else the one at collection `index`.
///
/// Takes the first font when neither finds one. Returns `None` if the data cannot be parsed or
/// the font has no drawable glyphs.
pub(crate) fn select<'a>(
    data: &'a [u8],
    postscript: Option<&str>,
    index: Option<u32>,
) -> Option<Selected<'a>> {
    let first = FontRef::from_index(data, 0)?;
    let (font, instance) = postscript
        .and_then(|postscript| find(data, postscript))
        .or_else(|| {
            let index = index?;
            FontRef::from_index(data, index as usize).map(|font| (font, None))
        })
        .unwrap_or((first, None));
    let has = |tag: &[u8; 4]| font.table(swash::tag_from_bytes(tag)).is_some();
    let system = if GLYPH_TABLES.iter().any(|tag| has(tag)) {
        false
    } else if cfg!(target_vendor = "apple") && has(SYSTEM_GLYPH_TABLE) {
        true
    } else {
        return None;
    };
    Some(Selected {
        font,
        instance,
        system,
    })
}

/// Finds a font by PostScript name, with the named instance it names, if any.
fn find<'a>(data: &'a [u8], postscript: &str) -> Option<(FontRef<'a>, Option<Instance>)> {
    let count = swash::FontDataRef::new(data).map_or(1, |d| d.len());
    let fonts = || (0..count).filter_map(|i| FontRef::from_index(data, i));
    let named = |name: Option<swash::LocalizedString>| {
        name.is_some_and(|name| name.chars().eq(postscript.chars()))
    };
    if let Some(font) =
        fonts().find(|font| named(font.localized_strings().find_by_id(StringId::PostScript, None)))
    {
        return Some((font, None));
    }
    fonts().find_map(|font| {
        let instance = font.instances().find(|instance| {
            instance_postscript(&font, instance.index()).is_some_and(|name| name == postscript)
        })?;
        let instance = Instance {
            coords: instance.normalized_coords().collect(),
            values: instance.values().collect(),
        };
        Some((font, Some(instance)))
    })
}

/// Returns the PostScript name of named instance `index`.
///
/// Reads `fvar` directly: swash 0.2 omits the record offset when reading this name ID and gets
/// header data.
pub(super) fn instance_postscript(font: &FontRef, index: usize) -> Option<String> {
    let fvar = font.table(swash::tag_from_bytes(b"fvar"))?;
    let read = |at: usize| {
        let bytes = fvar.get(at..at + 2)?;
        Some(u16::from_be_bytes([bytes[0], bytes[1]]))
    };
    let axes = usize::from(read(4)?);
    let axis_count = usize::from(read(8)?);
    let axis_size = usize::from(read(10)?);
    let size = usize::from(read(14)?);
    // Record: subfamily name ID, flags, one coordinate per axis, optional PostScript name ID.
    if size < 6 + 4 * axis_count {
        return None;
    }
    let record = axes + axis_count * axis_size + index * size;
    let id = read(record + 4 + 4 * axis_count)?;
    let name = font.localized_strings().find_by_id(StringId::Other(id), None)?;
    Some(name.chars().collect())
}

pub(crate) fn postscript_name(font: &FontRef) -> Option<String> {
    let name = font.localized_strings().find_by_id(StringId::PostScript, None)?;
    Some(name.chars().collect())
}

/// Returns whether the font `file` names is bold and italic; `None` if it cannot be opened.
///
/// Uses the OS/2 attributes, or for a named instance its `wght`, `ital` and `slnt` values: bold
/// from 600, italic when nonzero.
pub(crate) fn actual_style(file: &FontFile) -> Option<(bool, bool)> {
    let data = load(&file.path)?;
    let selected = select(&data, file.postscript.as_deref(), file.index)?;
    let (_, weight, style) = selected.font.attributes().parts();
    let mut bold = weight.0 >= 600;
    let mut italic = style != swash::Style::Normal;
    if let Some(instance) = &selected.instance {
        for (axis, &value) in selected.font.variations().zip(&instance.values) {
            match axis.tag() {
                WGHT => bold = value >= 600.0,
                ITAL | SLNT => italic = value != 0.0,
                _ => {}
            }
        }
    }
    Some((bold, italic))
}

pub(crate) enum FontData {
    Mapped(memmap2::Mmap),
    /// Unused on Windows, where others cannot modify mapped files.
    #[cfg_attr(not(unix), allow(dead_code))]
    Owned(Vec<u8>),
    /// From [`FontSpec::Bytes`](crate::FontSpec::Bytes).
    BuiltIn(&'static [u8]),
}

impl std::ops::Deref for FontData {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        match self {
            FontData::Mapped(map) => map,
            FontData::Owned(bytes) => bytes,
            FontData::BuiltIn(bytes) => bytes,
        }
    }
}

/// Identity of a font file's contents.
#[derive(PartialEq)]
pub(super) struct Source {
    pub(super) path: PathBuf,
    len: u64,
    modified: Option<SystemTime>,
}

/// Font file contents in use, shared across weights, sizes and windows. Weak; dead entries go on
/// the next load.
pub(super) static LOADED: Mutex<Vec<(Source, Weak<FontData>)>> = Mutex::new(Vec::new());

/// Returns the contents of the font file `path`, or `None` if unreadable.
///
/// An unchanged file already in use yields the same copy. Touching a truncated mapping raises
/// SIGBUS, so Unix maps only files the current user cannot modify (see [`is_modifiable`]) and
/// reads the rest into memory.
pub(crate) fn load(path: &Path) -> Option<Arc<FontData>> {
    if let Some((_, data)) = built_ins().iter().find(|(known, _)| known == path) {
        return Some(Arc::clone(data));
    }
    let file = File::open(path).ok()?;
    let metadata = file.metadata().ok()?;
    let source = Source {
        path: path.to_owned(),
        len: metadata.len(),
        modified: metadata.modified().ok(),
    };
    let lock = || LOADED.lock().unwrap_or_else(PoisonError::into_inner);
    let in_use = |loaded: &[(Source, Weak<FontData>)]| {
        let (_, data) = loaded.iter().find(|(known, _)| *known == source)?;
        data.upgrade()
    };
    if let Some(data) = in_use(&lock()) {
        return Some(data);
    }
    // Read without holding the lock.
    let data = Arc::new(read(&file, &metadata)?);
    let mut loaded = lock();
    loaded.retain(|(_, data)| data.strong_count() > 0);
    // Another thread may have registered the same file.
    if let Some(data) = in_use(&loaded) {
        return Some(data);
    }
    loaded.push((source, Arc::downgrade(&data)));
    Some(data)
}

/// Fonts given as bytes, under the made-up paths that stand for them in a [`FontFile`].
static BUILT_IN: Mutex<Vec<(PathBuf, Arc<FontData>)>> = Mutex::new(Vec::new());

/// Returns the fonts given as bytes so far.
pub(super) fn built_ins() -> Vec<(PathBuf, Arc<FontData>)> {
    BUILT_IN.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// Registers `bytes` and returns the [`FontFile`] that [`load`] maps back to them.
pub(crate) fn built_in(bytes: &'static [u8]) -> FontFile {
    // No file can have this path, and equal slices share it.
    let path = PathBuf::from(format!("\0built-in/{:p}/{}", bytes.as_ptr(), bytes.len()));
    let mut fonts = BUILT_IN.lock().unwrap_or_else(PoisonError::into_inner);
    if !fonts.iter().any(|(known, _)| *known == path) {
        fonts.push((path.clone(), Arc::new(FontData::BuiltIn(bytes))));
    }
    FontFile::first(path)
}

fn read(file: &File, metadata: &Metadata) -> Option<FontData> {
    #[cfg(unix)]
    if modifiable(metadata) {
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut &*file, &mut bytes).ok()?;
        return Some(FontData::Owned(bytes));
    }
    #[cfg(not(unix))]
    let _ = metadata;
    map(file).map(FontData::Mapped)
}

/// Group and other write bits (`S_IWGRP | S_IWOTH`).
#[cfg(unix)]
const WRITABLE_BY_OTHERS: u32 = 0o022;

#[cfg(unix)]
// `unsafe_code` is allowed only for `libc::geteuid`.
#[allow(unsafe_code)]
fn modifiable(metadata: &Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    // SAFETY: `geteuid` takes no arguments, accesses no memory and always succeeds.
    let user = unsafe { libc::geteuid() };
    is_modifiable(metadata.uid(), metadata.mode(), user)
}

/// Returns whether a file may be modified while in use.
///
/// True if the current user owns it, or group or others can write. Files of root or another
/// account count as stable: only an administrator or that account (such as the one that downloads
/// system fonts) can change them. When running as root, non-root files count as modifiable.
#[cfg(unix)]
pub(super) fn is_modifiable(owner: u32, mode: u32, user: u32) -> bool {
    let by_owner = owner != 0 && (owner == user || user == 0);
    by_owner || mode & WRITABLE_BY_OTHERS != 0
}

#[allow(unsafe_code)]
fn map(file: &File) -> Option<memmap2::Mmap> {
    // SAFETY: `file` is a valid handle held by the caller and the mapping is read-only. The
    // contents must not change while mapped: Unix maps only files the current user cannot modify
    // (see `load`), and Windows forbids modifying a mapped file. An administrator or system
    // account truncating it still causes SIGBUS, a limit inherent to memory mapping.
    unsafe { memmap2::Mmap::map(file) }.ok()
}

#[cfg(test)]
mod tests;
