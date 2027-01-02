//! Changing a book's details: by hand, from an import and from a lookup.

use parallax_epub::{Contributor, Identifier, MetadataEdit};
use parallax_types::{BookId, MarcRole};
use rusqlite::params;

use crate::book::json;
use crate::time::{edit_stamp, write_transaction};
use crate::{Book, Error, Library, MetadataField, MetadataOrigin, MetadataSources, Result};

impl Library {
    pub fn update(&mut self, id: BookId, edit: &MetadataEdit) -> Result<Book> {
        let tx = self.conn.unchecked_transaction()?;
        let current = self.book(id)?;
        let mut book = self.write_metadata(id, edit)?;
        for field in MetadataField::ALL {
            if field.locked_by_manual_edit(&current, &book) {
                book.metadata_origins.insert(field, MetadataOrigin::Manual);
            }
        }
        self.write_metadata_origins(&book)?;
        tx.commit()?;
        Ok(book)
    }

    /// Applies metadata from an import without marking it as edited by hand.
    pub fn update_from_import(&mut self, id: BookId, edit: &MetadataEdit) -> Result<Book> {
        let tx = write_transaction(&self.conn)?;
        let book = self.write_metadata(id, edit)?;
        tx.commit()?;
        Ok(book)
    }

    /// Applies an enrichment and its source in the same transaction.
    pub fn update_from_lookup(
        &mut self,
        expected: &Book,
        edit: &MetadataEdit,
        identifiers: &[Identifier],
        publisher: Option<&str>,
        description: Option<&str>,
        sources: &MetadataSources,
    ) -> Result<Book> {
        let tx = self.conn.unchecked_transaction()?;
        let id = expected.id;
        let current = self.book(id)?;
        if current != *expected {
            return Err(Error::MetadataChanged(id));
        }
        self.write_metadata(id, edit)?;
        let mut book = self.write_details(id, identifiers, publisher, description, None)?;
        for (&field, sources) in sources {
            if !sources.is_empty() && field.changed(&current, &book) {
                let mut sources = sources.clone();
                if field == MetadataField::Tags
                    && let Some(MetadataOrigin::Lookup(previous)) =
                        book.metadata_origins.get(&field)
                {
                    sources.extend(previous.iter().cloned());
                }
                // By name, as the ones this version doesn't know sort too.
                sources.sort_by(|a, b| a.as_str().cmp(b.as_str()));
                sources.dedup();
                book.metadata_origins
                    .insert(field, MetadataOrigin::Lookup(sources));
            }
        }
        self.write_metadata_origins(&book)?;
        tx.commit()?;
        Ok(book)
    }

    fn write_metadata_origins(&self, book: &Book) -> Result<()> {
        self.conn.execute(
            "UPDATE books SET metadata_origins = ?1 WHERE id = ?2",
            params![json(&book.metadata_origins), book.id],
        )?;
        Ok(())
    }

    fn write_metadata(&self, id: BookId, edit: &MetadataEdit) -> Result<Book> {
        let title = edit.title.trim();
        if title.is_empty() {
            return Err(Error::EmptyTitle);
        }
        let clean = |v: &[String]| -> Vec<String> {
            v.iter()
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .collect()
        };
        let opt = |s: &Option<String>| {
            s.as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        };
        let changed = self.conn.execute(
            "UPDATE books SET title = ?1, authors = ?2, series = ?3, series_index = ?4, tags = ?5, modified_at = ?6
             WHERE id = ?7",
            params![
                title,
                json(&clean(&edit.authors)),
                opt(&edit.series),
                opt(&edit.series).and(opt(&edit.series_index)),
                json(&clean(&edit.tags)),
                edit_stamp(&self.conn, id)?,
                id
            ],
        )?;
        if changed == 0 {
            return Err(Error::NotFound(id));
        }
        if let Some(contributors) = &edit.contributors {
            let clean: Vec<Contributor> = contributors
                .iter()
                .filter(|c| !c.name.trim().is_empty())
                .map(|c| Contributor {
                    name: c.name.trim().to_owned(),
                    role: match c.role.as_str().trim() {
                        "" => MarcRole::Contributor.into(),
                        r => r.to_lowercase().into(),
                    },
                })
                .collect();
            self.conn.execute(
                "UPDATE books SET contributors = ?1 WHERE id = ?2",
                params![json(&clean), id],
            )?;
        }
        self.book(id)
    }

    /// Replaces a book's tags without marking it edited, for tidying names
    /// (the Kobo doesn't show tags, so copies sent there stay current).
    pub fn retag(&mut self, id: BookId, tags: &[String]) -> Result<Book> {
        let changed = self.conn.execute(
            "UPDATE books SET tags = ?1 WHERE id = ?2",
            params![json(&tags), id],
        )?;
        if changed == 0 {
            return Err(Error::NotFound(id));
        }
        self.book(id)
    }

    /// Fills in what the library doesn't know yet: identifiers with a scheme
    /// it lacks, and an empty publisher, description or language. Nothing it
    /// already has is replaced.
    pub fn fill_details(
        &mut self,
        id: BookId,
        identifiers: &[Identifier],
        publisher: Option<&str>,
        description: Option<&str>,
        language: Option<&str>,
    ) -> Result<Book> {
        self.write_details(id, identifiers, publisher, description, language)
    }

    fn write_details(
        &self,
        id: BookId,
        identifiers: &[Identifier],
        publisher: Option<&str>,
        description: Option<&str>,
        language: Option<&str>,
    ) -> Result<Book> {
        let mut book = self.book(id)?;
        for new in identifiers {
            let Some(scheme) = new.scheme.as_deref() else {
                continue;
            };
            if book.identifier(&[scheme]).is_none() && !new.value.trim().is_empty() {
                book.identifiers.push(new.clone());
            }
        }
        let fill = |current: Option<String>, new: Option<&str>| {
            current.filter(|c| !c.trim().is_empty()).or_else(|| {
                new.map(str::trim)
                    .filter(|n| !n.is_empty())
                    .map(str::to_owned)
            })
        };
        self.conn.execute(
            "UPDATE books SET identifiers = ?1, publisher = ?2, description = ?3, language = ?4
             WHERE id = ?5",
            params![
                json(&book.identifiers),
                fill(book.publisher, publisher),
                fill(book.description, description),
                fill(book.language, language),
                id
            ],
        )?;
        self.book(id)
    }

    /// Puts the book's broken links and cover page right from now on, or goes
    /// back to the book as it was imported. Copies on devices count as out of
    /// date either way.
    pub fn set_repaired(&mut self, id: BookId, repaired: bool) -> Result<Book> {
        let tx = write_transaction(&self.conn)?;
        self.conn.execute(
            "UPDATE books SET repaired = ?1, modified_at = ?2 WHERE id = ?3 AND repaired != ?1",
            params![repaired, edit_stamp(&self.conn, id)?, id],
        )?;
        tx.commit()?;
        self.book(id)
    }
}
