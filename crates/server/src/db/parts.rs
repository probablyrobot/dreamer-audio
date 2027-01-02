//! The parts catalogue's rows.

use std::collections::BTreeMap;

use daudio_core::parts::{FigureFrom, Part, key, seed};
use daudio_core::reduced::Reduced;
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
        write_from(connection, part)?;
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

/// Writes whose each of a part's parameters is.
fn write_from(connection: &Connection, part: &Part) -> Result<(), DbError> {
    for (name, from) in &part.from {
        connection.execute(
            "INSERT OR REPLACE INTO part_param_from (part, name, whose, address, day, at, point) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                part.id,
                name,
                from.whose,
                from.address,
                from.day,
                from.at,
                from.point
            ],
        )?;
    }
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
        self.has_table("part")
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
                    live: None,
                    from: BTreeMap::new(),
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
        // A database from before a figure said whose it is has none.
        if self.has_table("part_param_from")? {
            let mut rows = self.connection.prepare(
                "SELECT part, name, whose, address, day, at, point FROM part_param_from \
                 ORDER BY part, name",
            )?;
            let rows = rows.query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    FigureFrom {
                        whose: row.get(2)?,
                        address: row.get(3)?,
                        day: row.get(4)?,
                        at: row.get(5)?,
                        point: row.get(6)?,
                    },
                ))
            })?;
            for row in rows {
                let (part, name, from) = row?;
                if let Some(&at) = at.get(&key(&part)) {
                    parts[at].from.insert(name, from);
                }
            }
        }
        // A database from before there were live figures has none.
        if self.has_table("part_live")? {
            let mut rows = self.connection.prepare(
                "SELECT part, device, how, of_model, source, license, day, error, note \
                 FROM part_live ORDER BY part",
            )?;
            let rows = rows.query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    Reduced {
                        device: row.get(1)?,
                        how: row.get(2)?,
                        of: row.get(3)?,
                        source: row.get(4)?,
                        license: row.get(5)?,
                        day: row.get(6)?,
                        error: row.get(7)?,
                        note: row.get(8)?,
                        params: BTreeMap::new(),
                    },
                ))
            })?;
            for row in rows {
                let (part, live) = row?;
                if let Some(&at) = at.get(&key(&part)) {
                    parts[at].live = Some(live);
                }
            }
            let mut rows = self
                .connection
                .prepare("SELECT part, name, value FROM part_live_param ORDER BY part, name")?;
            let rows = rows.query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?;
            for row in rows {
                let (part, name, value) = row?;
                if let Some(live) = at.get(&key(&part)).and_then(|at| parts[*at].live.as_mut()) {
                    live.params.insert(name, value);
                }
            }
            // One that does not read back as a record is not one: a card
            // is made of it.
            for part in &mut parts {
                if part
                    .live
                    .as_ref()
                    .is_some_and(|live| !live.problems().is_empty())
                {
                    part.live = None;
                }
            }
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
                live: None,
                ..old.clone()
            } == Part {
                params: BTreeMap::new(),
                alternates: Vec::new(),
                live: None,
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
        if had.as_ref().map(|old| &old.from) != Some(&part.from) {
            transaction.execute(
                "DELETE FROM part_param_from WHERE part = ?1",
                params![part.id],
            )?;
            write_from(&transaction, part)?;
        }
        let was = had.as_ref().and_then(|old| old.live.as_ref());
        if was != part.live.as_ref() {
            transaction.execute(
                "DELETE FROM part_live_param WHERE part = ?1",
                params![part.id],
            )?;
            transaction.execute("DELETE FROM part_live WHERE part = ?1", params![part.id])?;
            if let Some(live) = &part.live {
                transaction.execute(
                    "INSERT INTO part_live \
                     (part, device, how, of_model, source, license, day, error, note) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    params![
                        part.id,
                        live.device,
                        live.how,
                        live.of,
                        live.source,
                        live.license,
                        live.day,
                        live.error,
                        live.note,
                    ],
                )?;
                for (name, value) in &live.params {
                    transaction.execute(
                        "INSERT INTO part_live_param (part, name, value) VALUES (?1, ?2, ?3)",
                        params![part.id, name, value],
                    )?;
                }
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
        transaction.execute("DELETE FROM part_param_from WHERE part = ?1", params![id])?;
        transaction.execute("DELETE FROM part_live_param WHERE part = ?1", params![id])?;
        transaction.execute("DELETE FROM part_live WHERE part = ?1", params![id])?;
        let removed = transaction.execute("DELETE FROM part WHERE id = ?1", params![id])? > 0;
        transaction.commit()?;
        Ok(removed)
    }
}
