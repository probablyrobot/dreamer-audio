//! The units that were built, as rows.

use std::collections::BTreeMap;

use daudio_core::build::Unit;
use rusqlite::params;

use super::{Database, DbError};

impl Database {
    fn has_units(&self) -> Result<bool, DbError> {
        Ok(self.connection.query_row(
            "SELECT count(*) FROM sqlite_schema WHERE type = 'table' AND name = 'unit'",
            [],
            |row| row.get::<_, u32>(0),
        )? > 0)
    }

    /// The units built of a project, by serial number.
    pub fn units(&self, project: &str) -> Result<Vec<Unit>, DbError> {
        // A database from before there were units, opened only to be
        // read, has none.
        if !self.has_units()? {
            return Ok(Vec::new());
        }
        let mut units: Vec<Unit> = self
            .connection
            .prepare(
                "SELECT serial, built, plan, result, note FROM unit WHERE project = ?1 \
                 ORDER BY serial",
            )?
            .query_map([project], |row| {
                Ok(Unit {
                    serial: row.get(0)?,
                    built: row.get(1)?,
                    of: row.get(2)?,
                    result: row.get(3)?,
                    note: row.get(4)?,
                    readings: BTreeMap::new(),
                })
            })?
            .collect::<Result<_, _>>()?;
        let mut readings = self.connection.prepare(
            "SELECT name, value FROM unit_reading WHERE project = ?1 AND serial = ?2 ORDER BY name",
        )?;
        for unit in &mut units {
            unit.readings = readings
                .query_map(params![project, unit.serial], |row| {
                    Ok((row.get(0)?, row.get(1)?))
                })?
                .collect::<Result<_, _>>()?;
        }
        Ok(units)
    }

    /// Writes a unit's record, in place of the one of its serial number.
    /// Whether anything was written: the same record again is not.
    pub fn put_unit(&mut self, project: &str, unit: &Unit) -> Result<bool, DbError> {
        if self.units(project)?.iter().any(|had| had == unit) {
            return Ok(false);
        }
        let change = self.connection.transaction()?;
        change.execute(
            "DELETE FROM unit WHERE project = ?1 AND serial = ?2",
            params![project, unit.serial],
        )?;
        change.execute(
            "INSERT INTO unit (project, serial, built, plan, result, note) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                project,
                unit.serial,
                unit.built,
                unit.of,
                unit.result,
                unit.note
            ],
        )?;
        for (name, value) in &unit.readings {
            change.execute(
                "INSERT INTO unit_reading (project, serial, name, value) VALUES (?1, ?2, ?3, ?4)",
                params![project, unit.serial, name, value],
            )?;
        }
        change.commit()?;
        Ok(true)
    }
}
