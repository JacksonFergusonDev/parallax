//! How the library's settings and a device's screen shape prepared comics, on
//! any device. The screen also sizes EPUB covers. Each device's own output is
//! in `kobo::comics` and `kindle::comics`.

use image::ImageFormat;
use parallax_comic::prepare::{Metadata, Options, Prepared, Profile, Spreads, fit_cover};
use parallax_device::{Screen, ScreenSource};
use parallax_epub::Cover;
use parallax_library::{Book, Direction, Library};

pub const COMIC_SPREADS: &str = "comic_spreads";
pub const COMIC_CROP: &str = "comic_crop";
pub const COMIC_AUTOCONTRAST: &str = "comic_autocontrast";
pub const COMIC_UPSCALE: &str = "comic_upscale";
/// Dithering of greyscale pages; on unless set to "off".
pub const COMIC_DITHER: &str = "comic_dither";
/// Colour pages on greyscale screens: colour separation strength, a
/// percentage of the recommended strength, which is the default.
pub const COMIC_COLOUR_SEPARATION: &str = "comic_colour_separation";
/// Colour pages on greyscale screens: contrast stretch; on unless "off".
pub const COMIC_COLOUR_CONTRAST: &str = "comic_colour_contrast";
/// Colour pages on greyscale screens: mid-tone darkening on mostly light
/// pages, a percentage of the recommended amount, which is the default.
pub const COMIC_MIDTONE_DARKENING: &str = "comic_midtone_darkening";
/// The percentages strength settings may hold; no value is 100.
pub const COMIC_STRENGTHS: [&str; 6] = ["0", "50", "75", "125", "150", "200"];
/// Every comic page setting, for resetting them to recommended together.
pub const COMIC_PAGE_SETTINGS: [&str; 8] = [
    COMIC_SPREADS,
    COMIC_CROP,
    COMIC_AUTOCONTRAST,
    COMIC_UPSCALE,
    COMIC_DITHER,
    COMIC_COLOUR_SEPARATION,
    COMIC_COLOUR_CONTRAST,
    COMIC_MIDTONE_DARKENING,
];

pub(crate) struct ComicTarget {
    pub profile: Profile,
    /// Without the book's reading direction; see [`ComicTarget::options`].
    pub options: Options,
    pub source: ScreenSource,
}

impl ComicTarget {
    pub fn for_screen(library: &Library, screen: Screen) -> parallax_library::Result<Self> {
        let Screen {
            width,
            height,
            colour,
            source,
        } = screen;
        let on = |key| library.setting(key).map(|s| s.as_deref() == Some("on"));
        let not_off = |key| library.setting(key).map(|s| s.as_deref() != Some("off"));
        // A strength percentage; anything unset or unexpected is recommended.
        let percent = |key| {
            library.setting(key).map(|s| {
                s.and_then(|v| v.parse::<u8>().ok())
                    .filter(|&v| v <= 200)
                    .unwrap_or(parallax_comic::prepare::RECOMMENDED_PERCENT)
            })
        };
        Ok(Self {
            profile: Profile {
                width,
                height,
                colour,
                // The portrait output is the device-tested baseline. Enable
                // landscape for individual models when verified on hardware.
                landscape_spreads: false,
            },
            options: Options {
                spreads: match library.setting(COMIC_SPREADS)?.as_deref() {
                    Some("keep_whole") => Spreads::KeepWhole,
                    Some("whole_then_halves") => Spreads::WholeThenHalves,
                    _ => Spreads::Split,
                },
                crop: on(COMIC_CROP)?,
                autocontrast: on(COMIC_AUTOCONTRAST)?,
                upscale: on(COMIC_UPSCALE)?,
                rtl: false,
                // Chosen on a Libra 2: very subtly better, for about 4% more space.
                dither: not_off(COMIC_DITHER)?,
                colour_separation: percent(COMIC_COLOUR_SEPARATION)?,
                colour_contrast: not_off(COMIC_COLOUR_CONTRAST)?,
                midtone_darkening: percent(COMIC_MIDTONE_DARKENING)?,
                jpeg: false,
            },
            source,
        })
    }

    pub fn options(&self, book: &Book) -> Options {
        Options {
            rtl: book.direction == Direction::Rtl,
            ..self.options
        }
    }

    /// The comic's details as preparation writes them into the book.
    pub fn with_metadata(
        library: &Library,
        book: &Book,
        run: impl FnOnce(&Metadata<'_>) -> Result<Prepared, parallax_comic::prepare::Error>,
    ) -> Result<Prepared, String> {
        let identifier = format!("urn:parallax:comic:{}", book.id);
        let modified = chrono::DateTime::parse_from_rfc3339(&book.modified_at)
            .map_or_else(|_| chrono::Utc::now(), |time| time.to_utc())
            .to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        let credits: Vec<_> = book
            .contributors
            .iter()
            .flatten()
            .map(|credit| (credit.name.clone(), credit.role.clone()))
            .collect();
        let custom_cover = if book.custom_cover {
            library.cover_source(book.id).map_err(|e| e.to_string())?
        } else {
            None
        };
        let metadata = Metadata {
            identifier: &identifier,
            title: &book.title,
            authors: &book.authors,
            credits: &credits,
            series: book.series.as_deref(),
            series_index: book.series_index.as_deref(),
            language: book.language.as_deref(),
            description: book.description.as_deref(),
            source: book.identifiers.iter().find_map(|identifier| {
                let catalog = match identifier.scheme.as_deref()? {
                    "mangainfo-url" => parallax_metadata::comics::Catalog::Mangainfo,
                    "metron-url" => parallax_metadata::comics::Catalog::Metron,
                    _ => return None,
                };
                catalog
                    .allows_url(&identifier.value)
                    .then_some(identifier.value.as_str())
            }),
            modified: &modified,
            custom_cover: custom_cover.as_deref(),
        };
        run(&metadata).map_err(|e| e.to_string())
    }

    /// A book's cover sized for this screen, keeping its media
    /// type so it replaces the original in place. `None` keeps the cover as
    /// it is: it already suits the screen, or it isn't a readable JPEG or PNG.
    pub fn fit_cover(&self, cover: &Cover) -> Option<Cover> {
        let declared = match cover.media_type.as_str() {
            "image/jpeg" => ImageFormat::Jpeg,
            "image/png" => ImageFormat::Png,
            _ => return None,
        };
        // fit_cover keeps PNG as PNG and writes JPEG otherwise, so the
        // bytes must be what the manifest says for the type to carry over.
        if image::guess_format(&cover.data).ok()? != declared {
            return None;
        }
        let data = fit_cover(&cover.data, self.profile).ok()??;
        Some(Cover {
            data,
            media_type: cover.media_type.clone(),
        })
    }

    pub fn estimate(&self, book: &Book) -> u64 {
        let pages = book.pages.unwrap_or_default();
        // The spike's compressed greyscale pages averaged ~1/4 byte per
        // screen pixel. Colour and whole-plus-halves raise the estimate.
        let area = u64::from(self.profile.width) * u64::from(self.profile.height);
        let per_page = area / if self.profile.colour { 2 } else { 4 } + 1_024;
        let pages = pages.saturating_add(1); // cover
        let pages = match self.options.spreads {
            Spreads::KeepWhole => pages,
            Spreads::Split => pages.saturating_add(pages / 8),
            Spreads::WholeThenHalves => pages.saturating_add(pages / 4),
        };
        pages.saturating_mul(per_page)
    }
}
