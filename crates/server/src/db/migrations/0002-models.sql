-- Device models brought in from outside: a vendor's, or one fitted to a
-- measured part. The models that come with the app are not here.
--
-- `kinds` is the kinds of component it is for, and `pins` the component's
-- pin on each of a subcircuit's, both as words with a space between;
-- `pins` is empty where the model's order is ours. `imported` is the day
-- it was brought in.
CREATE TABLE model (
    name TEXT PRIMARY KEY COLLATE NOCASE,
    kinds TEXT NOT NULL,
    pins TEXT NOT NULL,
    trust TEXT NOT NULL,
    what TEXT NOT NULL,
    like TEXT NOT NULL,
    source TEXT NOT NULL,
    license TEXT NOT NULL,
    imported TEXT NOT NULL,
    note TEXT NOT NULL,
    text TEXT NOT NULL
) WITHOUT ROWID;
