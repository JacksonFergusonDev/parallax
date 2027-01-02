//! Read the KOReader statistics snapshot from a mounted Kobo, inspired by
//! KoShelf's [statistics database notes](https://github.com/paviro/KoShelf/blob/main/docs/statistics_database.md).

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use md5::{Digest, Md5};
use parallax_library::DeviceCopy;
use parallax_types::{BookId, int_id};
use rusqlite::{Connection, OpenFlags};
use serde::Serialize;

const DATABASE: &str = "statistics.sqlite3";
const SETTINGS: &str = ".adds/koreader/settings";

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum KoReaderStats {
    Available {
        total_secs: u64,
        books: Vec<KoReaderBook>,
    },
    Unavailable,
}

int_id! {
    /// A book in KOReader's own statistics, which isn't its id in the library.
    KoReaderBookId
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct KoReaderBook {
    pub id: KoReaderBookId,
    pub title: String,
    pub authors: Option<String>,
    pub time_secs: u64,
    pub last_open: Option<DateTime<Utc>>,
    /// Set only when the hash matches one linked library book on this Kobo.
    pub library_book_id: Option<BookId>,
}

#[derive(Debug, thiserror::Error)]
enum ReadError {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
}

pub(super) fn read(mount: &Path, copies: &[DeviceCopy]) -> Option<KoReaderStats> {
    load(mount, copies).unwrap_or(Some(KoReaderStats::Unavailable))
}

fn load(mount: &Path, copies: &[DeviceCopy]) -> Result<Option<KoReaderStats>, ReadError> {
    let mount = mount.canonicalize()?;
    let settings = mount.join(SETTINGS);
    let Some(database) = device_file(&mount, &settings.join(DATABASE))? else {
        return Ok(None);
    };
    // SQLite can recreate a shared-memory file or recover a journal as it
    // opens a database. Give it writable copies on the computer, including
    // any committed records still in WAL, and keep the device untouched.
    let workspace = tempfile::tempdir()?;
    let snapshot = workspace.path().join(DATABASE);
    copy_file(&database, &snapshot)?;
    for suffix in ["-wal", "-journal"] {
        let name = format!("{DATABASE}{suffix}");
        if let Some(sidecar) = device_file(&mount, &settings.join(&name))? {
            copy_file(&sidecar, &workspace.path().join(name))?;
        }
    }

    let conn = Connection::open_with_flags(&snapshot, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    conn.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON;")?;
    let mut stmt = conn.prepare(
        "SELECT id, title, authors, total_read_time, last_open, md5 FROM book
         WHERE typeof(total_read_time) = 'integer' AND total_read_time > 0
         ORDER BY total_read_time DESC, id",
    )?;
    let mut rows = stmt.query([])?;
    let mut books = Vec::new();
    let mut total_secs = 0u64;
    // Do not look for matching device copies until there is a row to match.
    let mut links = None;
    while let Some(row) = rows.next()? {
        let time_secs = row.get(3)?;
        total_secs = total_secs.saturating_add(time_secs);
        let hash: Option<String> = row.get(5)?;
        let library_book_id = hash.and_then(|hash| {
            links
                .get_or_insert_with(|| links_by_hash(&mount, copies))
                .get(&PartialMd5::recorded(&hash))
                .copied()
                .flatten()
        });
        let last_open: Option<i64> = row.get(4)?;
        books.push(KoReaderBook {
            id: row.get(0)?,
            title: clean(row.get(1)?).unwrap_or_else(|| "Untitled book".to_owned()),
            authors: clean(row.get(2)?).filter(|authors| authors != "N/A"),
            time_secs,
            last_open: last_open
                .filter(|&stamp| stamp > 0)
                .and_then(|stamp| DateTime::from_timestamp(stamp, 0)),
            library_book_id,
        });
    }
    Ok(Some(KoReaderStats::Available { books, total_secs }))
}

fn clean(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

fn device_file(mount: &Path, requested: &Path) -> io::Result<Option<PathBuf>> {
    match requested.canonicalize() {
        Ok(path) if path.starts_with(mount) && path.is_file() => Ok(Some(path)),
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "expected a regular file on the Kobo",
        )),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn copy_file(source: &Path, destination: &Path) -> io::Result<()> {
    io::copy(&mut File::open(source)?, &mut File::create(destination)?)?;
    Ok(())
}

/// What KOReader knows a file by: the MD5 of parts of it, in lowercase hex. It
/// says nothing of the [`FileHash`](parallax_types::FileHash) in the library.
#[derive(Debug, PartialEq, Eq, Hash)]
struct PartialMd5(String);

impl PartialMd5 {
    /// The one KOReader recorded, which may be in capitals.
    fn recorded(text: &str) -> Self {
        Self(text.to_ascii_lowercase())
    }
}

fn links_by_hash(mount: &Path, copies: &[DeviceCopy]) -> HashMap<PartialMd5, Option<BookId>> {
    let mut links = HashMap::new();
    for copy in copies {
        let Ok(Some(path)) = device_file(mount, &mount.join(&copy.device_path)) else {
            continue;
        };
        let Ok(hash) = partial_md5(&path) else {
            continue;
        };
        links
            .entry(hash)
            .and_modify(|id| {
                if *id != Some(copy.book_id) {
                    *id = None;
                }
            })
            .or_insert(Some(copy.book_id));
    }
    links
}

/// KOReader hashes 1 KiB fragments at offset zero and then at 1 KiB times
/// successive powers of four, up to 1 GiB. The checksum identifies a device
/// copy for this format and is never used as a security control.
/// Format and CC0 vectors: <https://github.com/pid1/kosync-conformance/blob/main/vectors/vectors.json>.
fn partial_md5(path: &Path) -> io::Result<PartialMd5> {
    let mut file = File::open(path)?;
    let file_len = file.metadata()?.len();
    let mut buffer = [0u8; 1024];
    let mut digest = Md5::new();
    for offset in std::iter::once(0).chain((0..=10).map(|index| 1024 << (2 * index))) {
        if offset >= file_len {
            break;
        }
        let length = usize::try_from((file_len - offset).min(1024)).expect("at most 1024 bytes");
        file.seek(SeekFrom::Start(offset))?;
        file.read_exact(&mut buffer[..length])?;
        digest.update(&buffer[..length]);
    }
    let hex = digest
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Ok(PartialMd5(hex))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    const DIGEST: &str = "170a888db01c00d8fc3e5d8d84de5838";

    fn linked_copy(book_id: BookId, path: &str) -> DeviceCopy {
        DeviceCopy {
            book_id,
            device_path: path.to_owned().into(),
            device_serial: "fixture".to_owned().into(),
            content_id: path.to_owned().into(),
            sent_at: "".into(),
            comic_profile: None,
            outdated: false,
        }
    }

    #[test]
    fn reads_wal_history_and_matches_only_unique_linked_device_copies() {
        let mount = tempfile::tempdir().unwrap();
        let settings = mount.path().join(SETTINGS);
        fs::create_dir_all(&settings).unwrap();
        let db = settings.join(DATABASE);
        let source = Connection::open(&db).unwrap();
        source
            .execute_batch(
                "PRAGMA journal_mode=WAL;
                 PRAGMA wal_autocheckpoint=0;
                 CREATE TABLE book (id INTEGER PRIMARY KEY, title TEXT, authors TEXT,
                                    total_read_time INTEGER, last_open INTEGER, md5 TEXT);",
            )
            .unwrap();
        let book_name = "History.epub";
        let book_path = mount.path().join(book_name);
        // CC0 P(1025) vector. The second sample contains exactly one byte.
        let bytes: Vec<u8> = (0..1025)
            .map(|i| u8::try_from((i * 31 + (i >> 8)) % 256).unwrap())
            .collect();
        fs::write(&book_path, &bytes).unwrap();
        assert_eq!(partial_md5(&book_path).unwrap().0, DIGEST);
        source
            .execute(
                "INSERT INTO book VALUES (1, 'History', 'Author', 600, 1764133258, ?1),
                 (2, 'Gone from the device', 'N/A', 60, 0, 'other'),
                 (3, 'Never read', NULL, 0, 1764133258, NULL)",
                [DIGEST],
            )
            .unwrap();

        let wal = settings.join(format!("{DATABASE}-wal"));
        let initial_db = fs::read(&db).unwrap();
        let initial_wal = fs::read(&wal).unwrap();
        let before_entries = fs::read_dir(&settings).unwrap().count();
        let copies = [
            linked_copy(BookId::new(8), book_name),
            linked_copy(BookId::new(9), "Missing.epub"),
        ];
        let Some(KoReaderStats::Available { books, total_secs }) = read(mount.path(), &copies)
        else {
            panic!("expected KOReader stats");
        };
        assert_eq!(total_secs, 660);
        assert_eq!(books.len(), 2);
        assert_eq!(books[0].library_book_id, Some(BookId::new(8)));
        assert_eq!(books[0].last_open.unwrap().timestamp(), 1_764_133_258);
        assert_eq!(books[1].title, "Gone from the device");
        assert_eq!(books[1].library_book_id, None);
        assert_eq!(books[1].authors, None);
        assert_eq!(books[1].last_open, None);
        assert_eq!(fs::read(&db).unwrap(), initial_db);
        assert_eq!(fs::read(&wal).unwrap(), initial_wal);
        assert_eq!(fs::read_dir(&settings).unwrap().count(), before_entries);

        let copies = [
            linked_copy(BookId::new(8), book_name),
            linked_copy(BookId::new(9), book_name),
        ];
        let Some(KoReaderStats::Available { books, .. }) = read(mount.path(), &copies) else {
            panic!("expected KOReader stats");
        };
        assert_eq!(books[0].library_book_id, None);

        // Closing the original connection checkpoints the WAL. The database
        // alone also provides the same snapshot, without creating a WAL or
        // any other file on the drive.
        drop(source);
        assert!(!wal.exists());
        let checkpointed = fs::read(&db).unwrap();
        let Some(KoReaderStats::Available { total_secs, .. }) = read(mount.path(), &[]) else {
            panic!("expected checkpointed KOReader stats");
        };
        assert_eq!(total_secs, 660);
        assert_eq!(fs::read(db).unwrap(), checkpointed);
        assert_eq!(fs::read_dir(settings).unwrap().count(), 1);
    }

    #[test]
    fn missing_and_invalid_databases_keep_other_reading_stats_available() {
        let mount = tempfile::tempdir().unwrap();
        assert_eq!(read(mount.path(), &[]), None);
        let settings = mount.path().join(SETTINGS);
        fs::create_dir_all(&settings).unwrap();
        let db = settings.join(DATABASE);
        fs::write(&db, b"not SQLite").unwrap();
        assert_eq!(read(mount.path(), &[]), Some(KoReaderStats::Unavailable));
        assert_eq!(fs::read(db).unwrap(), b"not SQLite");
    }
}
