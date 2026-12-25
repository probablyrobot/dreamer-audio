//! The parts catalogue's rows.

use std::collections::BTreeMap;

use daudio_core::parts::{Part, key, seed};
use rusqlite::{Connection, params};

use super::{Database, DbError};

/// Writes the seed into a database that has just been given the tables.
pub(super) fn seed_into(connection: &Connection) -> Result<(), DbError> {
    let parts = seed();
    for part in &parts {
        write_row(connection, part)?;
        for (name, value) in &part.params {
            connection.execute(
                "INSERT INTO part_param (part, name, value) VALUES (?1, ?2, ?3)",
                params![part.id, name, value],
            )?;
        }
    }
    for part in &parts {
        for other in &part.alternates {
            pair(connection, &part.id, other)?;
        }
    }
    Ok(())
}

fn write_row(connection: &Connection, part: &Part) -> Result<(), DbError> {
    connection.execute(
        "INSERT OR REPLACE INTO part \
         (id, kind, manufacturer, number, model, datasheet, notes, source, added) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            part.id,
            part.kind,
            part.manufacturer,
            part.number,
            part.model,
            part.datasheet,
            part.notes,
            part.source,
            part.added,
        ],
    )?;
    Ok(())
}

/// Writes that two parts stand in for one another, once.
fn pair(connection: &Connection, one: &str, other: &str) -> Result<(), DbError> {
    let (first, second) = if key(one) < key(other) {
        (one, other)
    } else {
        (other, one)
    };
    connection.execute(
        "INSERT OR IGNORE INTO part_alternate (part, other) VALUES (?1, ?2)",
        params![first, second],
    )?;
    Ok(())
}

impl Database {
    fn has_parts(&self) -> Result<bool, DbError> {
        Ok(self.connection.query_row(
            "SELECT count(*) FROM sqlite_schema WHERE type = 'table' AND name = 'part'",
            [],
            |row| row.get::<_, u32>(0),
        )? > 0)
    }

    /// Every part, by id; `None` for a database from before there were
    /// parts, which only the backend brings up to date.
    pub fn parts(&self) -> Result<Option<Vec<Part>>, DbError> {
        if !self.has_parts()? {
            return Ok(None);
        }
        let mut rows = self.connection.prepare(
            "SELECT id, kind, manufacturer, number, model, datasheet, notes, source, added \
             FROM part ORDER BY id",
        )?;
        let mut parts: Vec<Part> = rows
            .query_map([], |row| {
                Ok(Part {
                    id: row.get(0)?,
                    kind: row.get(1)?,
                    manufacturer: row.get(2)?,
                    number: row.get(3)?,
                    model: row.get(4)?,
                    datasheet: row.get(5)?,
                    notes: row.get(6)?,
                    source: row.get(7)?,
                    added: row.get(8)?,
                    params: BTreeMap::new(),
                    alternates: Vec::new(),
                })
            })?
            .collect::<Result<_, _>>()?;
        let at: BTreeMap<String, usize> = parts
            .iter()
            .enumerate()
            .map(|(at, part)| (key(&part.id), at))
            .collect();

        let mut rows = self
            .connection
            .prepare("SELECT part, name, value FROM part_param ORDER BY part, name")?;
        let rows = rows.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        for row in rows {
            let (part, name, value) = row?;
            if let Some(&at) = at.get(&key(&part)) {
                parts[at].params.insert(name, value);
            }
        }

        let mut rows = self
            .connection
            .prepare("SELECT part, other FROM part_alternate ORDER BY part, other")?;
        let rows = rows.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for row in rows {
            let (one, other) = row?;
            let (Some(&one), Some(&other)) = (at.get(&key(&one)), at.get(&key(&other))) else {
                continue;
            };
            // Each is the other's, under the id the other is kept by.
            let (first, second) = (parts[one].id.clone(), parts[other].id.clone());
            parts[one].alternates.push(second);
            parts[other].alternates.push(first);
        }
        for part in &mut parts {
            part.alternates.sort_by_key(|id| key(id));
            part.alternates.dedup_by_key(|id| key(id));
        }
        Ok(Some(parts))
    }

    /// Writes a part as it is given: its row, its parameters and the
    /// parts it stands in for, which must be there. One that is there
    /// already is replaced, and only the rows that differ are written;
    /// nothing is for one that is the same.
    pub fn put_part(&mut self, part: &Part) -> Result<(), DbError> {
        let had = self
            .parts()?
            .unwrap_or_default()
            .into_iter()
            .find(|old| key(&old.id) == key(&part.id));
        if had.as_ref() == Some(part) {
            return Ok(());
        }
        let transaction = self.connection.transaction()?;
        let same_row = had.as_ref().is_some_and(|old| {
            Part {
                params: BTreeMap::new(),
                alternates: Vec::new(),
                ..old.clone()
            } == Part {
                params: BTreeMap::new(),
                alternates: Vec::new(),
                ..part.clone()
            }
        });
        if !same_row {
            // In place, so that what points at it stays.
            let changed = transaction.execute(
                "UPDATE part SET kind = ?2, manufacturer = ?3, number = ?4, model = ?5, \
                 datasheet = ?6, notes = ?7, source = ?8, added = ?9 WHERE id = ?1",
                params![
                    part.id,
                    part.kind,
                    part.manufacturer,
                    part.number,
                    part.model,
                    part.datasheet,
                    part.notes,
                    part.source,
                    part.added,
                ],
            )?;
            if changed == 0 {
                write_row(&transaction, part)?;
            }
        }
        let none = BTreeMap::new();
        let old = had.as_ref().map_or(&none, |old| &old.params);
        for name in old.keys().filter(|name| !part.params.contains_key(*name)) {
            transaction.execute(
                "DELETE FROM part_param WHERE part = ?1 AND name = ?2",
                params![part.id, name],
            )?;
        }
        for (name, value) in &part.params {
            if old.get(name) != Some(value) {
                transaction.execute(
                    "INSERT OR REPLACE INTO part_param (part, name, value) VALUES (?1, ?2, ?3)",
                    params![part.id, name, value],
                )?;
            }
        }
        let old: Vec<String> = had.map(|old| old.alternates).unwrap_or_default();
        let has = |list: &[String], id: &str| list.iter().any(|other| key(other) == key(id));
        for gone in old.iter().filter(|other| !has(&part.alternates, other)) {
            transaction.execute(
                "DELETE FROM part_alternate WHERE (part = ?1 AND other = ?2) \
                 OR (part = ?2 AND other = ?1)",
                params![part.id, gone],
            )?;
        }
        for new in part.alternates.iter().filter(|other| !has(&old, other)) {
            pair(&transaction, &part.id, new)?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// Takes a part out, with its parameters and its place among other
    /// parts' alternates. Whether it was there.
    pub fn remove_part(&mut self, id: &str) -> Result<bool, DbError> {
        if !self.has_parts()? {
            return Ok(false);
        }
        let transaction = self.connection.transaction()?;
        // Said outright, and not left to the foreign keys: a database
        // opened by something that has them off loses the same rows.
        transaction.execute(
            "DELETE FROM part_alternate WHERE part = ?1 OR other = ?1",
            params![id],
        )?;
        transaction.execute("DELETE FROM part_param WHERE part = ?1", params![id])?;
        let removed = transaction.execute("DELETE FROM part WHERE id = ?1", params![id])? > 0;
        transaction.commit()?;
        Ok(removed)
    }
}
