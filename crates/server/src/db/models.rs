//! The models brought in from outside, one row each.

use daudio_core::models::{About, Library, Model, Trust};
use rusqlite::params;

use super::{Database, DbError};

fn words(text: &str) -> Vec<String> {
    text.split_whitespace().map(str::to_owned).collect()
}

impl Database {
    /// Whether this file has the table yet: one opened to be read only
    /// may be from before it.
    fn has_models(&self) -> Result<bool, DbError> {
        Ok(self.connection.query_row(
            "SELECT count(*) FROM sqlite_schema WHERE type = 'table' AND name = 'model'",
            [],
            |row| row.get::<_, u32>(0),
        )? > 0)
    }

    /// Every model that was brought in, by name.
    pub fn models(&self) -> Result<Vec<Model>, DbError> {
        if !self.has_models()? {
            return Ok(Vec::new());
        }
        let mut rows = self.connection.prepare(
            "SELECT name, kinds, pins, trust, what, like, source, license, imported, note, text \
             FROM model ORDER BY name",
        )?;
        let rows = rows.query_map([], |row| {
            let text = |column: usize| row.get::<_, String>(column);
            Ok((
                text(0)?,
                About {
                    kinds: words(&text(1)?),
                    trust: Trust::named(&text(3)?).unwrap_or_default(),
                    what: text(4)?,
                    like: words(&text(5)?),
                    source: text(6)?,
                    license: text(7)?,
                    imported: text(8)?,
                    note: text(9)?,
                    shipped: false,
                },
                words(&text(2)?),
                text(10)?,
            ))
        })?;
        let mut models = Vec::new();
        for row in rows {
            let (name, about, pins, text) = row?;
            // The text is one model; what it is comes from reading it.
            let Some(mut model) = Library::parse(&text)
                .ok()
                .and_then(|library| library.get(&name).cloned())
            else {
                continue;
            };
            model.about = about;
            model.pins = (!pins.is_empty()).then_some(pins);
            models.push(model);
        }
        Ok(models)
    }

    /// Writes these models, all or none. One that is there already is
    /// replaced; nothing is written for one that is the same.
    pub fn put_models(&mut self, models: &[Model]) -> Result<(), DbError> {
        let had = self.models()?;
        let transaction = self.connection.transaction()?;
        for model in models {
            if had.iter().any(|old| old == model) {
                continue;
            }
            let about = &model.about;
            transaction.execute(
                "INSERT OR REPLACE INTO model \
                 (name, kinds, pins, trust, what, like, source, license, imported, note, text) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    model.name,
                    about.kinds.join(" "),
                    model.pins.as_deref().unwrap_or_default().join(" "),
                    about.trust.name(),
                    about.what,
                    about.like.join(" "),
                    about.source,
                    about.license,
                    about.imported,
                    about.note,
                    model.text,
                ],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// Takes a model out. Whether it was there.
    pub fn remove_model(&mut self, name: &str) -> Result<bool, DbError> {
        Ok(self
            .connection
            .execute("DELETE FROM model WHERE name = ?1", params![name])?
            > 0)
    }
}
