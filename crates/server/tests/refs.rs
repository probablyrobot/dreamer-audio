//! References: recording where a part's ratings and a circuit came from,
//! from files on this computer, and finding them from the part and from
//! the circuit that uses it. Everything is in a temporary directory, and
//! nothing is fetched.

use std::fs;
use std::path::{Path, PathBuf};

use daudio_core::circuit::Circuit;
use daudio_core::reference::{Kept, Reference, What, id_of};
use daudio_server::db::Database;
use daudio_server::git::Git;
use daudio_server::parts;
use daudio_server::projects::{Initialized, Repository};
use daudio_server::refs::{
    FILE_LIMIT, New, RefError, add_to_library, add_to_project, file_of, library, library_of,
    linked, of_project, remove_from_library, remove_from_project,
};
use tempfile::TempDir;

const TODAY: &str = "2027-01-02";
/// `shasum -a 256 fixtures/refs/small-signal-npn.txt`.
const FIXTURE_HASH: &str = "985eb16807532fbcb304da42ed9a054b51b79894019d0419e3d0a3bd78328b73";
const SHEET: &str = "https://www.example.com/datasheets/2n5088.pdf";

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/refs/small-signal-npn.txt")
}

/// A projects repository with the booster in it, and its database.
fn bench(directory: &TempDir) -> (Repository, Database, PathBuf, Circuit) {
    let git = Git::with_env(&[
        ("GIT_CONFIG_GLOBAL", "/dev/null"),
        ("GIT_CONFIG_NOSYSTEM", "1"),
    ]);
    let (Initialized::Created(repository) | Initialized::AlreadyThere(repository)) =
        Repository::init(&directory.path().join("projects"), &git).unwrap();
    let mut database = Database::open(&repository.database()).unwrap();
    // The parts these tests record a sheet for name none yet: the
    // seed's name their makers', and a catalogue's owner may have none.
    for id in ["2N5088", "TL071", "TL072"] {
        let none = daudio_core::parts::Change {
            datasheet: Some(String::new()),
            ..daudio_core::parts::Change::default()
        };
        parts::edit(&mut database, id, &none).unwrap();
    }
    let project = repository.projects_dir().join("booster");
    fs::create_dir_all(&project).unwrap();
    let text = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/circuits/booster.json"),
    )
    .unwrap();
    fs::write(project.join("circuit.json"), &text).unwrap();
    let circuit = Circuit::from_json(&text).unwrap();
    (repository, database, project, circuit)
}

fn sheet(part: &str, file: Option<PathBuf>) -> New {
    New {
        address: SHEET.to_owned(),
        what: What::Datasheet,
        title: "2N5088 small-signal NPN transistor".to_owned(),
        taken: "voltage, current, power, gain and pinout".to_owned(),
        part: Some(part.to_owned()),
        fetched: None,
        file,
    }
}

fn refusal<T: std::fmt::Debug>(result: Result<T, RefError>) -> String {
    match result {
        Err(RefError::Refused(problems)) => problems.join("; "),
        other => panic!("not refused: {other:?}"),
    }
}

#[test]
fn a_reference_for_a_part_is_found_from_the_part_and_from_the_circuit_that_uses_it() {
    let directory = TempDir::new().unwrap();
    let (repository, mut database, project, circuit) = bench(&directory);

    // Recorded from the file that was fetched.
    let added = add_to_library(
        &mut database,
        &repository,
        &sheet("2n5088", Some(fixture())),
        TODAY,
    )
    .unwrap();
    let reference = added.reference.clone();
    assert!(!added.replaced);
    assert_eq!(
        reference,
        Reference {
            id: id_of(SHEET),
            what: What::Datasheet,
            address: SHEET.to_owned(),
            title: "2N5088 small-signal NPN transistor".to_owned(),
            fetched: TODAY.to_owned(),
            hash: FIXTURE_HASH.to_owned(),
            size: 480,
            // A little text is kept in the database itself.
            kept: Kept::Database,
            file: String::new(),
            taken: "voltage, current, power, gain and pinout".to_owned(),
            part: "2N5088".to_owned(),
        }
    );
    assert_eq!(
        database
            .reference_text(&reference.id, "2n5088")
            .unwrap()
            .unwrap(),
        fs::read_to_string(fixture()).unwrap()
    );
    assert!(!repository.root().join("refs").exists());
    // The part had no datasheet's address, and has this one now.
    assert_eq!(added.notes, ["2N5088's datasheet is now this address"]);
    let catalogue = parts::all(&database).unwrap();
    assert_eq!(parts::find(&catalogue, "2N5088").unwrap().datasheet, SHEET);
    assert_eq!(
        added.text(),
        format!(
            "recorded {id} (datasheet)\n  title: 2N5088 small-signal NPN transistor\n  address: \
             {SHEET}\n  part: 2N5088\n  fetched: 2027-01-02\n  taken: voltage, current, power, \
             gain and pinout\n  sha256: {FIXTURE_HASH}\n  size: 480 bytes\n  kept: in the \
             database\nnote: 2N5088's datasheet is now this address\n",
            id = reference.id
        )
    );

    // From the part.
    let (all, notes) = library(&database).unwrap();
    assert!(notes.is_empty());
    let of_part: Vec<&Reference> = all.iter().filter(|r| r.part == "2N5088").collect();
    assert_eq!(of_part, [&reference]);

    // From the circuit that uses it: the booster's Q1 is a 2N5088.
    let found = linked(&catalogue, &all, &of_project(&project).unwrap(), &circuit);
    assert_eq!(found.components.keys().collect::<Vec<_>>(), ["Q1"]);
    let q1 = &found.components["Q1"];
    assert!(q1.known);
    assert_eq!((q1.part.as_str(), q1.datasheet.as_str()), ("2N5088", SHEET));
    assert_eq!(q1.references, std::slice::from_ref(&reference));
    assert_eq!(found.of_parts(), [&reference]);
    assert!(found.project.is_empty());

    // Read without the backend, it is the same.
    drop(database);
    assert_eq!(
        library_of(&repository).unwrap().0,
        std::slice::from_ref(&reference)
    );

    // The same again writes nothing.
    let before = fs::read(repository.database()).unwrap();
    let mut database = Database::open(&repository.database()).unwrap();
    let again = add_to_library(
        &mut database,
        &repository,
        &sheet("2N5088", Some(fixture())),
        TODAY,
    )
    .unwrap();
    assert!(again.replaced && again.notes.is_empty());
    drop(database);
    assert_eq!(fs::read(repository.database()).unwrap(), before);
}

#[test]
fn what_was_fetched_is_kept_by_its_size_and_a_change_is_noticed() {
    let directory = TempDir::new().unwrap();
    let (repository, mut database, _, _) = bench(&directory);
    let id = id_of(SHEET);

    // Something that is not text goes to a file of refs/.
    let pdf = directory.path().join("Sheet One.PDF");
    fs::write(&pdf, b"%PDF-1.7\n\x00\x01\x02 not text").unwrap();
    let added = add_to_library(
        &mut database,
        &repository,
        &sheet("2N5088", Some(pdf.clone())),
        TODAY,
    )
    .unwrap();
    assert_eq!(added.reference.kept, Kept::File);
    assert_eq!(added.reference.file, format!("{id}.pdf"));
    let kept = repository.root().join("refs").join(format!("{id}.pdf"));
    assert_eq!(fs::read(&kept).unwrap(), fs::read(&pdf).unwrap());
    assert_eq!(
        file_of(repository.root(), &added.reference),
        Some(kept.clone())
    );
    assert_eq!(database.reference_text(&id, "2N5088").unwrap(), None);

    // Fetched again and different: said, and the record is the new one.
    fs::write(&pdf, b"%PDF-1.7\n\x00\x01\x02 revised").unwrap();
    let later = New {
        fetched: Some("2027-01-01".to_owned()),
        ..sheet("2N5088", Some(pdf.clone()))
    };
    let again = add_to_library(&mut database, &repository, &later, TODAY).unwrap();
    assert!(again.replaced);
    assert_eq!(
        again.notes,
        [
            "what is at the address is not what was fetched on 2027-01-02: its hash differs. What \
          was taken from it then may no longer be what it says"
        ]
    );
    assert_eq!(again.reference.fetched, "2027-01-01");
    assert_ne!(again.reference.hash, added.reference.hash);
    assert_eq!(fs::read(&kept).unwrap(), fs::read(&pdf).unwrap());

    // Recorded with no file at all, only the address is kept, and the
    // file that was is in the trash.
    let bare = add_to_library(&mut database, &repository, &sheet("2N5088", None), TODAY).unwrap();
    assert_eq!(
        (bare.reference.kept, bare.reference.hash.as_str()),
        (Kept::Nowhere, "")
    );
    assert!(!kept.exists());
    assert!(
        repository
            .trash_dir()
            .join("refs")
            .join(format!("{id}.pdf"))
            .exists()
    );

    // Above the limit only the address and the hash are kept.
    let large = directory.path().join("large.pdf");
    fs::write(&large, vec![0_u8; usize::try_from(FILE_LIMIT).unwrap() + 1]).unwrap();
    let big = add_to_library(
        &mut database,
        &repository,
        &sheet("2N5088", Some(large)),
        TODAY,
    )
    .unwrap();
    assert_eq!(big.reference.kept, Kept::Nowhere);
    assert_eq!(big.reference.size, FILE_LIMIT + 1);
    assert_eq!(big.reference.hash.len(), 64);
    assert_eq!(
        big.notes,
        ["it is 16.0 MB, above the 16.0 MB that are kept: only its address and hash are"]
    );
    assert!(!kept.exists());
}

#[test]
fn a_projects_own_references_are_in_its_folder_and_go_to_the_trash() {
    let directory = TempDir::new().unwrap();
    let (repository, database, project, circuit) = bench(&directory);
    let address = "https://www.example.org/articles/one-transistor-boosters";
    let new = New {
        address: address.to_owned(),
        what: What::Article,
        title: "One-transistor boosters".to_owned(),
        taken: "the circuit, and the choice of the emitter resistor".to_owned(),
        file: Some(fixture()),
        ..New::default()
    };
    let added = add_to_project(&project, &new, TODAY).unwrap();
    let id = id_of(address);
    assert_eq!(added.reference.kept, Kept::File);
    assert_eq!(added.reference.file, format!("{id}.txt"));
    assert_eq!(added.reference.hash, FIXTURE_HASH);
    assert_eq!(
        fs::read(project.join("refs").join(format!("{id}.txt"))).unwrap(),
        fs::read(fixture()).unwrap()
    );
    let listed = fs::read_to_string(project.join("refs.json")).unwrap();
    assert!(
        listed.contains(&format!("\"address\": \"{address}\"")),
        "{listed}"
    );
    // Nothing of it is in the database.
    assert!(library(&database).unwrap().0.is_empty());

    // It is found from the project.
    let own = of_project(&project).unwrap();
    assert_eq!(own.references, std::slice::from_ref(&added.reference));
    let found = linked(&parts::all(&database).unwrap(), &[], &own, &circuit);
    assert_eq!(found.project, std::slice::from_ref(&added.reference));
    // The part is known, though nothing is recorded for it yet.
    assert!(found.components["Q1"].known && found.components["Q1"].datasheet.is_empty());

    // The same file's text again leaves the list's bytes alone.
    add_to_project(&project, &new, TODAY).unwrap();
    assert_eq!(
        fs::read_to_string(project.join("refs.json")).unwrap(),
        listed
    );

    // A part's reference is not a project's.
    assert_eq!(
        refusal(add_to_project(&project, &sheet("2N5088", None), TODAY)),
        "a reference about a part is the catalogue's, for every project, and not one project's"
    );

    let removed = remove_from_project(&repository, &project, &id).unwrap();
    assert_eq!(removed, added.reference);
    assert!(of_project(&project).unwrap().references.is_empty());
    assert!(!project.join("refs").join(format!("{id}.txt")).exists());
    let trash = repository.trash_dir().join("refs");
    assert!(trash.join(format!("{id}.txt")).exists() && trash.join(format!("{id}.json")).exists());
    assert_eq!(
        refusal(remove_from_project(&repository, &project, &id)),
        format!("there is no reference {id} in the project")
    );
}

#[test]
fn what_cannot_be_recorded_is_refused_and_nothing_is_written() {
    let directory = TempDir::new().unwrap();
    let (repository, mut database, _, _) = bench(&directory);
    let before = database.dump().unwrap();
    let empty = directory.path().join("empty.pdf");
    fs::write(&empty, b"").unwrap();

    let with = |change: fn(&mut New)| {
        let mut new = sheet("2N5088", None);
        change(&mut new);
        new
    };
    for (new, why) in [
        (
            with(|new| new.part = Some("2N5088X".to_owned())),
            "there is no part with the id 2N5088X; there is 2N5088".to_owned(),
        ),
        (
            with(|new| new.part = None),
            "say which part the reference is about".to_owned(),
        ),
        (
            with(|new| "file:///etc/passwd".clone_into(&mut new.address)),
            "a reference's address begins http:// or https:// and has no spaces: it is where \
             the thing was fetched from; a file that came from this computer and has no \
             address is file:NAME"
                .to_owned(),
        ),
        (
            with(|new| new.title.clear()),
            "a reference has a title: what the page or the file calls itself".to_owned(),
        ),
        (
            with(|new| new.fetched = Some("last week".to_owned())),
            "the day it was fetched is written as 2027-01-31, and `last week` is not one"
                .to_owned(),
        ),
        (
            with(|new| new.fetched = Some("2027-01-03".to_owned())),
            "2027-01-03 is not yet: a reference is fetched before it is recorded".to_owned(),
        ),
        (
            with(|new| new.file = Some(PathBuf::from("sheet.pdf"))),
            "sheet.pdf is not a whole path: give the file that was fetched from the root down"
                .to_owned(),
        ),
        (
            sheet("2N5088", Some(empty.clone())),
            format!("{} is empty: nothing was fetched into it", empty.display()),
        ),
        (
            sheet("2N5088", Some(directory.path().to_owned())),
            format!("{} is not a file", directory.path().display()),
        ),
    ] {
        assert_eq!(
            refusal(add_to_library(&mut database, &repository, &new, TODAY)),
            why
        );
    }
    let missing = sheet("2N5088", Some(directory.path().join("nothing.pdf")));
    assert!(matches!(
        add_to_library(&mut database, &repository, &missing, TODAY),
        Err(RefError::Io(_))
    ));
    assert_eq!(
        refusal(remove_from_library(
            &mut database,
            &repository,
            "0000000000",
            None
        )),
        "there is no reference 0000000000"
    );
    assert_eq!(database.dump().unwrap(), before);
    assert!(!repository.root().join("refs").exists());
    assert!(!repository.trash_dir().join("refs").exists());
}

#[test]
fn one_address_serves_several_parts_and_is_removed_for_each() {
    let directory = TempDir::new().unwrap();
    let (repository, mut database, _, _) = bench(&directory);
    let pdf = directory.path().join("tl07x.pdf");
    fs::write(&pdf, b"%PDF-1.7\n\x00 one sheet for the family").unwrap();
    for part in ["TL071", "TL072"] {
        add_to_library(
            &mut database,
            &repository,
            &sheet(part, Some(pdf.clone())),
            TODAY,
        )
        .unwrap();
    }
    let id = id_of(SHEET);
    let kept = repository.root().join("refs").join(format!("{id}.pdf"));
    assert_eq!(library(&database).unwrap().0.len(), 2);
    assert_eq!(
        refusal(remove_from_library(&mut database, &repository, &id, None)),
        format!("{id} is recorded for TL071 and TL072: say which part's to remove")
    );

    // Removed for one, the file the other keeps stays.
    let removed = remove_from_library(&mut database, &repository, &id, Some("tl071")).unwrap();
    assert_eq!(removed.part, "TL071");
    assert!(kept.exists());
    let trash = repository.trash_dir().join("refs");
    assert!(trash.join(format!("{id}.json")).exists());
    assert!(!trash.join(format!("{id}.pdf")).exists());
    // Removed for the last, it goes too.
    remove_from_library(&mut database, &repository, &id, None).unwrap();
    assert!(!kept.exists() && trash.join(format!("{id}.pdf")).exists());
    assert!(trash.join(format!("{id}-2.json")).exists());
    assert!(library(&database).unwrap().0.is_empty());
    // The parts keep the datasheet's address they were given.
    let catalogue = parts::all(&database).unwrap();
    assert_eq!(parts::find(&catalogue, "TL072").unwrap().datasheet, SHEET);

    // A reference kept as text takes its text to the trash with it.
    let text = add_to_library(
        &mut database,
        &repository,
        &sheet("2N5088", Some(fixture())),
        TODAY,
    )
    .unwrap();
    assert_eq!(text.reference.kept, Kept::Database);
    remove_from_library(&mut database, &repository, &id, None).unwrap();
    let record = fs::read_to_string(trash.join(format!("{id}-3.json"))).unwrap();
    assert!(record.contains("ABSOLUTE MAXIMUM RATINGS"), "{record}");
}

#[test]
fn a_row_from_elsewhere_cannot_name_a_file_outside() {
    let directory = TempDir::new().unwrap();
    let (repository, mut database, _, _) = bench(&directory);
    let sound = Reference {
        id: id_of(SHEET),
        what: What::Datasheet,
        address: SHEET.to_owned(),
        title: "A sheet".to_owned(),
        fetched: TODAY.to_owned(),
        part: "2N5088".to_owned(),
        ..Reference::default()
    };
    let outside = Reference {
        id: id_of("https://www.example.com/x"),
        address: "https://www.example.com/x".to_owned(),
        kept: Kept::File,
        file: "../../outside.pdf".to_owned(),
        ..sound.clone()
    };
    let script = Reference {
        id: id_of("javascript:alert(1)"),
        address: "javascript:alert(1)".to_owned(),
        ..sound.clone()
    };
    for row in [&sound, &outside, &script] {
        database.put_reference(row, "").unwrap();
    }
    let (read, notes) = library(&database).unwrap();
    assert_eq!(read, [sound]);
    assert_eq!(notes.len(), 2, "{notes:?}");
    assert!(
        notes
            .iter()
            .any(|note| note.contains("the name is only a name"))
    );
    assert!(
        notes
            .iter()
            .any(|note| note.contains("address begins http://"))
    );
    assert_eq!(file_of(repository.root(), &outside), None);
    // And it cannot be removed into moving a file it does not have.
    assert!(remove_from_library(&mut database, &repository, &outside.id, None).is_err());
}
