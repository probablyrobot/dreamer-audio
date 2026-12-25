-- The parts catalogue: what can be bought, what it withstands and which
-- model simulates it. A new database is given the seed that comes with
-- the app; after that the rows are the user's.
--
-- `source` is where the record came from and `added` the day it was.
CREATE TABLE part (
    id TEXT PRIMARY KEY COLLATE NOCASE,
    kind TEXT NOT NULL,
    manufacturer TEXT NOT NULL,
    number TEXT NOT NULL,
    model TEXT NOT NULL,
    datasheet TEXT NOT NULL,
    notes TEXT NOT NULL,
    source TEXT NOT NULL,
    added TEXT NOT NULL
) WITHOUT ROWID;

-- What matters for a part's kind, a row for each: its voltage, its
-- tolerance, its package. Values are text, written as on a schematic.
CREATE TABLE part_param (
    part TEXT NOT NULL COLLATE NOCASE REFERENCES part (id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    value TEXT NOT NULL,
    PRIMARY KEY (part, name)
) WITHOUT ROWID;

-- Parts that can stand in for one another. A pair is written once, the
-- id that sorts first in `part`.
CREATE TABLE part_alternate (
    part TEXT NOT NULL COLLATE NOCASE REFERENCES part (id) ON DELETE CASCADE,
    other TEXT NOT NULL COLLATE NOCASE REFERENCES part (id) ON DELETE CASCADE,
    PRIMARY KEY (part, other),
    CHECK (part < other)
) WITHOUT ROWID;
