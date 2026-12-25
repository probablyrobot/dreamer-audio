-- What the search index was built from: one row per project, with a hash
-- of its name, notes and circuit. A project whose hash differs is stale.
CREATE TABLE indexed_project (
    path TEXT PRIMARY KEY,
    hash TEXT NOT NULL
) WITHOUT ROWID;

-- The search index. It is derived from the project files and is rebuilt
-- from them.
CREATE VIRTUAL TABLE search USING fts5(
    path UNINDEXED,
    name,
    notes,
    parts,
    tokenize = 'unicode61 remove_diacritics 2'
);
