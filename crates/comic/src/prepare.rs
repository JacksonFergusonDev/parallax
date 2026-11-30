//! Device-sized comic output. Only a bounded batch of decoded pages is held at once.
mod epub;
mod raster;
mod tone;

use std::path::{Path, PathBuf};

use parallax_convert::Converter;
use serde::{Deserialize, Serialize};

use crate::Cbz;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Profile {
    pub width: u32,
    pub height: u32,
    pub colour: bool,
    /// Enable for profiles verified to display facing halves in landscape.
    pub landscape_spreads: bool,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Spreads {
    #[default]
    Split,
    KeepWhole,
    WholeThenHalves,
}

/// Page preparation choices. The colour-page fields default to the values
/// chosen on a Libra 2 and, like `dither`, are left out of the serialised
/// form while at those values, so update fingerprints of copies made before
/// they existed still match.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub spreads: Spreads,
    pub crop: bool,
    pub autocontrast: bool,
    pub upscale: bool,
    pub rtl: bool,
    /// Floyd–Steinberg error diffusion when reducing greys to 16 levels.
    /// Left out of the serialised form while off, so update fingerprints
    /// of copies made before it existed still match.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub dither: bool,
    /// Colour pages on a greyscale screen: how strongly colour differences
    /// become grey differences, as a percentage of the recommended strength.
    /// 0 is plain luma.
    #[serde(skip_serializing_if = "is_recommended_percent")]
    pub colour_separation: u8,
    /// Colour pages on a greyscale screen: stretch contrast between the
    /// 0.5% percentiles.
    #[serde(skip_serializing_if = "is_on")]
    pub colour_contrast: bool,
    /// Colour pages on a greyscale screen: how much mostly light pages have
    /// their mid-tones darkened, as a percentage of the recommended amount.
    #[serde(skip_serializing_if = "is_recommended_percent")]
    pub midtone_darkening: u8,
    /// Grey pages and the cover as JPEG rather than 4-bit PNG, for Kindles.
    /// Left out of the serialised form while off.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub jpeg: bool,
}

/// The recommended strength for percentage options.
pub const RECOMMENDED_PERCENT: u8 = 100;

impl Default for Options {
    fn default() -> Self {
        Self {
            spreads: Spreads::default(),
            crop: false,
            autocontrast: false,
            upscale: false,
            rtl: false,
            dither: false,
            colour_separation: RECOMMENDED_PERCENT,
            colour_contrast: true,
            midtone_darkening: RECOMMENDED_PERCENT,
            jpeg: false,
        }
    }
}

#[allow(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes a reference"
)]
fn is_recommended_percent(value: &u8) -> bool {
    *value == RECOMMENDED_PERCENT
}

#[allow(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes a reference"
)]
fn is_on(value: &bool) -> bool {
    *value
}

#[derive(Debug)]
pub struct Metadata<'a> {
    pub identifier: &'a str,
    pub title: &'a str,
    pub authors: &'a [String],
    pub credits: &'a [(String, String)],
    pub series: Option<&'a str>,
    pub series_index: Option<&'a str>,
    pub language: Option<&'a str>,
    pub description: Option<&'a str>,
    pub source: Option<&'a str>,
    /// EPUB's dcterms:modified timestamp, in UTC.
    pub modified: &'a str,
    pub custom_cover: Option<&'a [u8]>,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Archive(#[from] crate::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Zip(#[from] zip::result::ZipError),
    #[error(transparent)]
    Convert(#[from] parallax_convert::Error),
    #[error("could not prepare {page}: {message}")]
    Page { page: String, message: String },
    #[error("invalid comic screen size {0} × {1}")]
    Screen(u32, u32),
    #[error("none of the comic's pages could be read")]
    NoReadablePages,
}

pub struct Prepared {
    _work: tempfile::TempDir,
    path: PathBuf,
    pub pages: usize,
    /// Pages left out because they aren't readable images, by archive name.
    pub skipped: Vec<String>,
}

impl Prepared {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// Decoded pixels being processed at once, about 160 MB of RGB.
const MAX_PIXELS_IN_FLIGHT: u64 = 32_000_000;
/// Encoded input bytes being processed at once.
const MAX_BYTES_IN_FLIGHT: u64 = 64 * 1024 * 1024;

/// A page back from the pool, with its input for a possible cover.
struct Done {
    index: usize,
    name: String,
    data: Vec<u8>,
    pages: Result<Vec<raster::Raster>, String>,
    area: u64,
    size: u64,
}

/// A book cover no larger than `profile`'s screen, still in colour. PNG
/// stays PNG; anything else becomes JPEG. `Ok(None)` means the cover
/// already fits as it is.
pub fn fit_cover(bytes: &[u8], profile: Profile) -> Result<Option<Vec<u8>>, String> {
    if profile.width == 0 || profile.height == 0 {
        return Ok(None);
    }
    raster::fit_cover(bytes, profile)
}

/// Prepare a fixed-layout KEPUB in a private temporary folder. Dropping the
/// result removes the output. Progress starts at zero and counts input pages
/// in archive order.
pub fn prepare(
    source: &Path,
    metadata: &Metadata<'_>,
    profile: Profile,
    options: Options,
    converter: &dyn Converter,
    progress: impl FnMut(usize, usize),
) -> Result<Prepared, Error> {
    prepare_as(
        source,
        metadata,
        profile,
        options,
        "comic.kepub.epub",
        |epub, out| converter.convert_fixed_layout(epub, out),
        progress,
    )
}

/// Prepare a fixed-layout EPUB and pass it to `finish`, which writes the
/// final file (named `name`) from it, such as an AZW3 for a Kindle. Use
/// [`Options::jpeg`] for readers that need JPEG pages.
pub fn prepare_as(
    source: &Path,
    metadata: &Metadata<'_>,
    profile: Profile,
    options: Options,
    name: &str,
    finish: impl FnOnce(&Path, &Path) -> Result<(), parallax_convert::Error>,
    mut progress: impl FnMut(usize, usize),
) -> Result<Prepared, Error> {
    if profile.width == 0
        || profile.height == 0
        || u64::from(profile.width) * u64::from(profile.height) > crate::shape::MAX_PIXELS
    {
        return Err(Error::Screen(profile.width, profile.height));
    }
    let work = tempfile::tempdir()?;
    let epub_path = work.path().join("comic.epub");
    let path = work.path().join(name);
    let mut source = Cbz::open(source)?;
    let total = source.pages().len();
    progress(0, total);
    let cover = source.cover_index();
    let mut chapters = source.chapters().into_iter().peekable();
    let mut output_chapters = Vec::new();
    let mut output_pages = 0;
    let mut epub = epub::FixedLayout::new(&epub_path, options.jpeg)?;
    if let Some(bytes) = metadata.custom_cover {
        let fitted = fit_cover(bytes, profile).ok().flatten();
        epub.add_cover(fitted.as_deref().unwrap_or(bytes), "custom cover")?;
    }
    // A damaged cover page passes the cover to the next readable page.
    let mut cover_pending = metadata.custom_cover.is_none();
    let mut skipped = Vec::new();
    // Pages are read in order here and processed on the rayon pool as soon
    // as there is room, so no core waits for the slowest page of a batch.
    // Results are written back in order. Room is bounded by decoded pixels
    // and encoded input bytes in flight, and by how far reading may run
    // ahead of writing while one slow page holds up the rest.
    let ahead = 4 * rayon::current_num_threads().max(1);
    let (sender, results) = std::sync::mpsc::channel::<Done>();
    let mut done = std::collections::BTreeMap::new();
    let (mut pixels, mut bytes) = (0, 0);
    let (mut next_read, mut next_write) = (0, 0);
    while next_write < total {
        let room =
            |pixels: u64, bytes: u64| pixels < MAX_PIXELS_IN_FLIGHT && bytes < MAX_BYTES_IN_FLIGHT;
        if next_read < total && next_read < next_write + ahead && room(pixels, bytes) {
            let index = next_read;
            next_read += 1;
            let name = source.pages()[index].name.clone();
            // An unreadable header is a damaged page, which Check library
            // reports; leave it out rather than failing the whole comic.
            let Some((width, height)) = source.page_dimensions(index)? else {
                done.insert(index, (name, None));
                continue;
            };
            let area = u64::from(width) * u64::from(height);
            let data = source.read_page(index)?;
            let size = data.len() as u64;
            pixels += area;
            bytes += size;
            let sender = sender.clone();
            rayon::spawn(move || {
                let pages = raster::process(&data, profile, options);
                // The receiver is gone only if preparation already failed.
                let _ = sender.send(Done {
                    index,
                    name,
                    data,
                    pages,
                    area,
                    size,
                });
            });
        } else if !done.contains_key(&next_write) {
            let finished = results.recv().expect("a page task is still running");
            pixels -= finished.area;
            bytes -= finished.size;
            done.insert(
                finished.index,
                (finished.name, Some((finished.data, finished.pages))),
            );
        }
        while let Some((name, page)) = done.remove(&next_write) {
            let index = next_write;
            next_write += 1;
            let chapter = chapters.next_if(|chapter| chapter.page == index);
            if let Some((data, Ok(pages))) = page {
                if cover_pending && index >= cover {
                    let fitted = fit_cover(&data, profile).ok().flatten();
                    epub.add_cover(fitted.as_deref().unwrap_or(&data), &name)?;
                    cover_pending = false;
                }
                if let Some(chapter) = chapter {
                    output_chapters.push(crate::Chapter {
                        page: output_pages,
                        title: chapter.title,
                    });
                }
                output_pages += pages.len();
                for page in pages {
                    epub.add_page(&page)?;
                }
            } else {
                skipped.push(name);
            }
            progress(index + 1, total);
        }
    }
    if epub.is_empty() {
        return Err(Error::NoReadablePages);
    }
    let pages = epub.finish(metadata, &output_chapters, profile, options)?;
    finish(&epub_path, &path)?;
    Ok(Prepared {
        _work: work,
        path,
        pages,
        skipped,
    })
}

/// KCC's KOBO_TOUCH_DRIVER_REGEX (comic2ebook.py, v13.0.0, ISC). Kobo
/// applies the restriction to each component below the device's mount point.
pub fn safe_kobo_component(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if r#"/\?%*:;|"'><$!"#.contains(c) || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let mut out = cleaned
        .trim_end_matches(|c: char| c == '.' || c.is_whitespace())
        .to_owned();
    if is_windows_reserved_name(&out) {
        match out.find('.') {
            Some(dot) => out.insert(dot, '_'),
            None => out.push('_'),
        }
    }
    out
}

fn is_windows_reserved_name(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end_matches([' ', '.']);
    match stem.len() {
        3 => {
            stem.eq_ignore_ascii_case("CON")
                || stem.eq_ignore_ascii_case("PRN")
                || stem.eq_ignore_ascii_case("AUX")
                || stem.eq_ignore_ascii_case("NUL")
        }
        4 => {
            let bytes = stem.as_bytes();
            let prefix = &bytes[..3];
            let digit = bytes[3];
            (prefix.eq_ignore_ascii_case(b"COM") || prefix.eq_ignore_ascii_case(b"LPT"))
                && (b'1'..=b'9').contains(&digit)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_kobo_component_guards_reserved_names_and_trailing_dots() {
        assert_eq!(safe_kobo_component("S! <V>/ $3"), "S_ _V__ _3");
        assert_eq!(safe_kobo_component("Volume 1. "), "Volume 1");
        assert_eq!(safe_kobo_component("CON"), "CON_");
        assert_eq!(safe_kobo_component("nul.cbz"), "nul_.cbz");
        assert_eq!(safe_kobo_component("COM4   "), "COM4_");
        assert_eq!(safe_kobo_component("LPT2.v1"), "LPT2_.v1");
        assert!(!is_windows_reserved_name(&safe_kobo_component("PRN")));
    }
}
