//! Highlights, notes and bookmarks from Nickel's `Bookmark` table (as calibre's
//! Kobo driver and Kobo Utilities read them), with chapter titles from the
//! book's table of contents, plus Adobe `.annot` files for plain EPUBs.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

pub use parallax_types::AnnotationKind;
use parallax_types::ContentId;
use serde::Serialize;

use crate::KoboDevice;
use crate::db::{KoboDb, columns};
use crate::error::Result;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Annotation {
    /// Nickel's `BookmarkID`.
    pub id: String,
    /// The book's ContentID.
    pub book: ContentId,
    pub kind: AnnotationKind,
    /// The highlighted passage.
    pub text: Option<String>,
    pub note: Option<String>,
    /// Table-of-contents title of the chapter it's in.
    pub chapter: Option<String>,
    /// Reading order within the book: chapter number plus progress through
    /// the chapter.
    pub position: f64,
    pub created: Option<String>,
    pub modified: Option<String>,
    #[serde(skip)]
    pub span_range: Option<SpanRange>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpanRange {
    pub chapter: String,
    pub start: String,
    pub start_offset: usize,
    pub end: String,
    pub end_offset: usize,
}

impl SpanRange {
    fn from_row(row: &rusqlite::Row<'_>) -> Option<Self> {
        fn span(path: &str) -> Option<String> {
            let span = path.strip_prefix("span#")?.replace("\\.", ".");
            let (paragraph, segment) = span.strip_prefix("kobo.")?.split_once('.')?;
            paragraph.parse::<u32>().ok()?;
            segment.parse::<u32>().ok()?;
            Some(span)
        }

        let start_child: Option<i64> = row.get(13).ok()?;
        let end_child: Option<i64> = row.get(14).ok()?;
        // Nickel's sentinel and a direct first child both denote the only
        // text child of a supported span.
        if ![start_child, end_child]
            .into_iter()
            .all(|index| matches!(index, None | Some(-99 | 0)))
        {
            return None;
        }
        let volume: ContentId = row.get(1).ok()?;
        let content: ContentId = row.get(2).ok()?;
        let chapter = chapter_path(&content, Some(&volume))?;
        Some(Self {
            chapter,
            start: span(&row.get::<_, String>(9).ok()?)?,
            start_offset: usize::try_from(row.get::<_, i64>(10).ok()?).ok()?,
            end: span(&row.get::<_, String>(11).ok()?)?,
            end_offset: usize::try_from(row.get::<_, i64>(12).ok()?).ok()?,
        })
    }
}

/// The chapter path inside the archive from a Kobo `ContentID`: supports both
/// `…kepub.epub!!OEBPS/c1.xhtml` and `…kepub.epub!OEBPS!c1.xhtml`, strips any
/// `#fragment`, and ignores `!` inside the book's own path when `volume` is
/// given.
fn chapter_path(content_id: &ContentId, volume: Option<&ContentId>) -> Option<String> {
    let content_id = content_id.as_str();
    let tail = volume.and_then(|v| {
        let v = v.as_str();
        content_id.strip_prefix(v).or_else(|| {
            v.strip_prefix("file://")
                .and_then(|p| content_id.strip_prefix(p))
        })
    });
    let raw = if let Some(rest) = tail {
        let (package, href) = rest.strip_prefix('!')?.split_once('!')?;
        if package.is_empty() {
            href.to_owned()
        } else {
            format!("{package}/{href}")
        }
    } else {
        let mut parts = content_id.rsplitn(3, '!');
        let href = parts.next()?;
        let package = parts.next()?;
        parts.next()?;
        if package.is_empty() {
            href.to_owned()
        } else {
            format!("{package}/{href}")
        }
    };
    let path = raw.split('#').next().unwrap_or(&raw);
    (!path.is_empty()).then(|| path.to_owned())
}

/// The file part of a chapter ContentID: `…kepub.epub!!OEBPS/c1.xhtml`,
/// `…kepub.epub!OEBPS!c1.xhtml`, and the table-of-contents form
/// `…!!OEBPS/c1.xhtml-2` all give `OEBPS/c1.xhtml`.
fn chapter_file(content_id: &ContentId, volume: Option<&ContentId>) -> Option<String> {
    let path = chapter_path(content_id, volume)?;
    Some(match path.rsplit_once('-') {
        Some((stem, n)) if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) => {
            stem.to_owned()
        }
        _ => path,
    })
}

/// A book's spine order by chapter file, and its table of contents as
/// (spine index, order, title).
type Contents = (HashMap<String, i64>, Vec<(i64, i64, String)>);

fn clean(s: Option<String>) -> Option<String> {
    s.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty())
}

impl KoboDb {
    /// Visible annotations, for one book (by ContentID) or all, in reading
    /// order.
    pub fn annotations(&self, book: Option<&ContentId>) -> Result<Vec<Annotation>> {
        type Row = (
            String,
            ContentId,
            ContentId,
            Option<String>,
            Option<String>,
            f64,
            Option<String>,
            Option<String>,
            String,
            Option<SpanRange>,
        );
        let conn = self.connection();
        // Older schemas lack some of these columns; read NULL instead.
        let present = columns(conn, "Bookmark")?;
        if present.is_empty() {
            return Ok(Vec::new());
        }
        let col = |name: &str| {
            if present.contains(&name.to_ascii_lowercase()) {
                name.to_owned()
            } else {
                "NULL".to_owned()
            }
        };
        let mut stmt = conn.prepare(&format!(
            "SELECT BookmarkID, VolumeID, ContentID, {text}, {note}, {progress},
                    {created}, {modified}, coalesce({kind}, ''),
                    {start}, {start_offset}, {end}, {end_offset}, {start_child}, {end_child}
             FROM Bookmark
             WHERE coalesce({hidden}, 'false') NOT IN ('true', 1)
               AND (?1 IS NULL OR VolumeID = ?1)",
            text = col("Text"),
            note = col("Annotation"),
            progress = col("ChapterProgress"),
            created = col("DateCreated"),
            modified = col("DateModified"),
            kind = col("Type"),
            hidden = col("Hidden"),
            start = col("StartContainerPath"),
            start_offset = col("StartOffset"),
            end = col("EndContainerPath"),
            end_offset = col("EndOffset"),
            start_child = col("StartContainerChildIndex"),
            end_child = col("EndContainerChildIndex"),
        ))?;
        let rows: Vec<Row> = stmt
            .query_map([book], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get::<_, Option<f64>>(5)?.unwrap_or(0.0),
                    r.get(6)?,
                    r.get(7)?,
                    r.get(8)?,
                    SpanRange::from_row(r),
                ))
            })?
            .collect::<rusqlite::Result<_>>()?;

        // Per book: spine order of each chapter file, and the table of
        // contents as (spine index, title).
        let mut books: HashMap<ContentId, Contents> = HashMap::new();
        for volume in rows.iter().map(|r| r.1.clone()) {
            if books.contains_key(&volume) {
                continue;
            }
            let mut spine = HashMap::new();
            let mut stmt = conn.prepare(
                "SELECT ContentID, VolumeIndex FROM content WHERE BookID = ?1 AND ContentType = 9",
            )?;
            for row in stmt.query_map([&volume], |r| {
                Ok((r.get::<_, ContentId>(0)?, r.get::<_, Option<i64>>(1)?))
            })? {
                let (id, index) = row?;
                if let (Some(file), Some(index)) = (chapter_file(&id, Some(&volume)), index) {
                    spine.insert(file, index);
                }
            }
            let mut toc = Vec::new();
            let mut stmt = conn.prepare(
                "SELECT ContentID, Title, coalesce(VolumeIndex, 0) FROM content
                 WHERE BookID = ?1 AND ContentType = 899",
            )?;
            for row in stmt.query_map([&volume], |r| {
                Ok((
                    r.get::<_, ContentId>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            })? {
                let (id, title, order) = row?;
                if let (Some(index), Some(title)) = (
                    chapter_file(&id, Some(&volume)).and_then(|f| spine.get(&f)),
                    clean(title),
                ) {
                    toc.push((*index, order, title));
                }
            }
            toc.sort();
            books.insert(volume, (spine, toc));
        }

        let mut out: Vec<Annotation> = rows
            .into_iter()
            .map(
                |(
                    id,
                    volume,
                    content,
                    text,
                    note,
                    progress,
                    created,
                    modified,
                    kind,
                    span_range,
                )| {
                    let (spine, toc) = &books[&volume];
                    let index = chapter_file(&content, Some(&volume))
                        .and_then(|f| spine.get(&f))
                        .copied();
                    let chapter = index.and_then(|i| {
                        toc.iter()
                            .rev()
                            .find(|(at, _, _)| *at <= i)
                            .map(|(_, _, title)| title.clone())
                    });
                    let (text, note) = (clean(text), clean(note));
                    let kind = match kind.as_str() {
                        "dogear" => AnnotationKind::Bookmark,
                        "markup" => AnnotationKind::Markup,
                        _ if note.is_some() => AnnotationKind::Note,
                        _ if text.is_none() => AnnotationKind::Bookmark,
                        _ => AnnotationKind::Highlight,
                    };
                    Annotation {
                        id,
                        book: volume,
                        kind,
                        text,
                        note,
                        chapter,
                        position: index.unwrap_or(0) as f64 + progress.clamp(0.0, 1.0),
                        created,
                        modified,
                        span_range,
                    }
                },
            )
            .collect();
        out.sort_by(|a, b| {
            a.book
                .cmp(&b.book)
                .then(a.position.total_cmp(&b.position))
                .then(a.created.cmp(&b.created))
        });
        Ok(out)
    }
}

impl KoboDevice {
    /// Adobe annotation files (`Digital Editions/Annotations/<book path>.annot`)
    /// that hold highlights for plain EPUBs and PDFs, as (path relative to
    /// the Annotations folder, absolute path).
    pub fn annotation_files(&self) -> Vec<(String, PathBuf)> {
        let root = self.mount().join("Digital Editions").join("Annotations");
        let mut out = Vec::new();
        let mut stack = vec![root.clone()];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with("._") {
                    continue;
                }
                match entry.file_type() {
                    Ok(t) if t.is_dir() => stack.push(path),
                    Ok(t)
                        if t.is_file()
                            && path
                                .extension()
                                .is_some_and(|e| e.eq_ignore_ascii_case("annot")) =>
                    {
                        let rel = path
                            .strip_prefix(&root)
                            .unwrap_or(&path)
                            .to_string_lossy()
                            .replace('\\', "/");
                        out.push((rel, path));
                    }
                    _ => {}
                }
            }
        }
        out.sort();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chapter_files_from_content_ids() {
        let book = "/mnt/onboard/KEpub/A.kepub.epub";
        let volume = ContentId::new(format!("file://{book}"));
        assert_eq!(
            chapter_file(
                &format!("{book}!!OEBPS/xhtml/c1.xhtml").into(),
                Some(&volume)
            )
            .as_deref(),
            Some("OEBPS/xhtml/c1.xhtml")
        );
        assert_eq!(
            chapter_file(
                &format!("{book}!OEBPS!xhtml/c1.xhtml").into(),
                Some(&volume)
            )
            .as_deref(),
            Some("OEBPS/xhtml/c1.xhtml")
        );
        assert_eq!(
            chapter_file(
                &format!("{book}!!OEBPS/xhtml/c1.xhtml-2").into(),
                Some(&volume)
            )
            .as_deref(),
            Some("OEBPS/xhtml/c1.xhtml")
        );
        assert_eq!(
            chapter_file(
                &format!("{book}!!OEBPS/part-two.xhtml").into(),
                Some(&volume)
            )
            .as_deref(),
            Some("OEBPS/part-two.xhtml")
        );
        assert_eq!(
            chapter_path(
                &"/mnt/onboard/Author/Whoa!.kepub.epub!!c1.xhtml#kobo.1.1".into(),
                Some(&"file:///mnt/onboard/Author/Whoa!.kepub.epub".into())
            )
            .as_deref(),
            Some("c1.xhtml")
        );
        assert_eq!(
            chapter_file(&"file:///mnt/onboard/x.epub".into(), None),
            None
        );
        assert_eq!(
            chapter_file(&"file:///mnt/onboard/Whoa!.epub".into(), None),
            None
        );
    }
}
