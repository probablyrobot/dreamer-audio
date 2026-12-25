//! The rows of the references that are about parts.

use daudio_core::reference::{Kept, Reference, What};
use rusqlite::params;

use super::{Database, DbError};

impl Database {
    fn has_references(&self) -> Result<bool, DbError> {
        Ok(self.connection.query_row(
            "SELECT count(*) FROM sqlite_schema WHERE type = 'table' AND name = 'reference'",
            [],
            |row| row.get::<_, u32>(0),
        )? > 0)
    }

    /// Every reference about a part, by id and part. A row whose `what`
    /// or `kept` is no word of ours is read as the least it could be: an
    /// article, kept nowhere.
    pub fn references(&self) -> Result<Vec<Reference>, DbError> {
        if !self.has_references()? {
            return Ok(Vec::new());
        }
        let mut rows = self.connection.prepare(
            "SELECT id, part, what, address, title, fetched, hash, size, kept, file, taken \
             FROM reference ORDER BY id, part",
        )?;
        let rows = rows.query_map([], |row| {
            Ok(Reference {
                id: row.get(0)?,
                part: row.get(1)?,
                what: What::named(&row.get::<_, String>(2)?).unwrap_or(What::Article),
                address: row.get(3)?,
                title: row.get(4)?,
                fetched: row.get(5)?,
                hash: row.get(6)?,
                size: u64::try_from(row.get::<_, i64>(7)?).unwrap_or(0),
                kept: Kept::named(&row.get::<_, String>(8)?).unwrap_or(Kept::Nowhere),
                file: row.get(9)?,
                taken: row.get(10)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The text of a reference that is kept in the database.
    pub fn reference_text(&self, id: &str, part: &str) -> Result<Option<String>, DbError> {
        if !self.has_references()? {
            return Ok(None);
        }
        let mut rows = self.connection.prepare(
            "SELECT text FROM reference WHERE id = ?1 AND part = ?2 AND kept = 'database'",
        )?;
        let mut rows = rows.query(params![id, part])?;
        Ok(match rows.next()? {
            Some(row) => Some(row.get(0)?),
            None => None,
        })
    }

    /// Writes a reference about a part, in place of the one with its id
    /// for that part. Nothing is written for one that is the same.
    pub fn put_reference(&mut self, reference: &Reference, text: &str) -> Result<(), DbError> {
        let same = self.references()?.iter().any(|old| old == reference)
            && self
                .reference_text(&reference.id, &reference.part)?
                .unwrap_or_default()
                == text;
        if same {
            return Ok(());
        }
        self.connection.execute(
            "INSERT OR REPLACE INTO reference \
             (id, part, what, address, title, fetched, hash, size, kept, file, taken, text) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                reference.id,
                reference.part,
                reference.what.name(),
                reference.address,
                reference.title,
                reference.fetched,
                reference.hash,
                i64::try_from(reference.size).unwrap_or(i64::MAX),
                reference.kept.name(),
                reference.file,
                reference.taken,
                text,
            ],
        )?;
        Ok(())
    }

    /// Takes a reference about a part out. Whether it was there.
    pub fn remove_reference(&mut self, id: &str, part: &str) -> Result<bool, DbError> {
        if !self.has_references()? {
            return Ok(false);
        }
        Ok(self.connection.execute(
            "DELETE FROM reference WHERE id = ?1 AND part = ?2",
            params![id, part],
        )? > 0)
    }
}
