//! How the library's settings and a device's screen shape prepared comics, on
//! any device. The screen also sizes EPUB covers. Each device's own output is
//! in `kobo::comics` and `kindle::comics`.

use image::ImageFormat;
use parallax_comic::prepare::{Metadata, Options, Prepared, Profile, Spreads, fit_cover};
use parallax_device::{Screen, ScreenSource};
use parallax_epub::Cover;
use parallax_library::{Book, BookSource, Direction, Library};

use crate::settings::{
    COMIC_AUTOCONTRAST, COMIC_COLOUR_CONTRAST, COMIC_COLOUR_SEPARATION, COMIC_CROP, COMIC_DITHER,
    COMIC_MIDTONE_DARKENING, COMIC_SPREADS, COMIC_UPSCALE, ComicSpreads, Number,
};
use crate::transfer::SendError;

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
        // A strength percentage; anything unset or unexpected is recommended.
        let percent = |strength: Number<u8>| {
            strength.try_get(library).map(|v| {
                v.filter(|&v| v <= 200)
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
                spreads: match COMIC_SPREADS.try_get(library)? {
                    Some(ComicSpreads::KeepWhole) => Spreads::KeepWhole,
                    Some(ComicSpreads::WholeThenHalves) => Spreads::WholeThenHalves,
                    None => Spreads::Split,
                },
                crop: COMIC_CROP.try_is_on(library)?,
                autocontrast: COMIC_AUTOCONTRAST.try_is_on(library)?,
                upscale: COMIC_UPSCALE.try_is_on(library)?,
                rtl: false,
                // Chosen on a Libra 2: very subtly better, for about 4% more space.
                dither: COMIC_DITHER.try_is_on(library)?,
                colour_separation: percent(COMIC_COLOUR_SEPARATION)?,
                colour_contrast: COMIC_COLOUR_CONTRAST.try_is_on(library)?,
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
        source: &BookSource,
        run: impl FnOnce(&Metadata<'_>) -> Result<Prepared, parallax_comic::prepare::Error>,
    ) -> Result<Prepared, SendError> {
        let book = &source.book;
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
            source.cover()?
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
        Ok(run(&metadata)?)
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

#[cfg(test)]
mod tests {
    use parallax_comic::prepare::RECOMMENDED_PERCENT;

    use super::*;

    fn options(library: &Library) -> Options {
        let screen = Screen {
            width: 1264,
            height: 1680,
            colour: true,
            source: ScreenSource::Model,
        };
        ComicTarget::for_screen(library, screen).unwrap().options
    }

    /// By name and as saved, including what this version wouldn't save.
    #[test]
    fn odd_comic_settings_are_the_default() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        let keys = [
            "comic_spreads",
            "comic_crop",
            "comic_autocontrast",
            "comic_upscale",
            "comic_dither",
            "comic_colour_separation",
            "comic_colour_contrast",
            "comic_midtone_darkening",
        ];
        let odd = [
            None,
            Some(""),
            Some("later"),
            Some("ON"),
            Some("201"),
            Some("-1"),
            Some("split"),
        ];
        for value in odd {
            for key in keys {
                library.set_setting(key, value).unwrap();
            }
            let o = options(&library);
            assert_eq!(o.spreads, Spreads::Split, "{value:?}");
            assert_eq!(
                (o.crop, o.autocontrast, o.upscale),
                (false, false, false),
                "{value:?}"
            );
            assert_eq!((o.dither, o.colour_contrast), (true, true), "{value:?}");
            assert_eq!(
                (o.colour_separation, o.midtone_darkening),
                (RECOMMENDED_PERCENT, RECOMMENDED_PERCENT),
                "{value:?}"
            );
        }
        // Any percentage up to 200 is used, though only some can be chosen.
        library
            .set_setting("comic_colour_separation", Some("33"))
            .unwrap();
        library
            .set_setting("comic_midtone_darkening", Some("100"))
            .unwrap();
        library
            .set_setting("comic_spreads", Some("keep_whole"))
            .unwrap();
        let o = options(&library);
        assert_eq!((o.colour_separation, o.midtone_darkening), (33, 100));
        assert_eq!(o.spreads, Spreads::KeepWhole);
    }
}
