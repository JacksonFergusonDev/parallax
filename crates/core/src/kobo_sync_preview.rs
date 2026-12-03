//! Local, disposable preview of the Komga-style Kobo library sync response.
//! Protocol fields and routes follow Komga's KoboController and DTOs; see
//! engineering/decisions/kobo-sync-preview.md and ../KOMGA-NOTICES.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io;
use std::net::{Ipv4Addr, TcpListener};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use parallax_convert::Converter;
use parallax_library::{Format, Library};
use serde_json::{Value, json};
use tempfile::TempDir;
use tiny_http::{Header, Method, Response, ResponseBox, Server};
use uuid::Uuid;

const MAX_BOOKS: usize = 32;
const MAX_BATCH_BYTES: u64 = 256 * 1024 * 1024;
const SYNC_TOKEN: &str = "X-Kobo-SyncToken";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("select between 1 and {MAX_BOOKS} distinct EPUB book IDs")]
    Selection,
    #[error("collection name must be between 1 and 255 bytes")]
    Collection,
    #[error("this preview accepts up to 256 MiB of EPUB or converted KEPUB files")]
    Size,
    #[error("book #{0} is not an EPUB")]
    Format(i64),
    #[error(transparent)]
    Library(#[from] parallax_library::Error),
    #[error(transparent)]
    Convert(#[from] parallax_convert::Error),
    #[error(transparent)]
    Io(#[from] io::Error),
}

struct Entry {
    id: String,
    added_at: String,
    modified_at: String,
    title: String,
    authors: Vec<String>,
    language: String,
    path: PathBuf,
    size: u64,
}

impl Entry {
    fn metadata(&self, endpoint: &str) -> Value {
        let id = &self.id;
        json!({
            "Categories": ["00000000-0000-0000-0000-000000000001"],
            "Contributors": self.authors,
            "CrossRevisionId": id,
            "CurrentDisplayPrice": { "CurrencyCode": "USD", "TotalAmount": 0 },
            "CurrentLoveDisplayPrice": { "TotalAmount": 0 },
            "DownloadUrls": [{
                "DrmType": "None",
                "Format": "KEPUB",
                "Platform": "Generic",
                "Size": self.size,
                "Url": format!("{endpoint}/v1/books/{id}/file/epub"),
            }],
            "EntitlementId": id,
            "Genre": "00000000-0000-0000-0000-000000000001",
            "Language": self.language,
            "RevisionId": id,
            "Title": self.title,
            "WorkId": id,
        })
    }

    fn entitlement(&self, endpoint: &str) -> Value {
        json!({
            "NewEntitlement": {
                "BookEntitlement": {
                    "Accessibility": "Full",
                    "ActivePeriod": { "From": self.added_at },
                    "Created": self.added_at,
                    "CrossRevisionId": self.id,
                    "Id": self.id,
                    "IsHiddenFromArchive": false,
                    "IsLocked": false,
                    "IsRemoved": false,
                    "LastModified": self.modified_at,
                    "OriginCategory": "Imported",
                    "RevisionId": self.id,
                    "Status": "Active",
                },
                "BookMetadata": self.metadata(endpoint),
            },
        })
    }
}

struct Collection {
    id: Uuid,
    name: String,
    created: String,
}

struct Snapshot {
    _files: TempDir,
    books: Vec<Entry>,
    collection: Option<Collection>,
    route: String,
    sync_token: String,
}

impl Snapshot {
    fn prepare(
        library: &Library,
        converter: &dyn Converter,
        ids: &[i64],
        collection: Option<&str>,
    ) -> Result<Self, Error> {
        if ids.is_empty()
            || ids.len() > MAX_BOOKS
            || ids.iter().collect::<HashSet<_>>().len() != ids.len()
        {
            return Err(Error::Selection);
        }
        let collection = collection
            .map(str::trim)
            .map(|name| {
                if name.is_empty() || name.len() > 255 {
                    return Err(Error::Collection);
                }
                Ok(Collection {
                    id: Uuid::new_v4(),
                    name: name.to_owned(),
                    created: chrono::Utc::now().to_rfc3339(),
                })
            })
            .transpose()?;
        let books = ids
            .iter()
            .map(|&id| {
                let book = library.book(id)?;
                if book.format != Format::Epub {
                    return Err(Error::Format(id));
                }
                Ok(book)
            })
            .collect::<Result<Vec<_>, Error>>()?;
        books.iter().try_fold(0_u64, |total, book| {
            batch_size(total, fs::metadata(library.book_file(book.id))?.len())
        })?;
        let files = tempfile::tempdir()?;
        let mut entries = Vec::with_capacity(books.len());
        let mut total = 0;
        for book in books {
            let id = Uuid::new_v4().to_string();
            let source = files.path().join(format!("{id}.epub"));
            let path = files.path().join(format!("{id}.kepub.epub"));
            let book = library.export(book.id, &source)?;
            batch_size(total, fs::metadata(&source)?.len())?;
            converter.convert(&source, &path)?;
            fs::remove_file(source)?;
            let size = fs::metadata(&path)?.len();
            total = batch_size(total, size)?;
            entries.push(Entry {
                id,
                added_at: book.added_at,
                modified_at: book.modified_at,
                title: book.title,
                authors: book.authors,
                language: book
                    .language
                    .as_deref()
                    .and_then(|l| l.split('-').next())
                    .filter(|l| l.len() == 2 && l.bytes().all(|c| c.is_ascii_alphabetic()))
                    .unwrap_or("en")
                    .to_ascii_lowercase(),
                size,
                path,
            });
        }
        Ok(Self {
            _files: files,
            books: entries,
            collection,
            route: format!("/kobo/{}", Uuid::new_v4().simple()),
            sync_token: format!("PARALLAX-PREVIEW.{}", Uuid::new_v4().simple()),
        })
    }

    fn initial_sync(&self, endpoint: &str) -> Vec<Value> {
        let mut response: Vec<_> = self
            .books
            .iter()
            .map(|book| book.entitlement(endpoint))
            .collect();
        if let Some(collection) = &self.collection {
            let items: Vec<_> = self
                .books
                .iter()
                .map(|book| {
                    json!({
                        "RevisionId": book.id,
                        "Type": "ProductRevisionTagItem",
                    })
                })
                .collect();
            response.push(json!({
                "NewTag": { "Tag": {
                    "Id": collection.id.to_string(),
                    "Created": collection.created,
                    "LastModified": collection.created,
                    "Name": collection.name,
                    "Type": "UserTag",
                    "Items": items,
                }},
            }));
        }
        response
    }

    fn respond(
        &self,
        method: &Method,
        path: &str,
        headers: &[Header],
        endpoint: &str,
    ) -> ResponseBox {
        let Some(route) = path
            .strip_prefix(&self.route)
            .and_then(|path| path.strip_prefix('/'))
        else {
            return Response::empty(404).boxed();
        };
        if headers.iter().any(|header| {
            [
                "Authorization",
                "Cookie",
                "X-Kobo-UserKey",
                "X-Kobo-DeviceId",
                "X-Kobo-ApiToken",
            ]
            .iter()
            .any(|name| header.field.equiv(name))
        }) {
            return Response::empty(400).boxed();
        }
        if !matches!(method, Method::Get | Method::Head) {
            return Response::empty(405)
                .with_header(header("Allow", "GET, HEAD"))
                .boxed();
        }
        if route == "v1/library/sync" {
            let mut tokens = headers
                .iter()
                .filter(|header| header.field.equiv(SYNC_TOKEN));
            let token = tokens.next();
            if tokens.next().is_some() {
                return Response::empty(400).boxed();
            }
            let body = match token {
                None => self.initial_sync(endpoint),
                Some(token) if token.value.as_str() == self.sync_token => Vec::new(),
                Some(_) => return Response::empty(400).boxed(),
            };
            return json_response(&body).with_header(header(SYNC_TOKEN, &self.sync_token));
        }
        if let Some(id) = route
            .strip_prefix("v1/library/")
            .and_then(|path| path.strip_suffix("/metadata"))
            && let Some(book) = self.books.iter().find(|book| book.id == id)
        {
            return json_response(&[book.metadata(endpoint)]);
        }
        if let Some(id) = route
            .strip_prefix("v1/books/")
            .and_then(|path| path.strip_suffix("/file/epub"))
            && let Some(book) = self.books.iter().find(|book| book.id == id)
        {
            return File::open(&book.path).map_or_else(
                |_| Response::empty(500).boxed(),
                |file| {
                    Response::from_file(file)
                        .with_chunked_threshold(usize::MAX)
                        .with_header(header("Content-Type", "application/epub+zip"))
                        .with_header(header(
                            "Content-Disposition",
                            &format!("attachment; filename=\"{}.kepub.epub\"", book.id),
                        ))
                        .boxed()
                },
            );
        }
        Response::empty(404).boxed()
    }
}

fn batch_size(total: u64, file_size: u64) -> Result<u64, Error> {
    let bytes = total.saturating_add(file_size);
    if bytes > MAX_BATCH_BYTES {
        return Err(Error::Size);
    }
    Ok(bytes)
}

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name, value).expect("valid preview header")
}

fn json_response(value: &[Value]) -> ResponseBox {
    Response::from_data(serde_json::to_vec(value).expect("JSON values serialize"))
        .with_chunked_threshold(usize::MAX)
        .with_header(header("Content-Type", "application/json"))
        .boxed()
}

/// Holds a prepared selection and a listener bound only to IPv4 loopback.
pub struct Preview {
    snapshot: Snapshot,
    server: Server,
    endpoint: String,
}

impl Preview {
    pub fn bind(
        library: &Library,
        converter: &dyn Converter,
        ids: &[i64],
        collection: Option<&str>,
    ) -> Result<Self, Error> {
        let snapshot = Snapshot::prepare(library, converter, ids, collection)?;
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let addr = listener.local_addr()?;
        let server = Server::from_listener(listener, None).map_err(io::Error::other)?;
        let endpoint = format!("http://{addr}{}", snapshot.route);
        Ok(Self {
            snapshot,
            server,
            endpoint,
        })
    }

    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    /// Accepts requests for `duration`. An active download can finish after the
    /// window closes. Closing the preview drops the temporary files.
    pub fn serve(self, duration: Duration) -> Result<(), Error> {
        let started = Instant::now();
        while let Some(remaining) = duration.checked_sub(started.elapsed()) {
            let Some(request) = self.server.recv_timeout(remaining)? else {
                break;
            };
            if started.elapsed() >= duration {
                break;
            }
            let response = self
                .snapshot
                .respond(
                    request.method(),
                    request.url(),
                    request.headers(),
                    &self.endpoint,
                )
                .with_header(header("Cache-Control", "no-store"));
            // Closing a mock client early does not terminate the preview.
            let _ = request.respond(response);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::io::Read as _;
    use std::path::Path;

    use parallax_convert::Kepubify;
    use parallax_epub::{Epub, MetadataEdit};
    use parallax_library::ImportOutcome;

    use super::*;

    fn imported_id(library: &mut Library, file: &Path) -> i64 {
        let ImportOutcome::Added { book, .. } = library.import(file).unwrap() else {
            panic!("each fixture should import as a new book");
        };
        book.id
    }

    fn body(response: ResponseBox) -> Value {
        assert_eq!(response.status_code().0, 200);
        serde_json::from_reader(response.into_reader()).unwrap()
    }

    #[test]
    fn preview_limits_staged_files() {
        assert_eq!(batch_size(MAX_BATCH_BYTES - 1, 1).unwrap(), MAX_BATCH_BYTES);
        assert!(matches!(batch_size(MAX_BATCH_BYTES, 1), Err(Error::Size)));
        assert!(matches!(batch_size(1, u64::MAX), Err(Error::Size)));
    }

    #[test]
    fn preview_serves_only_its_selection_and_replays_the_exact_snapshot() {
        let dir = tempfile::tempdir().unwrap();
        let mut library = Library::open(dir.path().join("library")).unwrap();
        let fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/epub/minimal.epub");
        let selected = imported_id(&mut library, &fixture);
        let excluded = dir.path().join("excluded.epub");
        Epub::open(&fixture)
            .unwrap()
            .write(
                &MetadataEdit {
                    title: "Excluded book".to_owned(),
                    ..MetadataEdit::default()
                },
                None,
                &excluded,
            )
            .unwrap();
        let excluded_id = imported_id(&mut library, &excluded);
        assert_ne!(selected, excluded_id);
        let title = "Edited title";
        let mut updated = library.book(selected).unwrap().edit();
        updated.title = title.to_owned();
        library.update(selected, &updated).unwrap();

        let converter = Kepubify::locate().unwrap();
        let snapshot =
            Snapshot::prepare(&library, &converter, &[selected], Some("Selected books")).unwrap();
        let endpoint = format!("http://127.0.0.1:43210{}", snapshot.route);
        let sync_path = format!("{}/v1/library/sync", snapshot.route);
        let initial = snapshot.respond(&Method::Get, &sync_path, &[], &endpoint);
        let token = initial
            .headers()
            .iter()
            .find(|h| h.field.equiv(SYNC_TOKEN))
            .unwrap()
            .value
            .as_str()
            .to_owned();
        let initial = body(initial);
        assert_eq!(initial.as_array().unwrap().len(), 2);
        let entitlement = &initial[0]["NewEntitlement"];
        let metadata = &entitlement["BookMetadata"];
        let id = entitlement["BookEntitlement"]["RevisionId"]
            .as_str()
            .unwrap();
        assert_eq!(metadata["Title"], title);
        assert_eq!(metadata["EntitlementId"], id);
        assert_eq!(initial[1]["NewTag"]["Tag"]["Name"], "Selected books");
        assert_eq!(initial[1]["NewTag"]["Tag"]["Items"][0]["RevisionId"], id);
        assert!(!initial.to_string().contains("Excluded book"));
        assert_eq!(
            body(snapshot.respond(&Method::Get, &sync_path, &[], &endpoint)),
            initial
        );
        assert_eq!(
            body(snapshot.respond(
                &Method::Get,
                &sync_path,
                &[header(SYNC_TOKEN, &token)],
                &endpoint
            )),
            json!([]),
        );

        let metadata_path = format!("{}/v1/library/{id}/metadata", snapshot.route);
        assert_eq!(
            body(snapshot.respond(&Method::Get, &metadata_path, &[], &endpoint)),
            json!([metadata])
        );
        let download = &metadata["DownloadUrls"][0];
        assert_eq!(download["Format"], "KEPUB");
        assert_eq!(download["DrmType"], "None");
        let path = download["Url"]
            .as_str()
            .unwrap()
            .strip_prefix("http://127.0.0.1:43210")
            .unwrap();
        let response = snapshot.respond(&Method::Get, path, &[], &endpoint);
        assert_eq!(response.status_code().0, 200);
        assert_eq!(
            response.data_length().unwrap() as u64,
            download["Size"].as_u64().unwrap()
        );
        let mut bytes = Vec::new();
        response.into_reader().read_to_end(&mut bytes).unwrap();
        let file = dir.path().join("served.kepub.epub");
        fs::write(&file, bytes).unwrap();
        assert_eq!(
            Epub::open(file).unwrap().metadata().title.as_deref(),
            Some(title)
        );

        let duplicates = [header(SYNC_TOKEN, &token), header(SYNC_TOKEN, &token)];
        assert_eq!(
            snapshot
                .respond(&Method::Get, &sync_path, &duplicates, &endpoint)
                .status_code()
                .0,
            400,
        );

        let unselected = format!("{}/v1/books/{excluded_id}/file/epub", snapshot.route);
        assert_eq!(
            snapshot
                .respond(&Method::Get, &unselected, &[], &endpoint)
                .status_code()
                .0,
            404
        );
        assert_eq!(
            snapshot
                .respond(&Method::Get, "/kobo/wrong/v1/library/sync", &[], &endpoint)
                .status_code()
                .0,
            404
        );
        assert_eq!(
            snapshot
                .respond(&Method::Put, &sync_path, &[], &endpoint)
                .status_code()
                .0,
            405
        );
        assert_eq!(
            snapshot
                .respond(
                    &Method::Get,
                    &sync_path,
                    &[header("X-Kobo-UserKey", "fixture")],
                    &endpoint
                )
                .status_code()
                .0,
            400
        );
        assert_eq!(
            snapshot
                .respond(
                    &Method::Get,
                    &sync_path,
                    &[header(SYNC_TOKEN, "unrecognized")],
                    &endpoint
                )
                .status_code()
                .0,
            400
        );
        assert!(matches!(
            Snapshot::prepare(&library, &converter, &[selected, selected], None),
            Err(Error::Selection)
        ));
    }
}
