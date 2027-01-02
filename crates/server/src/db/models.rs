//! The models brought in from outside, one row each.

use daudio_core::models::{About, Library, Model, PSPICE, Trust};
use rusqlite::params;

use super::{Database, DbError};

fn words(text: &str) -> Vec<String> {
    text.split_whitespace().map(str::to_owned).collect()
}

/// A row of the models that is not a model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unread {
    pub name: String,
    pub text: String,
    /// Why it is not one.
    pub problem: String,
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
        Ok(self.models_read()?.0)
    }

    /// Every model that was brought in, by name, and every row that is
    /// not one. A database may be someone else's writing, and a model's
    /// text is given to the simulator: a row is a model only if its text
    /// reads as exactly the one device it is named for, with nothing
    /// before, between or after.
    pub fn models_read(&self) -> Result<(Vec<Model>, Vec<Unread>), DbError> {
        if !self.has_models()? {
            return Ok((Vec::new(), Vec::new()));
        }
        // A file from before a model had a dialect, opened only to be
        // read, has no such column: every model in it is ngspice's own.
        let dialect = if self.connection.query_row(
            "SELECT count(*) FROM pragma_table_info('model') WHERE name = 'dialect'",
            [],
            |row| row.get::<_, u32>(0),
        )? > 0
        {
            "dialect"
        } else {
            "''"
        };
        let mut rows = self.connection.prepare(&format!(
            "SELECT name, kinds, pins, trust, what, like, source, license, imported, note, text, \
             {dialect} FROM model ORDER BY name"
        ))?;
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
                    // Only the one other reading there is; anything
                    // else a database holds is ngspice's own.
                    dialect: if text(11)? == PSPICE {
                        PSPICE.to_owned()
                    } else {
                        String::new()
                    },
                },
                words(&text(2)?),
                text(10)?,
            ))
        })?;
        let mut models = Vec::new();
        let mut unread = Vec::new();
        for row in rows {
            let (name, about, pins, text) = row?;
            // The text is one model; what it is comes from reading it.
            let read = Library::parse(&text).and_then(|library| {
                let only = library.models().count() == 1;
                match library.get(&name) {
                    Some(model) if only && model.name == name && model.text == text => {
                        Ok(model.clone())
                    }
                    _ => Err("its text is not the one device it is named for".to_owned()),
                }
            });
            match read {
                Ok(mut model) => {
                    model.about = about;
                    model.pins = (!pins.is_empty()).then_some(pins);
                    models.push(model);
                }
                Err(problem) => unread.push(Unread {
                    name,
                    text,
                    problem,
                }),
            }
        }
        Ok((models, unread))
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
                 (name, kinds, pins, trust, what, like, source, license, imported, note, text, \
                 dialect) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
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
                    about.dialect,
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
