-- Where parts are bought: the sellers, what each offered a part for on
-- the day its page was read, and where the user is.
--
-- A new database is given the sellers that come with the app; after
-- that the rows are the user's. `source` is the seller's own pages the
-- record was read from and `read` the day.
CREATE TABLE seller (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    kinds TEXT NOT NULL,
    small TEXT NOT NULL,
    paste TEXT NOT NULL,
    upload TEXT NOT NULL,
    order_at TEXT NOT NULL,
    notes TEXT NOT NULL,
    source TEXT NOT NULL,
    read TEXT NOT NULL
) WITHOUT ROWID;

-- A seller's shops on the web: whom each sends to and what it prices
-- in. `countries` is country codes with spaces between, `EU` for the
-- Union's members and `*` for everywhere.
CREATE TABLE seller_front (
    seller TEXT NOT NULL REFERENCES seller (id) ON DELETE CASCADE,
    place INTEGER NOT NULL,
    host TEXT NOT NULL,
    countries TEXT NOT NULL,
    currency TEXT NOT NULL,
    search TEXT NOT NULL,
    vat TEXT NOT NULL,
    PRIMARY KEY (seller, place)
) WITHOUT ROWID;

-- What one page of a seller said of a part: one for each currency the
-- seller prices in. What the page did not state is NULL or empty, and
-- stays so.
CREATE TABLE offer (
    part TEXT NOT NULL COLLATE NOCASE REFERENCES part (id) ON DELETE CASCADE,
    seller TEXT NOT NULL REFERENCES seller (id) ON DELETE CASCADE,
    currency TEXT NOT NULL,
    address TEXT NOT NULL,
    stock INTEGER,
    minimum INTEGER,
    multiple INTEGER,
    lead TEXT NOT NULL,
    status TEXT NOT NULL,
    vat TEXT NOT NULL,
    read TEXT NOT NULL,
    by TEXT NOT NULL,
    PRIMARY KEY (part, seller, currency)
) WITHOUT ROWID;

-- An offer's prices by quantity.
CREATE TABLE offer_break (
    part TEXT NOT NULL COLLATE NOCASE,
    seller TEXT NOT NULL,
    currency TEXT NOT NULL,
    quantity INTEGER NOT NULL,
    each TEXT NOT NULL,
    PRIMARY KEY (part, seller, currency, quantity),
    FOREIGN KEY (part, seller, currency) REFERENCES offer (part, seller, currency) ON DELETE CASCADE
) WITHOUT ROWID;

-- The page's own lines an offer was read from.
CREATE TABLE offer_quote (
    part TEXT NOT NULL COLLATE NOCASE,
    seller TEXT NOT NULL,
    currency TEXT NOT NULL,
    place INTEGER NOT NULL,
    text TEXT NOT NULL,
    PRIMARY KEY (part, seller, currency, place),
    FOREIGN KEY (part, seller, currency) REFERENCES offer (part, seller, currency) ON DELETE CASCADE
) WITHOUT ROWID;

-- What is set for the whole repository: `region`, `currency`.
CREATE TABLE setting (
    name TEXT PRIMARY KEY,
    value TEXT NOT NULL
) WITHOUT ROWID;
