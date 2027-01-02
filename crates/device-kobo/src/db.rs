//! Read access to `KoboReader.sqlite`.
//!
//! Queries are ported from calibre's KoboTouch driver
//! (src/calibre/devices/kobo/driver.py, GPLv3), which has tracked Nickel's
//! schema across a decade of firmware.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use chrono::{DateTime, NaiveDateTime, Utc};
use parallax_device::{Collection, DeviceBook, ReadStatus};
use parallax_types::{ContentId, DevicePath, ImageId};
use rusqlite::{Connection, OpenFlags, Row};

use crate::error::{Error, Result};

/// calibre `KOBOTOUCH.min_supported_dbversion`.
pub const MIN_SUPPORTED_DB_VERSION: u32 = 53;
/// calibre `KOBOTOUCH.supported_dbversion`: newest schema calibre has been
/// validated against. Newer databases are read but not written.
pub const MAX_TESTED_DB_VERSION: u32 = 222;

/// `ContentID` prefix of books in the device's internal storage.
const ONBOARD_PREFIX: &str = "file:///mnt/onboard/";
const SD_PREFIX: &str = "file:///mnt/sd/";

/// The `ContentID` Nickel gives a book at `path` in the internal storage.
pub fn onboard_content_id(path: &DevicePath) -> ContentId {
    ContentId::new(format!("{ONBOARD_PREFIX}{path}"))
}

/// Where a book in the internal storage is, or `None` for one that isn't a
/// file there, such as one from the Kobo store.
pub fn onboard_path(id: &ContentId) -> Option<DevicePath> {
    id.as_str()
        .strip_prefix(ONBOARD_PREFIX)
        .map(DevicePath::from)
}

pub struct KoboDb {
    conn: Connection,
    version: u32,
}

impl KoboDb {
    /// Opens the database without creating `-wal`/`-shm` files or taking
    /// locks, which is safe while the device is in USB mode (Nickel is not
    /// writing). Never use this connection after writing through another.
    pub fn open_read_only(path: &Path) -> Result<Self> {
        let conn = open_immutable(path)?;
        let version: u32 = conn.query_row("SELECT version FROM DbVersion", [], |r| r.get(0))?;
        if version < MIN_SUPPORTED_DB_VERSION {
            return Err(Error::UnsupportedDbVersion(version));
        }
        Ok(Self { conn, version })
    }

    /// The read-only connection, for queries beyond the ones here.
    pub fn connection(&self) -> &Connection {
        &self.conn
    }

    pub fn db_version(&self) -> u32 {
        self.version
    }

    /// Whether this schema is one calibre has validated writes against.
    pub fn writes_supported(&self) -> bool {
        self.version <= MAX_TESTED_DB_VERSION
    }

    /// Books on internal storage, as calibre lists them with default settings
    /// (no archived store books, previews or recommendations).
    pub fn books(&self) -> Result<Vec<DeviceBook>> {
        let shelves = self.memberships()?;
        let cols = self.content_columns()?;
        let col = |name: &str| {
            if cols.iter().any(|c| c.eq_ignore_ascii_case(name)) {
                name.to_owned()
            } else {
                format!("NULL AS {name}")
            }
        };
        // calibre KOBOTOUCH.books(): the supports_kobo_archive/overdrive branch.
        let sql = format!(
            "SELECT ContentID, Title, Attribution, ReadStatus, ___PercentRead, DateLastRead, \
                    {time}, DateCreated, ___FileSize, {series}, {series_number} \
             FROM content \
             WHERE BookID IS NULL \
               AND ((Accessibility = -1 AND IsDownloaded IN ('true', 1)) \
                    OR (Accessibility IN (1, 2, 8, 9) AND IsDownloaded IN ('true', 1))) \
               AND ({external_id} IS NULL OR {external_id} = '') \
               AND ContentID NOT LIKE '{SD_PREFIX}%' \
             ORDER BY Title COLLATE NOCASE",
            time = col("TimeSpentReading"),
            series = col("Series"),
            series_number = col("SeriesNumber"),
            external_id = if cols.iter().any(|c| c == "ExternalId") {
                "ExternalId"
            } else {
                "NULL"
            },
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let books = stmt
            .query_map([], |row| book_from_row(row, &shelves))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(books)
    }

    /// All top-level sideloaded entries, including those hidden from the book list.
    pub fn sideloaded_ids(&self) -> Result<HashSet<ContentId>> {
        let mut stmt = self.conn.prepare(
            "SELECT ContentID FROM content WHERE BookID IS NULL AND ContentID LIKE 'file:///mnt/onboard/%'",
        )?;
        Ok(stmt
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?)
    }

    /// Nickel's cover cache identifiers, which can differ from the ContentID.
    pub fn image_ids(&self) -> Result<HashMap<ContentId, ImageId>> {
        let mut stmt = self.conn.prepare(
            "SELECT ContentID, ImageId FROM content WHERE BookID IS NULL AND ImageId IS NOT NULL AND ImageId != ''",
        )?;
        Ok(stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?)
    }

    /// Collections that are not soft-deleted, with their member counts.
    pub fn collections(&self) -> Result<Vec<Collection>> {
        let mut stmt = self.conn.prepare(
            "SELECT s.Name, \
                    (SELECT count(*) FROM ShelfContent sc \
                     WHERE sc.ShelfName = s.Name AND NOT (sc._IsDeleted = 'true' OR sc._IsDeleted = 1)) \
             FROM Shelf s \
             WHERE NOT (s._IsDeleted = 'true' OR s._IsDeleted = 1) AND s.Name IS NOT NULL \
               AND s.InternalName NOT IN ('Shortlist', 'Wishlist') \
               AND (s.Type IS NULL OR s.Type != 'SystemTag') \
             ORDER BY s.Name COLLATE NOCASE",
        )?;
        let collections = stmt
            .query_map([], |row| {
                Ok(Collection {
                    name: row.get(0)?,
                    book_count: row.get(1)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(collections)
    }

    /// Collection memberships by ContentID, including books Nickel hasn't
    /// imported yet. calibre KOBOTOUCH.get_bookshelvesforbook, batched.
    pub fn memberships(&self) -> Result<HashMap<ContentId, Vec<String>>> {
        let mut stmt = self.conn.prepare(
            "SELECT ContentId, ShelfName FROM ShelfContent \
             WHERE NOT (_IsDeleted = 'true' OR _IsDeleted = 1) AND ShelfName IS NOT NULL \
             ORDER BY ShelfName COLLATE NOCASE",
        )?;
        let mut map: HashMap<ContentId, Vec<String>> = HashMap::new();
        let rows = stmt.query_map([], |r| {
            Ok((r.get::<_, ContentId>(0)?, r.get::<_, String>(1)?))
        })?;
        for row in rows {
            let (content_id, shelf) = row?;
            map.entry(content_id).or_default().push(shelf);
        }
        Ok(map)
    }

    fn content_columns(&self) -> Result<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT name FROM pragma_table_info('content')")?;
        let cols = stmt
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(cols)
    }
}

/// Opens a database read-only with no locks or side files, for any schema.
pub(crate) fn open_immutable(path: &Path) -> rusqlite::Result<Connection> {
    let uri = parallax_paths::sqlite_file_uri(path, "immutable=1");
    Connection::open_with_flags(
        uri,
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_URI
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
}

/// A table's columns, lowercased (SQLite names are case-insensitive); empty
/// if the table doesn't exist. Nickel adds columns over the years, so writes
/// check for the ones older schemas lack.
pub(crate) fn columns(conn: &Connection, table: &str) -> rusqlite::Result<HashSet<String>> {
    let mut stmt = conn.prepare("SELECT lower(name) FROM pragma_table_info(?1)")?;
    stmt.query_map([table], |r| r.get(0))?.collect()
}

/// Nickel's `ReadStatus` for a status.
pub(crate) fn status_code(status: ReadStatus) -> i64 {
    match status {
        ReadStatus::Unread => 0,
        ReadStatus::Reading => 1,
        ReadStatus::Finished => 2,
    }
}

fn status_from_code(code: Option<i64>) -> ReadStatus {
    match code {
        Some(1) => ReadStatus::Reading,
        Some(2) => ReadStatus::Finished,
        _ => ReadStatus::Unread,
    }
}

fn book_from_row(
    row: &Row,
    shelves: &HashMap<ContentId, Vec<String>>,
) -> rusqlite::Result<DeviceBook> {
    let id: ContentId = row.get("ContentID")?;
    let path = onboard_path(&id);
    let percent: Option<i64> = row.get("___PercentRead")?;
    Ok(DeviceBook {
        title: row.get::<_, Option<String>>("Title")?.unwrap_or_default(),
        author: non_empty(row.get("Attribution")?),
        sideloaded: path.is_some(),
        path,
        series: non_empty(row.get("Series")?),
        series_number: non_empty(row.get("SeriesNumber")?),
        read_status: status_from_code(row.get("ReadStatus")?),
        percent_read: u8::try_from(percent.unwrap_or(0).clamp(0, 100)).unwrap_or(0),
        last_read: parse_kobo_date(row.get("DateLastRead")?),
        reading_time_secs: row
            .get::<_, Option<i64>>("TimeSpentReading")?
            .filter(|&t| t > 0)
            .and_then(|t| u64::try_from(t).ok()),
        added: parse_kobo_date(row.get("DateCreated")?),
        file_size: row
            .get::<_, Option<i64>>("___FileSize")?
            .filter(|&s| s > 0)
            .and_then(|s| u64::try_from(s).ok()),
        collections: shelves.get(&id).cloned().unwrap_or_default(),
        id,
    })
}

fn non_empty(s: Option<String>) -> Option<String> {
    s.filter(|s| !s.trim().is_empty())
}

/// Nickel stores UTC timestamps such as `2024-10-10T06:36:38.327`, sometimes
/// with a `Z` or offset suffix.
pub fn parse_kobo_date(s: Option<String>) -> Option<DateTime<Utc>> {
    let s = s?;
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
        return Some(dt.with_timezone(&Utc));
    }
    NaiveDateTime::parse_from_str(s.trim_end_matches('Z'), "%Y-%m-%dT%H:%M:%S%.f")
        .ok()
        .map(|naive| naive.and_utc())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_and_its_content_id_lead_to_each_other() {
        let path = DevicePath::from("KEpub/50% _off_ – Ünïcode.kepub.epub");
        let id = onboard_content_id(&path);
        assert_eq!(
            id,
            "file:///mnt/onboard/KEpub/50% _off_ – Ünïcode.kepub.epub"
        );
        assert_eq!(onboard_path(&id), Some(path));
        for elsewhere in [
            "file:///mnt/sd/Dune.epub",
            "4aa1b8d5-9f0c-4f3e-8a9e-0f0000000000",
            "KEpub/Dune.epub",
        ] {
            assert_eq!(onboard_path(&elsewhere.into()), None);
        }
    }

    #[test]
    fn parses_nickel_dates() {
        let d = parse_kobo_date(Some("2024-10-10T06:36:38.327".into())).unwrap();
        assert_eq!(d.to_rfc3339(), "2024-10-10T06:36:38.327+00:00");
        assert!(parse_kobo_date(Some("2024-10-09T15:27:08Z".into())).is_some());
        assert!(parse_kobo_date(Some(String::new())).is_none());
        assert!(parse_kobo_date(Some("garbage".into())).is_none());
    }

    #[test]
    fn opens_immutable_with_uri_special_chars() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("a#b%c.sqlite");
        {
            let conn = Connection::open(&db_path).unwrap();
            conn.execute_batch("CREATE TABLE t (x INTEGER); INSERT INTO t VALUES (42);")
                .unwrap();
        }
        let conn = open_immutable(&db_path).unwrap();
        let value: i64 = conn.query_row("SELECT x FROM t", [], |r| r.get(0)).unwrap();
        assert_eq!(value, 42);
    }
}
