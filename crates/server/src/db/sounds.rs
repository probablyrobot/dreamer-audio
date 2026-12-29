//! The rows of the sound library.

use daudio_core::circuit::Termination;
use daudio_core::sound::Sound;
use rusqlite::params;

use super::{Database, DbError};

impl Database {
    fn has_sounds(&self) -> Result<bool, DbError> {
        Ok(self.connection.query_row(
            "SELECT count(*) FROM sqlite_schema WHERE type = 'table' AND name = 'sound'",
            [],
            |row| row.get::<_, u32>(0),
        )? > 0)
    }

    /// Every sound of the library, by name, as its row has it. Whoever
    /// uses one checks it first (`Sound::problems`).
    pub fn sounds(&self) -> Result<Vec<Sound>, DbError> {
        if !self.has_sounds()? {
            return Ok(Vec::new());
        }
        let mut rows = self.connection.prepare(
            "SELECT name, instrument, capture, full_scale, source_kind, source_resistance, \
             source_inductance, source_capacitance, seconds, rate, channels, origin, licence, \
             by, added, hash, size, file, note FROM sound ORDER BY name",
        )?;
        let given = |text: String| (!text.is_empty()).then_some(text);
        let rows = rows.query_map([], |row| {
            let kind: String = row.get(4)?;
            Ok(Sound {
                name: row.get(0)?,
                instrument: row.get(1)?,
                capture: row.get(2)?,
                full_scale: row.get(3)?,
                source: if kind.is_empty() {
                    None
                } else {
                    Some(Termination {
                        kind,
                        resistance: given(row.get(5)?),
                        inductance: given(row.get(6)?),
                        capacitance: given(row.get(7)?),
                        ..Termination::default()
                    })
                },
                seconds: row.get(8)?,
                rate: row.get(9)?,
                channels: row.get(10)?,
                from: row.get(11)?,
                licence: row.get(12)?,
                by: row.get(13)?,
                added: row.get(14)?,
                hash: row.get(15)?,
                size: u64::try_from(row.get::<_, i64>(16)?).unwrap_or(0),
                file: row.get(17)?,
                note: row.get(18)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Writes a sound's record, in place of the one of its name. Nothing
    /// is written for one that is the same.
    pub fn put_sound(&mut self, sound: &Sound) -> Result<(), DbError> {
        if self.sounds()?.iter().any(|old| old == sound) {
            return Ok(());
        }
        let source = sound.source.as_ref();
        let of = |value: Option<&Option<String>>| value.cloned().flatten().unwrap_or_default();
        self.connection.execute(
            "INSERT OR REPLACE INTO sound (name, instrument, capture, full_scale, source_kind, \
             source_resistance, source_inductance, source_capacitance, seconds, rate, channels, \
             origin, licence, by, added, hash, size, file, note) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, \
             ?18, ?19)",
            params![
                sound.name,
                sound.instrument,
                sound.capture,
                sound.full_scale,
                source.map(|source| source.kind.clone()).unwrap_or_default(),
                of(source.map(|source| &source.resistance)),
                of(source.map(|source| &source.inductance)),
                of(source.map(|source| &source.capacitance)),
                sound.seconds,
                sound.rate,
                sound.channels,
                sound.from,
                sound.licence,
                sound.by,
                sound.added,
                sound.hash,
                i64::try_from(sound.size).unwrap_or(i64::MAX),
                sound.file,
                sound.note,
            ],
        )?;
        Ok(())
    }

    /// Takes a sound's record out. Whether it was there.
    pub fn remove_sound(&mut self, name: &str) -> Result<bool, DbError> {
        if !self.has_sounds()? {
            return Ok(false);
        }
        Ok(self
            .connection
            .execute("DELETE FROM sound WHERE name = ?1", params![name])?
            > 0)
    }
}
