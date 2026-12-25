//! The search index: project names, notes and part references, in FTS5.
//! It is derived from the files and brought up to date from them.

use std::collections::BTreeMap;

use daudio_core::{ProjectPath, path_key};
use rusqlite::params;
use serde::Serialize;

use super::{Database, DbError};

/// What is indexed for one project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchSource {
    pub path: ProjectPath,
    pub notes: String,
    /// The references, values and part names of its circuit, as words.
    pub parts: String,
}

impl SearchSource {
    fn name(&self) -> &str {
        self.path.name().unwrap_or_default()
    }

    fn hash(&self) -> String {
        path_key(&format!("{}\0{}\0{}", self.path, self.notes, self.parts))
    }
}

/// One search result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Hit {
    pub path: ProjectPath,
    /// Where it matched, with the match between `[` and `]`.
    pub excerpt: String,
}

impl Database {
    /// Brings the index in line with `sources`, which is every project
    /// there is. Returns how many projects were written or removed; writes
    /// nothing when the index is not stale.
    pub fn refresh_search(&mut self, sources: &[SearchSource]) -> Result<usize, DbError> {
        let mut indexed: BTreeMap<String, String> = {
            let mut rows = self
                .connection
                .prepare("SELECT path, hash FROM indexed_project")?;
            rows.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect::<Result<_, _>>()?
        };
        let stale: Vec<&SearchSource> = sources
            .iter()
            .filter(|source| indexed.remove(&source.path.to_string()) != Some(source.hash()))
            .collect();
        // What is left in `indexed` is no longer a project.
        let gone: Vec<String> = indexed.into_keys().collect();
        if stale.is_empty() && gone.is_empty() {
            return Ok(0);
        }

        let transaction = self.connection.transaction()?;
        for path in gone
            .iter()
            .cloned()
            .chain(stale.iter().map(|s| s.path.to_string()))
        {
            transaction.execute("DELETE FROM search WHERE path = ?1", params![path])?;
            transaction.execute("DELETE FROM indexed_project WHERE path = ?1", params![path])?;
        }
        for source in &stale {
            let path = source.path.to_string();
            transaction.execute(
                "INSERT INTO search (path, name, notes, parts) VALUES (?1, ?2, ?3, ?4)",
                params![path, source.name(), source.notes, source.parts],
            )?;
            transaction.execute(
                "INSERT INTO indexed_project (path, hash) VALUES (?1, ?2)",
                params![path, source.hash()],
            )?;
        }
        transaction.commit()?;
        Ok(stale.len() + gone.len())
    }

    /// Projects matching every word of `query`, each word as a prefix,
    /// best first. A match in a name counts most, then parts, then notes.
    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<Hit>, DbError> {
        let Some(expression) = match_expression(query) else {
            return Ok(Vec::new());
        };
        let mut statement = self.connection.prepare(
            "SELECT path, snippet(search, -1, '[', ']', '…', 12) FROM search \
             WHERE search MATCH ?1 ORDER BY bm25(search, 0.0, 10.0, 1.0, 4.0), path LIMIT ?2",
        )?;
        let rows = statement.query_map(params![expression, limit as i64], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut hits = Vec::new();
        for row in rows {
            let (path, excerpt) = row?;
            if let Ok(path) = ProjectPath::parse(&path) {
                hits.push(Hit { path, excerpt });
            }
        }
        Ok(hits)
    }
}

/// An FTS5 expression for what the user typed: every word quoted, so no
/// character of it is taken as syntax, and matched as a prefix.
fn match_expression(query: &str) -> Option<String> {
    let words: Vec<String> = query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(|word| format!("\"{word}\"*"))
        .collect();
    (!words.is_empty()).then(|| words.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_typed_is_never_fts_syntax() {
        assert_eq!(match_expression("fuzz"), Some("\"fuzz\"*".into()));
        assert_eq!(
            match_expression("  2N5088 fuzz-face "),
            Some("\"2N5088\"* \"fuzz\"* \"face\"*".into())
        );
        assert_eq!(
            match_expression("\"OR\" NEAR(a) *"),
            Some("\"OR\"* \"NEAR\"* \"a\"*".into())
        );
        assert_eq!(match_expression(" - "), None);
    }
}
