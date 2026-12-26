-- What was measured of each project's circuit, so that "what did this
-- change do" has an answer.
--
-- A row of `measured` is one set: a circuit, by the hash of its netlist,
-- under some conditions, written the one way they are (`Conditions::key`).
-- The same circuit under the same conditions is the same row, so
-- measuring again what was measured writes nothing. `serial` is its place
-- in the project's history, from 1; `revision` is the commit of the
-- projects repository it was made at, and `changed` whether the circuit
-- was other than that commit has it.
CREATE TABLE measured (
    project TEXT NOT NULL,
    serial INTEGER NOT NULL,
    circuit TEXT NOT NULL,
    conditions TEXT NOT NULL,
    revision TEXT NOT NULL,
    changed INTEGER NOT NULL,
    day TEXT NOT NULL,
    PRIMARY KEY (project, serial),
    UNIQUE (project, circuit, conditions)
) WITHOUT ROWID;

-- The numbers of a set, one a row: `gain`, `dissipation.Q1`. `place` is
-- the order they are listed in.
CREATE TABLE measurement (
    project TEXT NOT NULL,
    serial INTEGER NOT NULL,
    quantity TEXT NOT NULL,
    place INTEGER NOT NULL,
    value REAL NOT NULL,
    unit TEXT NOT NULL,
    note TEXT NOT NULL,
    PRIMARY KEY (project, serial, quantity),
    FOREIGN KEY (project, serial) REFERENCES measured (project, serial)
        ON DELETE CASCADE ON UPDATE CASCADE
) WITHOUT ROWID;
