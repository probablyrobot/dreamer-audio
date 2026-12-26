//! The rows of what was measured.

use daudio_core::ProjectPath;
use daudio_core::measure::{Conditions, Measured, Measurement};
use rusqlite::{OptionalExtension as _, params};

use super::{Database, DbError};

impl Database {
    fn has_measurements(&self) -> Result<bool, DbError> {
        Ok(self.connection.query_row(
            "SELECT count(*) FROM sqlite_schema WHERE type = 'table' AND name = 'measured'",
            [],
            |row| row.get::<_, u32>(0),
        )? > 0)
    }

    /// Everything kept for a project, the oldest first. A row whose
    /// conditions do not read is left out.
    pub fn measurements(&self, project: &ProjectPath) -> Result<Vec<Measurement>, DbError> {
        if !self.has_measurements()? {
            return Ok(Vec::new());
        }
        let name = project.to_string();
        let mut sets = self.connection.prepare(
            "SELECT serial, circuit, conditions, revision, changed, day FROM measured \
             WHERE project = ?1 ORDER BY serial",
        )?;
        let sets = sets
            .query_map([&name], |row| {
                Ok((
                    row.get::<_, u32>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, bool>(4)?,
                    row.get::<_, String>(5)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let mut values = self.connection.prepare(
            "SELECT quantity, value, unit, note FROM measurement \
             WHERE project = ?1 AND serial = ?2 ORDER BY place, quantity",
        )?;
        let mut found = Vec::new();
        for (serial, circuit, conditions, revision, changed, day) in sets {
            let Ok(conditions) = serde_json::from_str::<Conditions>(&conditions) else {
                continue;
            };
            let values = values
                .query_map(params![name, serial], |row| {
                    Ok(Measured {
                        quantity: row.get(0)?,
                        value: row.get(1)?,
                        unit: row.get(2)?,
                        note: row.get(3)?,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            found.push(Measurement {
                project: project.clone(),
                serial: Some(serial),
                circuit,
                revision,
                changed,
                day,
                conditions,
                values,
                missing: Vec::new(),
            });
        }
        Ok(found)
    }

    /// Keeps a measurement and gives its place in the project's history.
    ///
    /// The same circuit under the same conditions is the same entry: its
    /// numbers are added to and brought up to date, and what is there
    /// already as it is is not written again. An entry that was made on
    /// a circuit not yet committed takes the commit that now has it.
    pub fn put_measurement(&mut self, measurement: &Measurement) -> Result<u32, DbError> {
        let project = measurement.project.to_string();
        let conditions = measurement.conditions.key();
        let transaction = self.connection.transaction()?;
        let had: Option<(u32, String, bool)> = transaction
            .query_row(
                "SELECT serial, revision, changed FROM measured \
                 WHERE project = ?1 AND circuit = ?2 AND conditions = ?3",
                params![project, measurement.circuit, conditions],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        let serial = match had {
            Some((serial, revision, changed)) => {
                let settled = !measurement.changed && !measurement.revision.is_empty();
                if (changed || revision.is_empty())
                    && settled
                    && (changed || revision != measurement.revision)
                {
                    // Every entry made on this circuit before it was
                    // committed, under whatever conditions.
                    transaction.execute(
                        "UPDATE measured SET revision = ?3, changed = 0 \
                         WHERE project = ?1 AND circuit = ?2 AND (changed = 1 OR revision = '')",
                        params![project, measurement.circuit, measurement.revision],
                    )?;
                }
                serial
            }
            None => {
                let serial: u32 = transaction.query_row(
                    "SELECT coalesce(max(serial), 0) + 1 FROM measured WHERE project = ?1",
                    [&project],
                    |row| row.get(0),
                )?;
                transaction.execute(
                    "INSERT INTO measured (project, serial, circuit, conditions, revision, \
                     changed, day) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![
                        project,
                        serial,
                        measurement.circuit,
                        conditions,
                        measurement.revision,
                        measurement.changed,
                        measurement.day
                    ],
                )?;
                serial
            }
        };
        for value in &measurement.values {
            let place = daudio_core::measure::QUANTITIES
                .iter()
                .position(|quantity| Some(quantity.name) == value.quantity.split('.').next())
                .unwrap_or(daudio_core::measure::QUANTITIES.len()) as u32;
            let same: bool = transaction
                .query_row(
                    "SELECT value = ?4 AND unit = ?5 AND note = ?6 AND place = ?7 \
                     FROM measurement WHERE project = ?1 AND serial = ?2 AND quantity = ?3",
                    params![
                        project,
                        serial,
                        value.quantity,
                        value.value,
                        value.unit,
                        value.note,
                        place
                    ],
                    |row| row.get(0),
                )
                .optional()?
                .unwrap_or(false);
            if !same {
                transaction.execute(
                    "INSERT OR REPLACE INTO measurement (project, serial, quantity, place, \
                     value, unit, note) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![
                        project,
                        serial,
                        value.quantity,
                        place,
                        value.value,
                        value.unit,
                        value.note
                    ],
                )?;
            }
        }
        transaction.commit()?;
        Ok(serial)
    }

    /// Gives the measurements of a project, and of every project under
    /// it, to where it was moved. Nothing is written where there are
    /// none.
    pub fn move_measurements(
        &mut self,
        from: &ProjectPath,
        to: &ProjectPath,
    ) -> Result<(), DbError> {
        if !self.has_measurements()? {
            return Ok(());
        }
        let (from, to) = (from.to_string(), to.to_string());
        let under = format!("{from}/");
        let names: Vec<String> = {
            let mut rows = self
                .connection
                .prepare("SELECT DISTINCT project FROM measured ORDER BY project")?;
            rows.query_map([], |row| row.get::<_, String>(0))?
                .collect::<Result<_, _>>()?
        };
        let transaction = self.connection.transaction()?;
        transaction.pragma_update(None, "defer_foreign_keys", true)?;
        for name in names {
            let moved = if name == from {
                to.clone()
            } else if let Some(rest) = name.strip_prefix(&under) {
                format!("{to}/{rest}")
            } else {
                continue;
            };
            // Onto a path that has a history of its own nothing is moved:
            // the two would be one, and neither says that.
            let taken: u32 = transaction.query_row(
                "SELECT count(*) FROM measured WHERE project = ?1",
                [&moved],
                |row| row.get(0),
            )?;
            if taken > 0 {
                continue;
            }
            transaction.execute(
                "UPDATE measurement SET project = ?2 WHERE project = ?1",
                params![name, moved],
            )?;
            transaction.execute(
                "UPDATE measured SET project = ?2 WHERE project = ?1",
                params![name, moved],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }
}
