//! The parts catalogue: the seed a new database is given, searching it,
//! and adding, changing and removing a part. Everything is in a temporary
//! directory.

use std::fs;

use daudio_core::parts::{Change, Condition, Part, Query, seed, seed_gain};
use daudio_server::db::Database;
use daudio_server::git::Git;
use daudio_server::parts::{PartError, add, all, all_of, edit, find, remove, search, take_seed};
use daudio_server::projects::{Initialized, Repository};
use tempfile::TempDir;

const TODAY: &str = "2027-01-02";

fn repository(directory: &TempDir) -> Repository {
    let git = Git::with_env(&[
        ("GIT_CONFIG_GLOBAL", "/dev/null"),
        ("GIT_CONFIG_NOSYSTEM", "1"),
    ]);
    let (Initialized::Created(repository) | Initialized::AlreadyThere(repository)) =
        Repository::init(&directory.path().join("projects"), &git).unwrap();
    repository
}

fn refusal<T: std::fmt::Debug>(result: Result<T, PartError>) -> String {
    match result {
        Err(PartError::Refused(problems)) => problems.join("; "),
        other => panic!("not refused: {other:?}"),
    }
}

fn ids(parts: &[Part]) -> Vec<&str> {
    parts.iter().map(|part| part.id.as_str()).collect()
}

fn asked(kind: &str, conditions: &[&str]) -> Query {
    Query {
        kind: Some(kind.to_owned()),
        conditions: conditions
            .iter()
            .map(|text| Condition::parse(text).unwrap())
            .collect(),
        ..Query::default()
    }
}

/// A transistor that is not in the seed.
fn bc337() -> Part {
    Part {
        id: "BC337-40".to_owned(),
        kind: "npn".to_owned(),
        manufacturer: "onsemi".to_owned(),
        number: "BC337-40".to_owned(),
        params: [
            ("voltage", "45"),
            ("current", "800m"),
            ("gain_min", "250"),
            ("package", "TO-92"),
            ("pinout", "CBE"),
        ]
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .into(),
        datasheet: "https://www.onsemi.com/pdf/datasheet/bc337-d.pdf".to_owned(),
        model: "qn_gp".to_owned(),
        alternates: vec!["bc547b".to_owned()],
        source: "the maker's datasheet".to_owned(),
        ..Part::default()
    }
}

/// The lines of `now` that `before` does not have, and the other way.
fn difference(before: &str, now: &str) -> (Vec<String>, Vec<String>) {
    let only = |these: &str, those: &str| -> Vec<String> {
        these
            .lines()
            .filter(|line| !those.lines().any(|other| other == *line))
            .map(str::to_owned)
            .collect()
    };
    (only(now, before), only(before, now))
}

#[test]
fn a_new_database_holds_the_seed_and_is_searched_by_kind_and_range() {
    let directory = TempDir::new().unwrap();
    let repository = repository(&directory);
    // Before the backend has made it, the catalogue reads as the seed.
    assert_eq!(all_of(&repository).unwrap(), seed());

    let database = Database::open(&repository.database()).unwrap();
    let parts = all(&database).unwrap();
    assert_eq!(parts, seed());
    drop(database);
    assert_eq!(all_of(&repository).unwrap(), seed());

    let found = search(&parts, &asked("capacitor", &["voltage>=400"])).unwrap();
    assert_eq!(ids(&found), ["C-FILM-400V", "C-PP-630V"]);
    let found = search(&parts, &asked("resistor", &["power>=1", "power<5"])).unwrap();
    assert_eq!(ids(&found), ["R-MOX-1W-5", "R-MOX-2W-5"]);
    let found = search(
        &parts,
        &asked("jfet_n", &["idss_max<=5m", "vgs_off_min>=-2"]),
    )
    .unwrap();
    assert_eq!(ids(&found), ["J201"]);
    let found = search(&parts, &asked("opamp", &["slew>=5", "gbw>=8M"])).unwrap();
    assert_eq!(ids(&found), ["NE5532", "OPA2134"]);
    assert_eq!(
        refusal(search(&parts, &asked("opamp", &["gbw>=fast"]))),
        "gbw is a frequency, such as 1k, 440 or 20kHz; `fast` is not one"
    );

    // Opened again, nothing is written: the file is the same bytes.
    let before = fs::read(repository.database()).unwrap();
    let database = Database::open(&repository.database()).unwrap();
    assert_eq!(all(&database).unwrap().len(), seed().len());
    drop(database);
    assert_eq!(fs::read(repository.database()).unwrap(), before);
}

#[test]
fn adding_a_part_is_a_few_readable_lines_of_the_database() {
    let directory = TempDir::new().unwrap();
    let repository = repository(&directory);
    let mut database = Database::open(&repository.database()).unwrap();
    let before = database.dump().unwrap();

    let added = add(&mut database, bc337(), TODAY).unwrap();
    // Its model and its alternate are as the library and the catalogue
    // have them, and it says when it was added.
    assert_eq!(added.model, "QN_GP");
    assert_eq!(added.alternates, ["BC547B"]);
    assert_eq!(added.added, TODAY);
    assert_eq!(added.source, "the maker's datasheet");

    let (more, fewer) = difference(&before, &database.dump().unwrap());
    assert_eq!(fewer, Vec::<String>::new());
    assert_eq!(
        more,
        [
            "INSERT INTO \"part\" VALUES('BC337-40', 'npn', 'onsemi', 'BC337-40', 'QN_GP', \
             'https://www.onsemi.com/pdf/datasheet/bc337-d.pdf', '', 'the maker''s datasheet', \
             '2027-01-02');",
            "INSERT INTO \"part_alternate\" VALUES('BC337-40', 'BC547B');",
            "INSERT INTO \"part_param\" VALUES('BC337-40', 'current', '800m');",
            "INSERT INTO \"part_param\" VALUES('BC337-40', 'gain_min', '250');",
            "INSERT INTO \"part_param\" VALUES('BC337-40', 'package', 'TO-92');",
            "INSERT INTO \"part_param\" VALUES('BC337-40', 'pinout', 'CBE');",
            "INSERT INTO \"part_param\" VALUES('BC337-40', 'voltage', '45');",
        ]
    );

    // It is found, and the part it stands in for says so too.
    let parts = all(&database).unwrap();
    let found = search(&parts, &asked("npn", &["current>=500m"])).unwrap();
    // With the seed's driver and output transistor, which carry more.
    assert_eq!(ids(&found), ["BC337-40", "MJE15032", "MJL3281A"]);
    assert_eq!(
        find(&parts, "bc547b").unwrap().alternates,
        ["2N3904", "BC337-40"]
    );
    assert_eq!(find(&parts, "bc337-40").unwrap(), &added);
}

#[test]
fn a_part_is_changed_and_only_what_changed_is_written() {
    let directory = TempDir::new().unwrap();
    let repository = repository(&directory);
    let mut database = Database::open(&repository.database()).unwrap();
    add(&mut database, bc337(), TODAY).unwrap();
    let before = database.dump().unwrap();

    let change = Change {
        notes: Some("the -40 is the high gain group".to_owned()),
        set: [
            ("gain_max".to_owned(), "630".to_owned()),
            ("voltage".to_owned(), "45".to_owned()),
        ]
        .into(),
        unset: vec!["pinout".to_owned()],
        alternates: vec!["2n3904".to_owned()],
        no_alternates: vec!["BC547B".to_owned()],
        ..Change::default()
    };
    let (now, changed) = edit(&mut database, "bc337-40", &change).unwrap();
    assert!(changed);
    assert_eq!(now.alternates, ["2N3904"]);
    assert_eq!(now.added, TODAY);
    let (more, fewer) = difference(&before, &database.dump().unwrap());
    assert_eq!(
        more,
        [
            "INSERT INTO \"part\" VALUES('BC337-40', 'npn', 'onsemi', 'BC337-40', 'QN_GP', \
             'https://www.onsemi.com/pdf/datasheet/bc337-d.pdf', 'the -40 is the high gain \
             group', 'the maker''s datasheet', '2027-01-02');",
            "INSERT INTO \"part_alternate\" VALUES('2N3904', 'BC337-40');",
            "INSERT INTO \"part_param\" VALUES('BC337-40', 'gain_max', '630');",
        ]
    );
    assert_eq!(fewer.len(), 3, "{fewer:?}");
    assert!(fewer[1].contains("'BC337-40', 'BC547B'") && fewer[2].contains("'pinout', 'CBE'"));
    let parts = all(&database).unwrap();
    assert_eq!(find(&parts, "BC547B").unwrap().alternates, ["2N3904"]);
    assert_eq!(
        find(&parts, "2N3904").unwrap().alternates,
        ["BC337-40", "BC547B"]
    );

    // The same change again changes nothing, and nothing is written.
    drop(database);
    let bytes = fs::read(repository.database()).unwrap();
    let mut database = Database::open(&repository.database()).unwrap();
    let again = Change {
        notes: Some("the -40 is the high gain group".to_owned()),
        set: [("gain_max".to_owned(), "630".to_owned())].into(),
        ..Change::default()
    };
    let (same, changed) = edit(&mut database, "BC337-40", &again).unwrap();
    assert!(!changed);
    assert_eq!(same, now);
    drop(database);
    assert_eq!(fs::read(repository.database()).unwrap(), bytes);
}

#[test]
fn what_cannot_be_kept_is_refused_with_what_to_do() {
    let directory = TempDir::new().unwrap();
    let repository = repository(&directory);
    let mut database = Database::open(&repository.database()).unwrap();
    let before = database.dump().unwrap();

    let with = |change: fn(&mut Part)| {
        let mut part = bc337();
        change(&mut part);
        part
    };
    for (part, why) in [
        (
            with(|part| "tl072".clone_into(&mut part.id)),
            "there is a part with the id TL072 already; change it with `daudio parts edit`",
        ),
        (
            with(|part| "2N5088X".clone_into(&mut part.model)),
            "there is no model named 2N5088X; see `daudio models list --for npn`, or import \
             the part's own first",
        ),
        (
            with(|part| part.alternates.push("BC338".to_owned())),
            "BC338 is given as an alternate, and there is no part with that id: add it first",
        ),
        (
            with(|part| "transistor".clone_into(&mut part.kind)),
            "`transistor` is not a kind of component; see `daudio circuit kinds`",
        ),
        (
            with(|part| {
                part.params
                    .insert("voltage".to_owned(), "plenty".to_owned());
            }),
            "voltage is a voltage, such as 9, -15 or 470; `plenty` is not one",
        ),
        (
            with(|part| "../../outside".clone_into(&mut part.id)),
            "`../../outside` is not a part's id: use letters, digits, `_`, `-`, `.` and `+`, \
             beginning with a letter or a digit",
        ),
        (
            with(|part| "file:///etc/passwd".clone_into(&mut part.datasheet)),
            "the datasheet is an address that begins http:// or https://, with no spaces",
        ),
    ] {
        assert_eq!(refusal(add(&mut database, part, TODAY)), why);
    }
    assert_eq!(
        refusal(edit(&mut database, "TL073", &Change::default())),
        "there is no part with the id TL073; see `daudio parts search`"
    );
    assert_eq!(
        refusal(edit(&mut database, "TL07", &Change::default())),
        "there is no part with the id TL07; there is TL071, TL072"
    );
    let change = Change {
        unset: vec!["taper".to_owned()],
        no_alternates: vec!["1N4148".to_owned()],
        ..Change::default()
    };
    assert_eq!(
        refusal(edit(&mut database, "TL072", &change)),
        "TL072 has no taper to take away; 1N4148 is not an alternate of TL072"
    );
    let change = Change {
        set: [("supply_max".to_owned(), "a lot".to_owned())].into(),
        ..Change::default()
    };
    assert_eq!(
        refusal(edit(&mut database, "TL072", &change)),
        "supply_max is a voltage, such as 9, -15 or 470; `a lot` is not one"
    );
    assert_eq!(
        refusal(remove(&mut database, &repository, "BC337-40")),
        "there is no part with the id BC337-40; see `daudio parts search`"
    );
    // Nothing of all that was written.
    assert_eq!(database.dump().unwrap(), before);
    assert!(!repository.trash_dir().join("parts").exists());
}

#[test]
fn a_part_taken_out_is_in_the_trash_and_stays_out() {
    let directory = TempDir::new().unwrap();
    let repository = repository(&directory);
    let mut database = Database::open(&repository.database()).unwrap();
    let before = database.dump().unwrap();

    let removed = remove(&mut database, &repository, "tl072").unwrap();
    assert_eq!(removed.id, "TL072");
    let kept = fs::read_to_string(repository.trash_dir().join("parts/TL072.json")).unwrap();
    let kept: Part = serde_json::from_str(&kept).unwrap();
    assert_eq!(kept, removed);
    assert_eq!(kept.alternates, ["NE5532", "NJM4558", "OPA2134"]);

    // Its rows are gone, and so is its place among the others'.
    let (more, fewer) = difference(&before, &database.dump().unwrap());
    assert_eq!(more, Vec::<String>::new());
    assert!(
        fewer.iter().all(|line| line.contains("'TL072'")),
        "{fewer:?}"
    );
    // The part, its ten parameters, whose eight of them are, and its
    // three alternates.
    assert_eq!(fewer.len(), 22, "{fewer:?}");
    let parts = all(&database).unwrap();
    assert_eq!(find(&parts, "NE5532").unwrap().alternates, ["OPA2134"]);
    assert_eq!(parts.len(), seed().len() - 1);

    // The seed is given once: opened again, the part is not back.
    drop(database);
    let mut database = Database::open(&repository.database()).unwrap();
    assert!(find(&all(&database).unwrap(), "TL072").is_err());

    // What the trash holds can be added again, and a second removal is
    // kept beside the first.
    let again = add(&mut database, kept, TODAY).unwrap();
    assert_eq!(again.alternates, ["NE5532", "NJM4558", "OPA2134"]);
    remove(&mut database, &repository, "TL072").unwrap();
    assert!(repository.trash_dir().join("parts/TL072-2.json").exists());
}

#[test]
fn a_database_from_before_there_were_parts_is_given_the_seed() {
    let directory = TempDir::new().unwrap();
    let repository = repository(&directory);
    drop(Database::open(&repository.database()).unwrap());
    // As schema 2 left it.
    let old = rusqlite::Connection::open(repository.database()).unwrap();
    old.execute_batch(
        "DROP TABLE part_live_param; DROP TABLE part_live; DROP TABLE unit_reading; DROP TABLE unit; DROP TABLE setting; DROP TABLE offer_quote; DROP TABLE offer_break; DROP TABLE offer; \
         DROP TABLE seller_front; DROP TABLE seller; DROP TABLE measurement; DROP TABLE measured; DROP TABLE sound; DROP TABLE reference; DROP TABLE part_alternate; \
         DROP TABLE part_param_from; DROP TABLE part_param; DROP TABLE part; ALTER TABLE model DROP COLUMN dialect; PRAGMA user_version = 2;",
    )
    .unwrap();
    drop(old);

    // Read without the backend it is the seed already, and is not touched.
    let before = fs::read(repository.database()).unwrap();
    assert_eq!(all_of(&repository).unwrap(), seed());
    assert_eq!(fs::read(repository.database()).unwrap(), before);

    let database = Database::open(&repository.database()).unwrap();
    assert_eq!(database.schema_version().unwrap(), Database::SCHEMA);
    assert_eq!(all(&database).unwrap(), seed());
}

#[test]
fn a_catalogue_from_before_takes_what_the_seed_gained_and_keeps_what_was_changed() {
    let directory = TempDir::new().unwrap();
    let repository = repository(&directory);
    let mut database = Database::open(&repository.database()).unwrap();
    // A new catalogue has all the seed has.
    assert_eq!(seed_gain(&all(&database).unwrap()), []);
    assert_eq!(take_seed(&mut database).unwrap(), []);

    // As it was before the heatsinks and the thermal figures came into
    // the seed, and with a rating its owner corrected.
    remove(&mut database, &repository, "HS-10").unwrap();
    remove(&mut database, &repository, "HS-5").unwrap();
    edit(
        &mut database,
        "MJL3281A",
        &Change {
            unset: vec!["tj_max".to_owned()],
            set: [("power".to_owned(), "180".to_owned())].into(),
            notes: Some("derated by hand".to_owned()),
            ..Change::default()
        },
    )
    .unwrap();
    let before = all(&database).unwrap();

    // Asking says what there is to gain and changes nothing.
    let gain = seed_gain(&before);
    let said: Vec<String> = gain.iter().map(daudio_core::parts::Gain::said).collect();
    assert_eq!(
        said,
        [
            "HS-10: a new record, heatsink",
            "HS-5: a new record, heatsink",
            "MJL3281A: tj_max=150"
        ]
    );
    assert_eq!(all(&database).unwrap(), before);

    // Taking it adds the records and the parameter, and leaves what was
    // changed as it is.
    assert_eq!(take_seed(&mut database).unwrap(), gain);
    let after = all(&database).unwrap();
    let whole = seed();
    for id in ["HS-10", "HS-5"] {
        assert_eq!(find(&after, id).unwrap(), find(&whole, id).unwrap());
    }
    let output = find(&after, "MJL3281A").unwrap();
    assert_eq!(output.params["tj_max"], "150");
    assert_eq!(output.params["power"], "180");
    assert_eq!(output.notes, "derated by hand");
    assert_eq!(after.len(), whole.len());
    // And then there is nothing more, and nothing is written.
    let bytes = fs::read(repository.database()).unwrap();
    assert_eq!(take_seed(&mut database).unwrap(), []);
    assert_eq!(fs::read(repository.database()).unwrap(), bytes);
}
