//! Where parts are bought: the sellers a new database is given, what a
//! page said kept as rows, and the database staying quiet. Everything is
//! in a temporary directory, and nothing asks the web.

use std::fs;

use daudio_core::buying::{Break, Offer, Place, Seller};
use daudio_server::buying::{
    BuyError, keep_offer, put_seller, remove_seller, set_place, shelf, shelf_of, take_seed,
};
use daudio_server::db::Database;
use daudio_server::git::Git;
use daudio_server::parts::all;
use daudio_server::projects::{Initialized, Repository};
use tempfile::TempDir;

fn repository(directory: &TempDir) -> Repository {
    let git = Git::with_env(&[
        ("GIT_CONFIG_GLOBAL", "/dev/null"),
        ("GIT_CONFIG_NOSYSTEM", "1"),
    ]);
    let (Initialized::Created(repository) | Initialized::AlreadyThere(repository)) =
        Repository::init(&directory.path().join("projects"), &git).unwrap();
    repository
}

/// The sellers that come with the app, in the order a database gives
/// them: by id.
fn seed() -> Vec<Seller> {
    let mut sellers = daudio_core::buying::seed();
    sellers.sort_by(|a, b| a.id.cmp(&b.id));
    sellers
}

fn refusal<T: std::fmt::Debug>(result: Result<T, BuyError>) -> String {
    match result {
        Err(BuyError::Refused(problem)) => problem,
        other => panic!("not refused: {other:?}"),
    }
}

/// What reichelt's page of the TL072 might say: figures of ours.
fn offer() -> Offer {
    Offer {
        part: "TL072".to_owned(),
        seller: "reichelt".to_owned(),
        address: "https://www.reichelt.de/de/de/shop/produkt/a-1".to_owned(),
        currency: "EUR".to_owned(),
        breaks: vec![
            Break {
                quantity: 1,
                each: "0.45".to_owned(),
            },
            Break {
                quantity: 10,
                each: "0.41".to_owned(),
            },
        ],
        stock: Some(120),
        read: "2026-12-26".to_owned(),
        by: "hand".to_owned(),
        quotes: vec!["ab 10 Stück 0,41 €".to_owned()],
        ..Offer::default()
    }
}

#[test]
fn a_new_database_is_given_the_sellers_and_keeps_what_pages_said_quietly() {
    let directory = TempDir::new().unwrap();
    let repository = repository(&directory);
    let mut database = Database::open(&repository.database()).unwrap();
    let catalogue = all(&database).unwrap();

    // The sellers that come with the app, each as it was written.
    let held = shelf(&database).unwrap();
    assert_eq!(held.sellers, seed());
    assert!(held.offers.is_empty());
    assert_eq!(held.place, Place::default());
    // Asking for the seed again adds none.
    assert!(take_seed(&mut database).unwrap().is_empty());

    // An offer is kept only of a part and a seller there are, and on a
    // page of the seller's: its address becomes a link.
    assert_eq!(
        refusal(keep_offer(
            &mut database,
            &catalogue,
            Offer {
                part: "NO-SUCH".to_owned(),
                ..offer()
            }
        )),
        "the catalogue has no part NO-SUCH: add it first with `daudio parts add`"
    );
    assert_eq!(
        refusal(keep_offer(
            &mut database,
            &catalogue,
            Offer {
                seller: "nobody".to_owned(),
                ..offer()
            }
        )),
        "there is no seller `nobody`; `daudio bom sellers` lists them"
    );
    let elsewhere = refusal(keep_offer(
        &mut database,
        &catalogue,
        Offer {
            address: "https://www.reichelt.de.example.org/a-1".to_owned(),
            ..offer()
        },
    ));
    assert!(
        elsewhere.contains("is not a page of reichelt elektronik"),
        "{elsewhere}"
    );
    for address in [
        "javascript:alert(1)",
        "file:///etc/passwd",
        "www.reichelt.de/a",
    ] {
        assert!(
            keep_offer(
                &mut database,
                &catalogue,
                Offer {
                    address: address.to_owned(),
                    ..offer()
                }
            )
            .is_err(),
            "{address}"
        );
    }
    assert!(shelf(&database).unwrap().offers.is_empty());

    // Kept once; the same again writes nothing, and the file is the
    // same bytes.
    assert!(keep_offer(&mut database, &catalogue, offer()).unwrap());
    assert_eq!(shelf(&database).unwrap().offers, [offer()]);
    drop(database);
    let before = fs::read(repository.database()).unwrap();
    let mut database = Database::open(&repository.database()).unwrap();
    assert!(!keep_offer(&mut database, &catalogue, offer()).unwrap());
    // Read without the backend it is the same, and the file is not
    // touched.
    assert_eq!(shelf_of(&repository).unwrap().offers, [offer()]);
    drop(database);
    assert_eq!(fs::read(repository.database()).unwrap(), before);
    let mut database = Database::open(&repository.database()).unwrap();

    // A page read again on another day is the one offer, changed.
    let later = Offer {
        stock: Some(80),
        read: "2027-01-09".to_owned(),
        ..offer()
    };
    assert!(keep_offer(&mut database, &catalogue, later.clone()).unwrap());
    assert_eq!(shelf(&database).unwrap().offers, [later]);

    // Each thing said is a row a dump can order.
    let dump = database.dump().unwrap();
    assert!(
        dump.contains(
            "\nINSERT INTO \"offer_break\" VALUES('TL072', 'reichelt', 'EUR', 10, '0.41');\n"
        ),
        "{dump}"
    );
    assert_eq!(database.dump().unwrap(), dump);

    // Where the repository's user is: a country, and a currency only
    // with one.
    assert_eq!(
        refusal(set_place(
            &mut database,
            &Place {
                region: "Germany".to_owned(),
                currency: String::new(),
            }
        )),
        "a region is a country as two capital letters (DE, US, GB); `Germany` is not one"
    );
    assert!(
        set_place(
            &mut database,
            &Place {
                region: String::new(),
                currency: "EUR".to_owned(),
            }
        )
        .is_err()
    );
    let here = Place {
        region: "DE".to_owned(),
        currency: String::new(),
    };
    assert!(set_place(&mut database, &here).unwrap());
    assert!(!set_place(&mut database, &here).unwrap());
    assert_eq!(shelf(&database).unwrap().place, here);

    // A seller that is removed takes what it offered with it; one that
    // is not there is said.
    remove_seller(&mut database, "reichelt").unwrap();
    let held = shelf(&database).unwrap();
    assert!(held.offers.is_empty());
    assert!(held.sellers.iter().all(|seller| seller.id != "reichelt"));
    assert_eq!(
        refusal(remove_seller(&mut database, "reichelt")),
        "there is no seller `reichelt`"
    );
    // And comes back only when the seed is asked for.
    assert_eq!(take_seed(&mut database).unwrap(), ["reichelt"]);

    // A seller whose record does not pass its checks is not written.
    let mut broken = seed().remove(0);
    broken.source = String::new();
    assert!(matches!(
        put_seller(&mut database, &broken),
        Err(BuyError::Refused(_))
    ));
}

#[test]
fn a_database_from_before_there_were_sellers_reads_as_the_seed_untouched() {
    let directory = TempDir::new().unwrap();
    let repository = repository(&directory);
    drop(Database::open(&repository.database()).unwrap());
    // As schema 6 left it.
    let old = rusqlite::Connection::open(repository.database()).unwrap();
    old.execute_batch(
        "DROP TABLE part_param_from; DROP TABLE part_live_param; DROP TABLE part_live; DROP TABLE unit_reading; DROP TABLE unit; DROP TABLE setting; DROP TABLE offer_quote; DROP TABLE offer_break; DROP TABLE offer; \
         DROP TABLE seller_front; DROP TABLE seller; ALTER TABLE model DROP COLUMN dialect; PRAGMA user_version = 6;",
    )
    .unwrap();
    drop(old);

    let before = fs::read(repository.database()).unwrap();
    let held = shelf_of(&repository).unwrap();
    assert_eq!(held.sellers, seed());
    assert!(held.offers.is_empty());
    assert_eq!(fs::read(repository.database()).unwrap(), before);

    // The backend opening it gives it the tables and the sellers.
    let database = Database::open(&repository.database()).unwrap();
    assert_eq!(database.schema_version().unwrap(), Database::SCHEMA);
    assert_eq!(shelf(&database).unwrap().sellers, seed());
}
