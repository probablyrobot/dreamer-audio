//! The sellers, their offers and the repository's settings, as rows.

use daudio_core::buying::{Break, Front, Offer, Place, Seller, seed};
use rusqlite::{Connection, OptionalExtension, params};

use super::{Database, DbError};

/// Gives a database that has just got the tables the sellers that come
/// with the app.
pub(super) fn seed_into(connection: &Connection) -> Result<(), DbError> {
    for seller in seed() {
        write_seller(connection, &seller)?;
    }
    Ok(())
}

fn write_seller(connection: &Connection, seller: &Seller) -> Result<(), DbError> {
    connection.execute("DELETE FROM seller_front WHERE seller = ?1", [&seller.id])?;
    connection.execute(
        "INSERT INTO seller (id, name, kinds, small, paste, upload, order_at, notes, source, read) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10) \
         ON CONFLICT (id) DO UPDATE SET name = ?2, kinds = ?3, small = ?4, paste = ?5, \
         upload = ?6, order_at = ?7, notes = ?8, source = ?9, read = ?10",
        params![
            seller.id,
            seller.name,
            seller.kinds.join(" "),
            seller.small,
            seller.paste,
            seller.upload,
            seller.order,
            seller.notes,
            seller.source,
            seller.read,
        ],
    )?;
    for (place, front) in seller.fronts.iter().enumerate() {
        connection.execute(
            "INSERT INTO seller_front (seller, place, host, countries, currency, search, vat) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                seller.id,
                u32::try_from(place).unwrap_or(u32::MAX),
                front.host,
                front.countries.join(" "),
                front.currency,
                front.search,
                front.vat,
            ],
        )?;
    }
    Ok(())
}

fn words(text: &str) -> Vec<String> {
    text.split_whitespace().map(str::to_owned).collect()
}

impl Database {
    pub(super) fn has_table(&self, name: &str) -> Result<bool, DbError> {
        Ok(self.connection.query_row(
            "SELECT count(*) FROM sqlite_schema WHERE type = 'table' AND name = ?1",
            [name],
            |row| row.get::<_, u32>(0),
        )? > 0)
    }

    /// The sellers, by id.
    pub fn sellers(&self) -> Result<Vec<Seller>, DbError> {
        // A database from before there were sellers holds, once the
        // backend has opened it, the ones that come with the app.
        if !self.has_table("seller")? {
            let mut sellers = seed();
            sellers.sort_by(|a, b| a.id.cmp(&b.id));
            return Ok(sellers);
        }
        let mut rows = self.connection.prepare(
            "SELECT id, name, kinds, small, paste, upload, order_at, notes, source, read \
             FROM seller ORDER BY id",
        )?;
        let mut sellers: Vec<Seller> = rows
            .query_map([], |row| {
                Ok(Seller {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    fronts: Vec::new(),
                    kinds: words(&row.get::<_, String>(2)?),
                    small: row.get(3)?,
                    paste: row.get(4)?,
                    upload: row.get(5)?,
                    order: row.get(6)?,
                    notes: row.get(7)?,
                    source: row.get(8)?,
                    read: row.get(9)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        let mut fronts = self.connection.prepare(
            "SELECT host, countries, currency, search, vat FROM seller_front \
             WHERE seller = ?1 ORDER BY place",
        )?;
        for seller in &mut sellers {
            seller.fronts = fronts
                .query_map([&seller.id], |row| {
                    Ok(Front {
                        host: row.get(0)?,
                        countries: words(&row.get::<_, String>(1)?),
                        currency: row.get(2)?,
                        search: row.get(3)?,
                        vat: row.get(4)?,
                    })
                })?
                .collect::<Result<_, _>>()?;
        }
        Ok(sellers)
    }

    /// Writes a seller: a new one, or over the one of that id.
    pub fn put_seller(&mut self, seller: &Seller) -> Result<(), DbError> {
        let transaction = self.connection.transaction()?;
        write_seller(&transaction, seller)?;
        transaction.commit()?;
        Ok(())
    }

    /// Removes a seller with its offers. Whether there was one.
    pub fn remove_seller(&mut self, id: &str) -> Result<bool, DbError> {
        Ok(self
            .connection
            .execute("DELETE FROM seller WHERE id = ?1", [id])?
            > 0)
    }

    /// Every offer, by part, seller and currency.
    pub fn offers(&self) -> Result<Vec<Offer>, DbError> {
        if !self.has_table("offer")? {
            return Ok(Vec::new());
        }
        let mut rows = self.connection.prepare(
            "SELECT part, seller, currency, address, stock, minimum, multiple, lead, status, \
             vat, read, by FROM offer ORDER BY part, seller, currency",
        )?;
        let mut offers: Vec<Offer> = rows
            .query_map([], |row| {
                Ok(Offer {
                    part: row.get(0)?,
                    seller: row.get(1)?,
                    currency: row.get(2)?,
                    address: row.get(3)?,
                    breaks: Vec::new(),
                    stock: row.get(4)?,
                    minimum: row.get(5)?,
                    multiple: row.get(6)?,
                    lead: row.get(7)?,
                    status: row.get(8)?,
                    vat: row.get(9)?,
                    read: row.get(10)?,
                    by: row.get(11)?,
                    quotes: Vec::new(),
                })
            })?
            .collect::<Result<_, _>>()?;
        let mut breaks = self.connection.prepare(
            "SELECT quantity, each FROM offer_break \
             WHERE part = ?1 AND seller = ?2 AND currency = ?3 ORDER BY quantity",
        )?;
        let mut quotes = self.connection.prepare(
            "SELECT text FROM offer_quote \
             WHERE part = ?1 AND seller = ?2 AND currency = ?3 ORDER BY place",
        )?;
        for offer in &mut offers {
            let key = params![offer.part, offer.seller, offer.currency];
            offer.breaks = breaks
                .query_map(key, |row| {
                    Ok(Break {
                        quantity: row.get(0)?,
                        each: row.get(1)?,
                    })
                })?
                .collect::<Result<_, _>>()?;
            offer.quotes = quotes
                .query_map(key, |row| row.get(0))?
                .collect::<Result<_, _>>()?;
        }
        Ok(offers)
    }

    /// Writes an offer over the one of the same part, seller and
    /// currency. Whether anything was written: the same offer read
    /// again on the same day is not.
    pub fn put_offer(&mut self, offer: &Offer) -> Result<bool, DbError> {
        let had = self.offers()?.into_iter().find(|had| {
            had.part.eq_ignore_ascii_case(&offer.part)
                && had.seller == offer.seller
                && had.currency == offer.currency
        });
        if had.as_ref().is_some_and(|had| {
            let mut same = offer.clone();
            same.part.clone_from(&had.part);
            *had == same
        }) {
            return Ok(false);
        }
        let transaction = self.connection.transaction()?;
        let key = params![offer.part, offer.seller, offer.currency];
        transaction.execute(
            "DELETE FROM offer WHERE part = ?1 AND seller = ?2 AND currency = ?3",
            key,
        )?;
        transaction.execute(
            "INSERT INTO offer (part, seller, currency, address, stock, minimum, multiple, \
             lead, status, vat, read, by) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                offer.part,
                offer.seller,
                offer.currency,
                offer.address,
                offer.stock,
                offer.minimum,
                offer.multiple,
                offer.lead,
                offer.status,
                offer.vat,
                offer.read,
                offer.by,
            ],
        )?;
        for step in &offer.breaks {
            transaction.execute(
                "INSERT INTO offer_break (part, seller, currency, quantity, each) \
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    offer.part,
                    offer.seller,
                    offer.currency,
                    step.quantity,
                    step.each
                ],
            )?;
        }
        for (place, text) in offer.quotes.iter().enumerate() {
            transaction.execute(
                "INSERT INTO offer_quote (part, seller, currency, place, text) \
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    offer.part,
                    offer.seller,
                    offer.currency,
                    u32::try_from(place).unwrap_or(u32::MAX),
                    text
                ],
            )?;
        }
        transaction.commit()?;
        Ok(true)
    }

    /// Removes the offers of a part at a seller. How many there were.
    pub fn remove_offers(&mut self, part: &str, seller: &str) -> Result<usize, DbError> {
        Ok(self.connection.execute(
            "DELETE FROM offer WHERE part = ?1 AND seller = ?2",
            params![part, seller],
        )?)
    }

    /// Where the repository says its user is.
    pub fn place(&self) -> Result<Place, DbError> {
        if !self.has_table("setting")? {
            return Ok(Place::default());
        }
        let of = |name: &str| -> Result<String, DbError> {
            Ok(self
                .connection
                .query_row("SELECT value FROM setting WHERE name = ?1", [name], |row| {
                    row.get(0)
                })
                .optional()?
                .unwrap_or_default())
        };
        Ok(Place {
            region: of("region")?,
            currency: of("currency")?,
        })
    }

    /// Sets where the repository's user is. Whether anything was
    /// written.
    pub fn put_place(&mut self, place: &Place) -> Result<bool, DbError> {
        if self.place()? == *place {
            return Ok(false);
        }
        let transaction = self.connection.transaction()?;
        for (name, value) in [("region", &place.region), ("currency", &place.currency)] {
            if value.is_empty() {
                transaction.execute("DELETE FROM setting WHERE name = ?1", [name])?;
            } else {
                transaction.execute(
                    "INSERT INTO setting (name, value) VALUES (?1, ?2) \
                     ON CONFLICT (name) DO UPDATE SET value = ?2",
                    params![name, value],
                )?;
            }
        }
        transaction.commit()?;
        Ok(true)
    }
}
