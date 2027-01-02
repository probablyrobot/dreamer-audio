//! `bench.sqlite`: the one database of a projects repository.
//!
//! It is versioned with the projects, so it is kept quiet: the rollback
//! journal (no `-wal` or `-shm` beside it, and no journal between
//! transactions), nothing written on open unless the schema is behind, and
//! no columns that change by being read. An unchanged library is an
//! unchanged file.

mod buying;
mod dump;
mod measurements;
mod models;
mod parts;
mod refs;
mod search;
mod sounds;
mod units;

use std::fmt;
use std::path::Path;

use rusqlite::{Connection, OpenFlags};

pub use search::{Hit, SearchSource};

/// The migrations, in order. Migration `n` (from 1) takes the schema from
/// version `n - 1` to `n`; the version is SQLite's `user_version`. Never
/// change one that has shipped: add another.
const MIGRATIONS: [&str; 11] = [
    include_str!("migrations/0001-search.sql"),
    include_str!("migrations/0002-models.sql"),
    include_str!("migrations/0003-parts.sql"),
    include_str!("migrations/0004-references.sql"),
    include_str!("migrations/0005-sounds.sql"),
    include_str!("migrations/0006-measurements.sql"),
    include_str!("migrations/0007-buying.sql"),
    include_str!("migrations/0008-units.sql"),
    include_str!("migrations/0009-live.sql"),
    include_str!("migrations/0010-model-dialect.sql"),
    include_str!("migrations/0011-part-param-from.sql"),
];

/// The schema version that brought the parts catalogue. A database that
/// comes to it from below is given the seed, once: after that its parts
/// are the user's, and one they removed stays removed.
const PARTS_SINCE: u32 = 3;

/// The schema version that brought the sellers. A database that comes to
/// it from below is given the ones that come with the app, once.
const SELLERS_SINCE: u32 = 7;

/// `dAud`, in the file's header: this is a dreamer-audio database.
const APPLICATION_ID: i32 = 0x6441_7564;

#[derive(Debug)]
pub enum DbError {
    /// The file was written by a newer version of the app.
    Newer {
        found: u32,
        supported: u32,
    },
    /// It is an SQLite file of something else.
    NotOurs,
    Sqlite(rusqlite::Error),
}

impl fmt::Display for DbError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Newer { found, supported } => write!(
                f,
                "the database was written by a newer dreamer-audio (schema {found}; this \
                 one reads up to {supported}). Update dreamer-audio."
            ),
            Self::NotOurs => write!(f, "the file is a database, but not a dreamer-audio one"),
            Self::Sqlite(error) => write!(f, "database: {error}"),
        }
    }
}

impl std::error::Error for DbError {}

impl From<rusqlite::Error> for DbError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Sqlite(error)
    }
}

/// An open database. There is one writer: the backend.
pub struct Database {
    connection: Connection,
}

impl Database {
    /// The schema version this build writes.
    pub const SCHEMA: u32 = MIGRATIONS.len() as u32;

    /// Opens the database, making it if it is not there, and brings its
    /// schema up to date. Writes nothing when it already is.
    pub fn open(path: &Path) -> Result<Self, DbError> {
        let mut connection = Connection::open(path)?;
        let version = Self::check(&connection)?;
        // The rollback journal: nothing is left beside the file. A new
        // file is in this mode already, and asking for it writes nothing.
        let mode: String = connection.query_row("PRAGMA journal_mode", [], |row| row.get(0))?;
        if mode != "delete" {
            connection.query_row("PRAGMA journal_mode = DELETE", [], |_| Ok(()))?;
        }
        connection.pragma_update(None, "foreign_keys", true)?;

        if version < Self::SCHEMA {
            let transaction = connection.transaction()?;
            if version == 0 {
                transaction.pragma_update(None, "application_id", APPLICATION_ID)?;
            }
            for migration in &MIGRATIONS[version as usize..] {
                transaction.execute_batch(migration)?;
            }
            if version < PARTS_SINCE {
                parts::seed_into(&transaction)?;
            }
            if version < SELLERS_SINCE {
                buying::seed_into(&transaction)?;
            }
            transaction.pragma_update(None, "user_version", Self::SCHEMA)?;
            transaction.commit()?;
        }
        Ok(Self { connection })
    }

    /// Opens a database to read it only, as `git diff` does through the
    /// dump. Nothing is created, migrated or written.
    pub fn open_read_only(path: &Path) -> Result<Self, DbError> {
        let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        Self::check(&connection)?;
        Ok(Self { connection })
    }

    /// The schema version of the file, refusing one that is not ours or
    /// is from a newer app.
    fn check(connection: &Connection) -> Result<u32, DbError> {
        let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        let application: i32 =
            connection.query_row("PRAGMA application_id", [], |row| row.get(0))?;
        if version > 0 && application != APPLICATION_ID {
            return Err(DbError::NotOurs);
        }
        if version == 0 {
            // A new file has no tables; anything else is someone else's.
            let tables: u32 =
                connection.query_row("SELECT count(*) FROM sqlite_schema", [], |row| row.get(0))?;
            if tables > 0 {
                return Err(DbError::NotOurs);
            }
        }
        if version > Self::SCHEMA {
            return Err(DbError::Newer {
                found: version,
                supported: Self::SCHEMA,
            });
        }
        Ok(version)
    }

    pub fn schema_version(&self) -> Result<u32, DbError> {
        Ok(self
            .connection
            .query_row("PRAGMA user_version", [], |row| row.get(0))?)
    }

    /// Closes the file, reporting an error instead of dropping it.
    pub fn close(self) -> Result<(), DbError> {
        self.connection.close().map_err(|(_, error)| error.into())
    }
}
