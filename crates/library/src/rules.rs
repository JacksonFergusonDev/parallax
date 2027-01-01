//! Automatic grouping rules, stored with the library. Planning and applying
//! them against a device lives in `parallax-core`.

use parallax_types::{int_id, text_enum};
use rusqlite::params;
use serde::{Deserialize, Serialize};

use crate::{Error, Library, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum RuleKind {
    /// One collection per series.
    Series,
    /// One collection per tag.
    Tag,
    /// One collection per author.
    Author,
    /// One collection per genre (tags that are genres, under their standard
    /// names, or the genre folder a book sits in on the Kobo).
    Genre,
}

text_enum!(RuleKind {
    Series = "series",
    Tag = "tag",
    Author = "author",
    Genre = "genre",
});

int_id! {
    /// A grouping rule.
    RuleId
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct Rule {
    pub id: RuleId,
    pub kind: RuleKind,
    pub enabled: bool,
    /// Only make a collection once at least this many books share the value.
    pub min_books: usize,
    /// Prepended to collection names, e.g. "Series: ".
    pub prefix: String,
}

/// What a rule does, to add one or change one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct RuleDraft {
    pub kind: RuleKind,
    pub enabled: bool,
    /// See [`Rule::min_books`]. At least 1.
    pub min_books: usize,
    pub prefix: String,
}

impl Library {
    pub fn rules(&self) -> Result<Vec<Rule>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, kind, enabled, min_books, prefix FROM rules ORDER BY id")?;
        let rules = stmt
            .query_map([], |r| {
                Ok((
                    r.get(0)?,
                    r.get::<_, String>(1)?,
                    r.get(2)?,
                    r.get::<_, i64>(3)?,
                    r.get(4)?,
                ))
            })?
            .filter_map(|row| {
                let (id, kind, enabled, min_books, prefix) = row.ok()?;
                Some(Rule {
                    id,
                    kind: RuleKind::parse(&kind)?,
                    enabled,
                    min_books: usize::try_from(min_books).unwrap_or(1).max(1),
                    prefix,
                })
            })
            .collect();
        Ok(rules)
    }

    /// Adds a rule, or with `id` changes that one.
    pub fn save_rule(&self, id: Option<RuleId>, rule: &RuleDraft) -> Result<Rule> {
        let min_books = rule.min_books.max(1);
        let id = if let Some(id) = id {
            let changed = self.conn.execute(
                "UPDATE rules SET kind = ?2, enabled = ?3, min_books = ?4, prefix = ?5 WHERE id = ?1",
                params![id, rule.kind, rule.enabled, min_books, rule.prefix],
            )?;
            if changed == 0 {
                return Err(Error::RuleNotFound(id));
            }
            id
        } else {
            self.conn.execute(
                "INSERT INTO rules (kind, enabled, min_books, prefix) VALUES (?1, ?2, ?3, ?4)",
                params![rule.kind, rule.enabled, min_books, rule.prefix],
            )?;
            RuleId::new(self.conn.last_insert_rowid())
        };
        Ok(Rule {
            id,
            kind: rule.kind,
            enabled: rule.enabled,
            min_books,
            prefix: rule.prefix.clone(),
        })
    }

    pub fn delete_rule(&self, id: RuleId) -> Result<()> {
        self.conn.execute("DELETE FROM rules WHERE id = ?1", [id])?;
        Ok(())
    }
}
