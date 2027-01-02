-- Whose a parameter's value is, beside the parameter: read on the
-- maker's sheet, measured on the part, read from a model, or typed;
-- where it was read when that is not the part's datasheet, the day,
-- the conditions it holds under in words, and which point of the
-- part's spread it is. A parameter with no row does not say.
CREATE TABLE part_param_from (
    part TEXT NOT NULL COLLATE NOCASE REFERENCES part (id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    whose TEXT NOT NULL,
    address TEXT NOT NULL,
    day TEXT NOT NULL,
    at TEXT NOT NULL,
    point TEXT NOT NULL,
    PRIMARY KEY (part, name)
) WITHOUT ROWID;
