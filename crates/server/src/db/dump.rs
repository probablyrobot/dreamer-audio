//! The database as text, for `git diff`: the same rows always give the
//! same text, in the same order.

use std::fmt::Write as _;

use rusqlite::types::ValueRef;

use super::{Database, DbError};

/// FTS5's own tables behind `search`. Their rows are its internals; the
/// text they index is shown as the rows of `search` itself.
fn internal(table: &str) -> bool {
    table.starts_with("search_")
}

impl Database {
    /// Every table with its definition and its rows, in the order of their
    /// first columns.
    pub fn dump(&self) -> Result<String, DbError> {
        let mut out = String::new();
        writeln!(
            out,
            "-- dreamer-audio database, schema {}",
            self.schema_version()?
        )
        .ok();

        let mut tables = self.connection.prepare(
            "SELECT name, sql FROM sqlite_schema \
             WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
        )?;
        let tables: Vec<(String, String)> = tables
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<Result<_, _>>()?;
        for (table, sql) in tables {
            if internal(&table) {
                continue;
            }
            writeln!(out, "\n{sql};").ok();
            let mut rows = self
                .connection
                .prepare(&format!("SELECT * FROM \"{table}\" ORDER BY 1, 2"))
                .or_else(|_| {
                    self.connection
                        .prepare(&format!("SELECT * FROM \"{table}\" ORDER BY 1"))
                })?;
            let columns = rows.column_count();
            let mut rows = rows.query([])?;
            while let Some(row) = rows.next()? {
                let values: Vec<String> = (0..columns)
                    .map(|column| row.get_ref(column).map(literal))
                    .collect::<Result<_, _>>()?;
                writeln!(
                    out,
                    "INSERT INTO \"{table}\" VALUES({});",
                    values.join(", ")
                )
                .ok();
            }
        }
        Ok(out)
    }
}

/// A value as an SQL literal.
fn literal(value: ValueRef<'_>) -> String {
    match value {
        ValueRef::Null => "NULL".to_owned(),
        ValueRef::Integer(number) => number.to_string(),
        ValueRef::Real(number) => format!("{number:?}"),
        ValueRef::Text(text) => {
            let text = String::from_utf8_lossy(text);
            // Line breaks are written as escapes inside the literal's
            // concatenation, so one row stays one line of the diff.
            let quoted = text.replace('\'', "''");
            if quoted.contains(['\n', '\r']) {
                let parts: Vec<String> = quoted
                    .split('\n')
                    .map(|part| format!("'{}'", part.replace('\r', "' || char(13) || '")))
                    .collect();
                parts.join(" || char(10) || ")
            } else {
                format!("'{quoted}'")
            }
        }
        ValueRef::Blob(bytes) => {
            let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
            format!("X'{hex}'")
        }
    }
}
