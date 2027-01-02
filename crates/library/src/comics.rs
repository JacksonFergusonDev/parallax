//! Comics in the library: CBZ files stored byte for byte, with metadata from
//! their ComicInfo.xml or, failing that, their file name.

use std::fs;
use std::path::Path;

use parallax_comic::{
    Cbz, ComicInfo, Manga, NameInfo, Role, copy_with_comic_info, parse_file_name,
};
use parallax_epub::{Contributor, Identifier};
use parallax_types::{BookId, Catalog, MarcRole, text_enum};
use rusqlite::params;

use crate::format::{Direction, Format, Kind};
use crate::time::{edit_stamp, write_transaction};
use crate::{Book, Error, Library, Result, normalize_authors};

/// The setting that says what comics without ComicInfo's `Manga` field are,
/// a [`ComicsKind`]. Anything else means manga, read right to left.
pub const COMICS_KIND: &str = "comics_kind";

/// What [`COMICS_KIND`] can hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComicsKind {
    /// Western comics, read left to right.
    Comic,
}

text_enum!(ComicsKind { Comic = "comic" });

/// What a comic's files say about it.
#[derive(Debug, Default)]
pub(crate) struct ComicMeta {
    pub title: String,
    pub authors: Vec<String>,
    pub contributors: Vec<Contributor>,
    pub series: Option<String>,
    pub series_index: Option<String>,
    pub tags: Vec<String>,
    pub language: Option<String>,
    pub publisher: Option<String>,
    pub published: Option<String>,
    pub description: Option<String>,
    pub identifiers: Vec<Identifier>,
    pub manga: Option<Manga>,
}

/// ComicInfo first, the file name for whatever it lacks.
pub(crate) fn comic_meta(info: Option<&ComicInfo>, file_name: &str) -> ComicMeta {
    let name = parse_file_name(file_name);
    let empty = ComicInfo::new();
    let info = info.unwrap_or(&empty);

    let series = info
        .series()
        .map(str::to_owned)
        .or_else(|| (!name.series.is_empty()).then(|| name.series.clone()));
    let series_index = info
        .volume()
        .or(info.number())
        .map(str::to_owned)
        .or_else(|| name_index(&name));
    let title = info
        .title()
        .map(str::to_owned)
        .or_else(|| name.title.clone())
        .or_else(|| {
            let series = series.as_deref()?;
            Some(
                match (info.volume().or(name.volume.as_deref()), &series_index) {
                    (Some(v), _) => format!("{series} Vol. {v}"),
                    (None, Some(n)) => format!("{series} #{n}"),
                    (None, None) => series.to_owned(),
                },
            )
        })
        .unwrap_or_else(|| file_name.to_owned());

    // Writers are the authors; for a manga with no writer listed, the artist.
    let credits = info.credits();
    let names = |role: Role| -> Vec<String> {
        credits
            .iter()
            .filter(|c| c.role == role)
            .map(|c| c.name.clone())
            .collect()
    };
    let mut authors = names(Role::Writer);
    if authors.is_empty() {
        authors = names(Role::Penciller);
    }
    let authors = normalize_authors(&authors);
    let contributors = credits
        .iter()
        .filter(|c| !authors.contains(&c.name))
        .filter_map(|c| {
            Some(Contributor {
                name: c.name.clone(),
                role: marc_role(c.role)?.into(),
            })
        })
        .fold(Vec::<Contributor>::new(), |mut all, c| {
            if !all.iter().any(|a| a.name == c.name && a.role == c.role) {
                all.push(c);
            }
            all
        });

    let split = |field: &str| -> Vec<String> {
        info.get(field)
            .into_iter()
            .flat_map(|v| v.split(','))
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_owned)
            .collect()
    };
    let mut tags = split("Genre");
    for tag in split("Tags") {
        if !tags.contains(&tag) {
            tags.push(tag);
        }
    }
    let published = info
        .year()
        .map(
            |y| match info.get("Month").and_then(|m| m.parse::<u8>().ok()) {
                Some(m @ 1..=12) => format!("{y}-{m:02}"),
                _ => y.to_string(),
            },
        )
        .or_else(|| name.year.map(|y| y.to_string()));
    let identifiers = info
        .get("GTIN")
        .map(|g| Identifier {
            scheme: Some("isbn".into()),
            value: g.to_owned(),
        })
        .into_iter()
        .collect();
    ComicMeta {
        title,
        authors,
        contributors,
        series,
        series_index,
        tags,
        language: info.language().map(str::to_owned),
        publisher: info.publisher().map(str::to_owned),
        published,
        description: info.summary().map(str::to_owned),
        identifiers,
        manga: Some(info.manga()).filter(|m| *m != Manga::Unknown),
    }
}

fn name_index(name: &NameInfo) -> Option<String> {
    name.volume
        .clone()
        .or_else(|| name.chapter.clone())
        .or_else(|| name.number.clone())
}

/// ComicInfo roles as MARC relator codes, as EPUB contributors use. Writers
/// are the authors, so they aren't contributors.
fn marc_role(role: Role) -> Option<MarcRole> {
    match role {
        Role::Writer => None,
        Role::Penciller | Role::Inker => Some(MarcRole::Artist),
        Role::Colorist => Some(MarcRole::Colourist),
        Role::Letterer => Some(MarcRole::Contributor),
        Role::CoverArtist => Some(MarcRole::CoverDesigner),
        Role::Editor => Some(MarcRole::Editor),
        Role::Translator => Some(MarcRole::Translator),
    }
}

/// Kind and direction: ComicInfo's `Manga` field when it has one, else the
/// library's default.
pub(crate) fn kind_and_direction(
    manga: Option<Manga>,
    default_is_manga: bool,
) -> (Kind, Direction) {
    match manga {
        Some(Manga::YesAndRightToLeft) => (Kind::Manga, Direction::Rtl),
        // Manga already in left-to-right order, per the schema.
        Some(Manga::Yes) => (Kind::Manga, Direction::Ltr),
        Some(Manga::Unknown) | None if default_is_manga => (Kind::Manga, Direction::Rtl),
        Some(Manga::No | Manga::Unknown) | None => (Kind::Comic, Direction::Ltr),
    }
}

/// A comic archive rather than an EPUB: a zip with no EPUB container, or a
/// RAR or 7z archive. Unreadable files aren't comics (the EPUB import then
/// reports why).
pub(crate) fn comic_format(path: &Path) -> Option<parallax_comic::Format> {
    let format = parallax_comic::sniff(path).ok()?;
    if format != parallax_comic::Format::Zip {
        return Some(format);
    }
    let zip = zip::ZipArchive::new(fs::File::open(path).ok()?).ok()?;
    let is_epub = zip.index_for_name("META-INF/container.xml").is_some()
        || zip.index_for_name("mimetype").is_some();
    (!is_epub).then_some(format)
}

/// A comic's cover page, at full size.
pub(crate) fn cover_page(cbz: &Path) -> Result<Vec<u8>> {
    let mut comic = Cbz::open(cbz)?;
    let index = comic.cover_index();
    Ok(comic.read_page(index)?)
}

/// Counts spreads from the stored page headers.
pub(crate) fn spreads(cbz: &Path) -> Result<usize> {
    let mut comic = Cbz::open(cbz)?;
    Ok(parallax_comic::shape::Shapes::count(
        (0..comic.pages().len()).map(|i| comic.page_dimensions(i).ok().flatten()),
    )
    .spreads)
}

/// Copies the comic at `cbz` to `out` with its library metadata written into
/// its ComicInfo.xml, keeping every field the library doesn't manage.
pub(crate) fn export(book: &Book, cbz: &Path, out: &Path) -> Result<()> {
    let mut info = Cbz::open(cbz)?.comic_info().cloned().unwrap_or_default();
    apply_to_comic_info(book, &mut info);
    copy_with_comic_info(cbz, out, &info)?;
    Ok(())
}

impl Library {
    /// Changes whether a comic is manga or a Western comic, and which way its
    /// pages turn.
    pub fn set_comic_kind(&mut self, id: BookId, kind: Kind, direction: Direction) -> Result<Book> {
        let book = self.book(id)?;
        if book.format != Format::Cbz || kind == Kind::Book {
            return Err(Error::NotAComic(id));
        }
        let tx = write_transaction(&self.conn)?;
        self.conn.execute(
            "UPDATE books SET kind = ?1, direction = ?2, modified_at = ?3 WHERE id = ?4",
            params![kind, direction, edit_stamp(&self.conn, id)?, id],
        )?;
        tx.commit()?;
        self.book(id)
    }
}

/// Names as one ComicInfo field, or `None` for no one.
fn joined<'a>(names: impl IntoIterator<Item = &'a str>) -> Option<String> {
    let names: Vec<&str> = names.into_iter().collect();
    (!names.is_empty()).then(|| names.join(", "))
}

/// The library's authors and contributors as ComicInfo's credit fields. A
/// field is rewritten only when who is in it has changed, so a comic nobody
/// edited keeps its credits as written. `info` is the comic's own ComicInfo.
fn apply_credits(book: &Book, info: &mut ComicInfo) {
    let imported = comic_meta(Some(info), &book.original_name);
    let original = info.credits();
    if book.authors != imported.authors {
        info.set(
            "Writer",
            joined(book.authors.iter().map(String::as_str)).as_deref(),
        );
    }
    // Contributors the library never read stay as they are.
    let Some(contributors) = book.contributors.as_deref() else {
        return;
    };
    // Import doesn't list an author again as a contributor, so the library
    // can't say they were removed from another field. A penciller standing in
    // for a missing writer goes once they're no longer an author.
    let has_writer = original.iter().any(|c| c.role == Role::Writer);
    let hidden = |name: &str| {
        imported.authors.iter().any(|a| a == name)
            && (has_writer || book.authors.iter().any(|a| a == name))
    };
    for role in Role::ALL {
        let Some(marc) = marc_role(role) else {
            continue;
        };
        let in_role = |c: &&Contributor| {
            c.role == marc || marc == MarcRole::Artist && c.role == MarcRole::Illustrator
        };
        let listed =
            |list: &[Contributor], name: &str| list.iter().filter(in_role).any(|c| c.name == name);
        let was: Vec<&str> = original
            .iter()
            .filter(|c| c.role == role)
            .map(|c| c.name.as_str())
            .collect();
        let mut names = was.clone();
        names.retain(|name| listed(contributors, name) || hidden(name));
        // Inkers and letterers only lose names: new artists are pencillers,
        // and `ctb` is any contributor, not just a letterer.
        if !matches!(role, Role::Inker | Role::Letterer) {
            for c in contributors.iter().filter(in_role) {
                let name = c.name.as_str();
                if !listed(&imported.contributors, name) && !names.contains(&name) {
                    names.push(name);
                }
            }
        }
        if names != was {
            info.set(role.field(), joined(names).as_deref());
        }
    }
}

/// The library's metadata as ComicInfo fields.
fn apply_to_comic_info(book: &Book, info: &mut ComicInfo) {
    info.set("Title", Some(&book.title));
    info.set("Series", book.series.as_deref());
    // A whole number is a volume; anything else (12.5) an issue or chapter.
    let index = book.series_index.as_deref();
    if index.is_some_and(|i| i.parse::<u32>().is_ok()) {
        info.set("Volume", index);
    } else {
        info.set("Number", index);
    }
    apply_credits(book, info);
    info.set("Summary", book.description.as_deref());
    if info.get("Web").is_none()
        && let Some(source) = book
            .identifiers
            .iter()
            .find(|i| i.scheme.as_deref().and_then(Catalog::from_scheme).is_some())
    {
        info.set("Web", Some(&source.value));
    }
    info.set("Publisher", book.publisher.as_deref());
    info.set("LanguageISO", book.language.as_deref());
    info.set(
        "Genre",
        joined(book.tags.iter().map(String::as_str)).as_deref(),
    );
    info.set(
        "Manga",
        Some(match (book.kind, book.direction) {
            (Kind::Manga, Direction::Rtl) => "YesAndRightToLeft",
            (Kind::Manga, Direction::Ltr) => "Yes",
            _ => "No",
        }),
    );
    if let Some(year) = book.published.as_deref().and_then(|p| p.get(..4)) {
        info.set("Year", Some(year));
    }
    info.set("PageCount", book.pages.map(|p| p.to_string()).as_deref());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_fill_in_without_comic_info() {
        let meta = comic_meta(None, "Berserk v01 (2003) (Digital) (danke-Empire).cbz");
        assert_eq!(meta.title, "Berserk Vol. 1");
        assert_eq!(meta.series.as_deref(), Some("Berserk"));
        assert_eq!(meta.series_index.as_deref(), Some("1"));
        assert_eq!(meta.published.as_deref(), Some("2003"));
        assert!(meta.authors.is_empty());
        assert_eq!(meta.manga, None);

        let issue = comic_meta(None, "Saga #12.cbr");
        assert_eq!(issue.title, "Saga #12");
        let plain = comic_meta(None, "Akira.cbz");
        assert_eq!(plain.title, "Akira");
        assert_eq!(plain.series.as_deref(), Some("Akira"));
    }

    #[test]
    fn comic_info_wins_and_credits_split_into_roles() {
        let info = ComicInfo::parse(
            "<ComicInfo><Series>Monster</Series><Volume>3</Volume>\
             <Writer>Naoki Urasawa</Writer><Penciller>Naoki Urasawa</Penciller>\
             <Colorist>A Colourist</Colorist><Translator>Camellia Nieh</Translator>\
             <Genre>Thriller, Mystery</Genre><Tags>Mystery, Seinen</Tags>\
             <Year>2006</Year><Month>4</Month><Manga>YesAndRightToLeft</Manga></ComicInfo>",
        )
        .unwrap();
        let meta = comic_meta(Some(&info), "monster_03.cbz");
        assert_eq!(meta.title, "Monster Vol. 3");
        assert_eq!(meta.authors, ["Naoki Urasawa"]);
        let roles: Vec<(&str, &str)> = meta
            .contributors
            .iter()
            .map(|c| (c.name.as_str(), c.role.as_str()))
            .collect();
        assert_eq!(roles, [("A Colourist", "clr"), ("Camellia Nieh", "trl")]);
        assert_eq!(meta.tags, ["Thriller", "Mystery", "Seinen"]);
        assert_eq!(meta.published.as_deref(), Some("2006-04"));
        assert_eq!(meta.manga, Some(Manga::YesAndRightToLeft));
    }

    #[test]
    fn manga_artists_stand_in_for_missing_writers() {
        let info = ComicInfo::parse("<ComicInfo><Penciller>Kentaro Miura</Penciller></ComicInfo>")
            .unwrap();
        let meta = comic_meta(Some(&info), "x.cbz");
        assert_eq!(meta.authors, ["Kentaro Miura"]);
        assert!(meta.contributors.is_empty());
    }

    #[test]
    fn kind_follows_comic_info_then_the_default() {
        use Direction::{Ltr, Rtl};
        assert_eq!(
            kind_and_direction(Some(Manga::YesAndRightToLeft), false),
            (Kind::Manga, Rtl)
        );
        assert_eq!(
            kind_and_direction(Some(Manga::Yes), false),
            (Kind::Manga, Ltr)
        );
        assert_eq!(
            kind_and_direction(Some(Manga::No), true),
            (Kind::Comic, Ltr)
        );
        assert_eq!(kind_and_direction(None, true), (Kind::Manga, Rtl));
        assert_eq!(kind_and_direction(None, false), (Kind::Comic, Ltr));
    }
}
