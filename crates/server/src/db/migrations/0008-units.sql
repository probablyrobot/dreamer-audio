-- The units that were built: one row for each, by its project and its
-- serial number, with the day, what the plan it was built to was made
-- from, and how it came out. What was measured on it is rows of its
-- own, each a name from the test sheet and what was written down.
CREATE TABLE unit (
    project TEXT NOT NULL,
    serial TEXT NOT NULL,
    built TEXT NOT NULL,
    plan TEXT NOT NULL,
    result TEXT NOT NULL,
    note TEXT NOT NULL,
    PRIMARY KEY (project, serial)
) WITHOUT ROWID;

CREATE TABLE unit_reading (
    project TEXT NOT NULL,
    serial TEXT NOT NULL,
    name TEXT NOT NULL,
    value TEXT NOT NULL,
    PRIMARY KEY (project, serial, name),
    FOREIGN KEY (project, serial) REFERENCES unit (project, serial) ON DELETE CASCADE
) WITHOUT ROWID;
