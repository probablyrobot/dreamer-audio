-- What the live engine plays for a part, beside the part: which device's
-- equations, how the figures were got (read from a model, fitted to one,
-- measured, typed), the model they are of, where they came from, under
-- what licence or `none stated`, the day, and a fit's error in words.
CREATE TABLE part_live (
    part TEXT PRIMARY KEY COLLATE NOCASE REFERENCES part (id) ON DELETE CASCADE,
    device TEXT NOT NULL,
    how TEXT NOT NULL,
    of_model TEXT NOT NULL,
    source TEXT NOT NULL,
    license TEXT NOT NULL,
    day TEXT NOT NULL,
    error TEXT NOT NULL,
    note TEXT NOT NULL
) WITHOUT ROWID;

-- The figures, a row for each, by the name a model's card has for it.
-- A value is a number as a program writes one.
CREATE TABLE part_live_param (
    part TEXT NOT NULL COLLATE NOCASE REFERENCES part_live (part) ON DELETE CASCADE,
    name TEXT NOT NULL,
    value TEXT NOT NULL,
    PRIMARY KEY (part, name)
) WITHOUT ROWID;
