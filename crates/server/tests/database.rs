//! `bench.sqlite`: migrations, a quiet file, the dump and the search index.

mod common;

use std::fs;

use common::{Bench, connect, event_where, path};
use daudio_core::Event;
use daudio_server::client;
use daudio_server::db::{Database, DbError, SearchSource};
use serde_json::json;
use tempfile::TempDir;

fn source(project: &str, notes: &str, parts: &str) -> SearchSource {
    SearchSource {
        path: path(project),
        notes: notes.to_owned(),
        parts: parts.to_owned(),
    }
}

fn library() -> Vec<SearchSource> {
    vec![
        source(
            "pedals/fuzz face",
            "Germanium, biased by ear.",
            "Q1 AC128 R1 33k",
        ),
        source(
            "pedals/tremolo",
            "An optical tremolo. No fuzz here.",
            "U1 TL072 LDR1",
        ),
        source("amps/5F2-A", "Single-ended, one 6V6.", "V1 12AX7 V2 6V6GT"),
    ]
}

/// The names of what is in `dir`, sorted.
fn files(dir: &TempDir) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn a_second_open_and_close_leaves_the_file_byte_identical() {
    let dir = TempDir::new().unwrap();
    let file = dir.path().join("bench.sqlite");

    let mut database = Database::open(&file).unwrap();
    assert_eq!(database.schema_version().unwrap(), Database::SCHEMA);
    assert_eq!(database.refresh_search(&library()).unwrap(), 3);
    database.close().unwrap();
    // No side files are left beside it.
    assert_eq!(files(&dir), ["bench.sqlite"]);
    let first = fs::read(&file).unwrap();

    // Opening and closing changes nothing.
    Database::open(&file).unwrap().close().unwrap();
    assert_eq!(fs::read(&file).unwrap(), first);

    // Nor does using it without changing anything: reading, searching,
    // dumping, and an index refresh that finds nothing stale.
    let mut database = Database::open(&file).unwrap();
    assert_eq!(database.refresh_search(&library()).unwrap(), 0);
    assert_eq!(database.search("fuzz", 10).unwrap().len(), 2);
    database.dump().unwrap();
    database.close().unwrap();
    assert_eq!(fs::read(&file).unwrap(), first);
    assert_eq!(files(&dir), ["bench.sqlite"]);

    // Reading it only, as the diff does, changes nothing either.
    Database::open_read_only(&file).unwrap().dump().unwrap();
    assert_eq!(fs::read(&file).unwrap(), first);
    assert_eq!(files(&dir), ["bench.sqlite"]);
}

#[test]
fn a_database_from_a_newer_app_or_from_something_else_is_refused() {
    let dir = TempDir::new().unwrap();
    let file = dir.path().join("bench.sqlite");
    Database::open(&file).unwrap().close().unwrap();

    let raw = rusqlite::Connection::open(&file).unwrap();
    raw.pragma_update(None, "user_version", Database::SCHEMA + 1)
        .unwrap();
    raw.close().unwrap();
    let before = fs::read(&file).unwrap();
    let Err(error) = Database::open(&file) else {
        panic!("a newer database was opened");
    };
    assert!(matches!(error, DbError::Newer { found, supported }
        if found == Database::SCHEMA + 1 && supported == Database::SCHEMA));
    assert!(error.to_string().contains("newer dreamer-audio"), "{error}");
    assert!(matches!(
        Database::open_read_only(&file),
        Err(DbError::Newer { .. })
    ));
    assert_eq!(fs::read(&file).unwrap(), before);

    // Somebody else's database is not migrated into ours.
    let other = dir.path().join("other.sqlite");
    let raw = rusqlite::Connection::open(&other).unwrap();
    raw.execute_batch("CREATE TABLE theirs (a); INSERT INTO theirs VALUES (1);")
        .unwrap();
    raw.close().unwrap();
    let before = fs::read(&other).unwrap();
    assert!(matches!(Database::open(&other), Err(DbError::NotOurs)));
    assert_eq!(fs::read(&other).unwrap(), before);

    // Nor is a file that is no database at all.
    let text = dir.path().join("notes.sqlite");
    fs::write(&text, "this is not a database, it is a sentence\n").unwrap();
    assert!(matches!(Database::open(&text), Err(DbError::Sqlite(_))));
    assert_eq!(
        fs::read_to_string(&text).unwrap(),
        "this is not a database, it is a sentence\n"
    );
}

#[test]
fn search_finds_names_notes_and_parts_and_follows_the_files() {
    let dir = TempDir::new().unwrap();
    let mut database = Database::open(&dir.path().join("bench.sqlite")).unwrap();
    database.refresh_search(&library()).unwrap();
    let found = |database: &Database, query: &str| -> Vec<String> {
        database
            .search(query, 10)
            .unwrap()
            .into_iter()
            .map(|hit| hit.path.to_string())
            .collect()
    };

    // A name counts for more than a mention in the notes.
    assert_eq!(
        found(&database, "fuzz"),
        ["pedals/fuzz face", "pedals/tremolo"]
    );
    // Parts, by prefix, without regard to case.
    assert_eq!(found(&database, "ac12"), ["pedals/fuzz face"]);
    assert_eq!(found(&database, "6v6"), ["amps/5F2-A"]);
    // Every word must be there.
    assert_eq!(found(&database, "fuzz germanium"), ["pedals/fuzz face"]);
    assert_eq!(found(&database, "fuzz 12ax7"), [] as [&str; 0]);
    // What is typed is words, never query syntax.
    assert_eq!(
        found(&database, "\"fuzz"),
        ["pedals/fuzz face", "pedals/tremolo"]
    );
    assert_eq!(found(&database, "fuzz OR"), [] as [&str; 0]);
    assert_eq!(found(&database, "  "), [] as [&str; 0]);
    let hit = &database.search("germanium", 10).unwrap()[0];
    assert_eq!(hit.excerpt, "[Germanium], biased by ear.");

    // One project changed, one renamed, one gone: only those are written.
    let now = vec![
        source("pedals/fuzz face", "Silicon now.", "Q1 BC108 R1 33k"),
        source(
            "pedals/vibrato",
            "An optical tremolo. No fuzz here.",
            "U1 TL072 LDR1",
        ),
    ];
    assert_eq!(database.refresh_search(&now).unwrap(), 4);
    assert_eq!(database.refresh_search(&now).unwrap(), 0);
    assert_eq!(found(&database, "germanium"), [] as [&str; 0]);
    assert_eq!(found(&database, "silicon bc108"), ["pedals/fuzz face"]);
    assert_eq!(found(&database, "tremolo"), ["pedals/vibrato"]);
    assert_eq!(found(&database, "6v6"), [] as [&str; 0]);
}

#[test]
fn the_dump_is_text_and_the_same_for_the_same_rows() {
    let dir = TempDir::new().unwrap();
    let one = Database::open(&dir.path().join("one.sqlite")).unwrap();
    let empty = one.dump().unwrap();
    assert!(
        empty.starts_with(&format!(
            "-- dreamer-audio database, schema {}\n",
            Database::SCHEMA
        )),
        "{empty}"
    );
    assert!(empty.contains("CREATE TABLE indexed_project"), "{empty}");
    // A new database holds nothing but the seeds of parts and sellers.
    assert!(
        empty
            .lines()
            .filter(|line| line.starts_with("INSERT"))
            .all(|line| line.starts_with("INSERT INTO \"part")
                || line.starts_with("INSERT INTO \"seller")),
        "{empty}"
    );
    assert!(
        empty.contains(
            "\nINSERT INTO \"seller_front\" VALUES('reichelt', 0, 'www.reichelt.de', 'DE', 'EUR', "
        ),
        "{empty}"
    );
    assert!(
        empty.contains("\nINSERT INTO \"part_param\" VALUES('TL072', 'supply_max', '42');\n"),
        "{empty}"
    );
    // FTS5's internal tables are not shown.
    assert!(!empty.contains("search_data"), "{empty}");

    // The same rows, arrived at in a different order, dump the same.
    let mut one = one;
    one.refresh_search(&library()).unwrap();
    let mut two = Database::open(&dir.path().join("two.sqlite")).unwrap();
    let mut reversed = library();
    reversed.reverse();
    two.refresh_search(&reversed[..1]).unwrap();
    two.refresh_search(&reversed).unwrap();
    let dump = one.dump().unwrap();
    assert_eq!(dump, two.dump().unwrap());

    let rows: Vec<&str> = dump
        .lines()
        .filter(|line| {
            line.starts_with("INSERT")
                && !line.starts_with("INSERT INTO \"part")
                && !line.starts_with("INSERT INTO \"seller")
        })
        .collect();
    assert_eq!(rows.len(), 6);
    assert!(rows[0].starts_with("INSERT INTO \"indexed_project\" VALUES('amps/5F2-A', '"));
    assert_eq!(
        rows[4],
        "INSERT INTO \"search\" VALUES('pedals/fuzz face', 'fuzz face', \
         'Germanium, biased by ear.', 'Q1 AC128 R1 33k');"
    );

    // Quotes and line breaks stay inside one line of the dump.
    let odd = [source("it's", "two\nlines", "")];
    two.refresh_search(&odd).unwrap();
    let dump = two.dump().unwrap();
    assert!(
        dump.contains("VALUES('it''s', 'it''s', 'two' || char(10) || 'lines', '');"),
        "{dump}"
    );
}

#[tokio::test]
async fn the_backend_keeps_the_index_in_step_with_the_files() {
    let bench = Bench::new();
    let server = bench.start().await;
    let info = server.info().clone();
    let search = async |query: &str| -> Vec<String> {
        let found = client::get(&info, &format!("/api/search?q={query}"))
            .await
            .unwrap();
        found["hits"]
            .as_array()
            .unwrap()
            .iter()
            .map(|hit| hit["path"].as_str().unwrap().to_owned())
            .collect()
    };

    // Indexed when the backend starts.
    assert_eq!(search("fuzz").await, ["pedals/fuzz"]);
    assert_eq!(search("am").await, ["amp"]);

    // An operation through the backend.
    let op = json!({ "op": "rename", "path": "amp", "name": "champ" });
    client::post(&info, "/api/projects/op", &op).await.unwrap();
    assert_eq!(search("champ").await, ["champ"]);
    // Its notes still carry the old name as their heading, so that finds it too.
    assert_eq!(search("amp").await, ["champ"]);

    // Notes and a circuit written behind its back.
    let mut socket = connect(&server).await;
    let fuzz = bench.store().directory(&path("pedals/fuzz"));
    fs::write(fuzz.join("notes.md"), "# fuzz\nGated and spitty.\n").unwrap();
    fs::write(
        fuzz.join("circuit.json"),
        r#"{"format": 1, "components": [{"ref": "Q1", "kind": "npn", "model": "QN_SMALL", "part": "2N5088", "pins": {}}]}"#,
    )
    .unwrap();
    event_where(&mut socket, |event| *event == Event::ProjectsChanged).await;
    assert_eq!(search("spitty").await, ["pedals/fuzz"]);
    assert_eq!(search("2n50").await, ["pedals/fuzz"]);

    // Stopped cleanly: the file alone, and a second run changes nothing.
    server.shutdown().await.unwrap();
    let database = bench.projects.path().join("bench.sqlite");
    assert!(!bench.projects.path().join("bench.sqlite-journal").exists());
    assert!(!bench.projects.path().join("bench.sqlite-wal").exists());
    let before = fs::read(&database).unwrap();
    let server = bench.start().await;
    server.shutdown().await.unwrap();
    assert_eq!(fs::read(&database).unwrap(), before);
}
