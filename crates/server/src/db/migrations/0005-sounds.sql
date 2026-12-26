-- The sound library: what each sound of `sounds/` is. The audio is a
-- file there, named by the sound; this is its record.
--
-- `source_kind` is empty when no source is to be modelled behind the
-- sound, and the three values beside it are then empty too. `origin` is
-- the address it was fetched from, or the name of the file it was added
-- from, or what made it. `hash` is the SHA-256 of the file.
CREATE TABLE sound (
    name TEXT PRIMARY KEY,
    instrument TEXT NOT NULL,
    capture TEXT NOT NULL,
    full_scale TEXT NOT NULL,
    source_kind TEXT NOT NULL,
    source_resistance TEXT NOT NULL,
    source_inductance TEXT NOT NULL,
    source_capacitance TEXT NOT NULL,
    seconds REAL NOT NULL,
    rate INTEGER NOT NULL,
    channels INTEGER NOT NULL,
    origin TEXT NOT NULL,
    licence TEXT NOT NULL,
    by TEXT NOT NULL,
    added TEXT NOT NULL,
    hash TEXT NOT NULL,
    size INTEGER NOT NULL,
    file TEXT NOT NULL,
    note TEXT NOT NULL
) WITHOUT ROWID;
