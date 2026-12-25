-- Where what is said of a part came from: a datasheet, a model, an
-- article, each with its address, the day it was fetched and a hash of
-- what was fetched. A project's own references are a file in its folder.
--
-- `id` is made from the address. `kept` says where what was fetched is:
-- `database` (in `text`), `file` (the file `file` of refs/) or `nowhere`.
CREATE TABLE reference (
    id TEXT NOT NULL,
    part TEXT NOT NULL COLLATE NOCASE,
    what TEXT NOT NULL,
    address TEXT NOT NULL,
    title TEXT NOT NULL,
    fetched TEXT NOT NULL,
    hash TEXT NOT NULL,
    size INTEGER NOT NULL,
    kept TEXT NOT NULL,
    file TEXT NOT NULL,
    taken TEXT NOT NULL,
    text TEXT NOT NULL,
    PRIMARY KEY (id, part)
) WITHOUT ROWID;
