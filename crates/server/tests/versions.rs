//! Versions of a projects repository, against a bare repository in a
//! temporary directory: status, commit, push, pull, and the diverged case.

mod common;

use std::fs;
use std::path::Path;

use common::{git, path};
use daudio_core::ProjectPath;
use daudio_server::git::Git;
use daudio_server::projects::{
    Change, Committed, Distance, Repository, Start, Store, Synced, VersionError, Versions,
};
use tempfile::TempDir;

/// A group of changes, flattened for comparing: project, what happened to
/// it, and its files.
type Summary<'a> = (Option<String>, Change, Vec<(&'a str, Change)>);

/// One working copy.
struct Copy {
    store: Store,
    versions: Versions,
}

impl Copy {
    fn at(root: &Path) -> Self {
        let repository = Repository::open(root).unwrap().unwrap();
        Self {
            store: Store::new(repository.clone()),
            versions: Versions::new(repository, git()),
        }
    }

    fn root(&self) -> &Path {
        self.store.repository().root()
    }

    fn git(&self, arguments: &[&str]) -> String {
        git().run(self.root(), arguments).unwrap()
    }

    fn log(&self) -> Vec<String> {
        self.git(&["log", "--format=%s"])
            .lines()
            .map(str::to_owned)
            .collect()
    }

    fn write(&self, project: &str, file: &str, text: &str) {
        fs::write(self.store.directory(&path(project)).join(file), text).unwrap();
    }
}

/// A bare remote, and two working copies of one projects repository: the
/// first made here, the second cloned from the remote.
struct World {
    _dir: TempDir,
    here: Copy,
    there: Copy,
}

fn world() -> World {
    let dir = TempDir::new().unwrap();
    let git: Git = git();
    let remote = dir.path().join("remote.git");
    fs::create_dir(&remote).unwrap();
    git.run(
        &remote,
        &["init", "--quiet", "--bare", "--initial-branch=main"],
    )
    .unwrap();

    Repository::init(&dir.path().join("here"), &git).unwrap();
    let here = Copy::at(&dir.path().join("here"));
    here.versions.set_remote(remote.to_str().unwrap()).unwrap();
    assert_eq!(
        here.versions.sync().unwrap(),
        Synced {
            pulled: 0,
            pushed: 1
        }
    );

    git.run(
        dir.path(),
        &["clone", "--quiet", remote.to_str().unwrap(), "there"],
    )
    .unwrap();
    let there = Copy::at(&dir.path().join("there"));
    World {
        _dir: dir,
        here,
        there,
    }
}

#[test]
fn status_groups_changes_by_project() {
    let world = world();
    let here = &world.here;
    let status = here.versions.status().unwrap();
    assert_eq!(status.branch, "main");
    assert!(status.remote.as_deref().unwrap().ends_with("remote.git"));
    assert_eq!(
        status.distance,
        Some(Distance {
            ahead: 0,
            behind: 0
        })
    );
    assert_eq!(status.changes, []);

    here.store
        .create(&path("pedals"), "fuzz", &Start::Empty)
        .unwrap();
    here.store
        .create(&ProjectPath::root(), "amp", &Start::Empty)
        .unwrap();
    here.versions.commit(None, Some("Two projects")).unwrap();

    here.write("pedals/fuzz", "notes.md", "# Fuzz\nNPN this time.\n");
    fs::create_dir(here.store.directory(&path("pedals/fuzz")).join("audio")).unwrap();
    here.write("pedals/fuzz", "audio/riff.wav", "RIFF");
    here.store
        .create(&path("pedals"), "tremolo", &Start::Empty)
        .unwrap();
    here.store.delete(&path("amp")).unwrap();
    fs::write(here.root().join("bench.sqlite"), "db").unwrap();

    let changes = here.versions.status().unwrap().changes;
    let summary: Vec<Summary> = changes
        .iter()
        .map(|group| {
            (
                group.project.as_ref().map(ToString::to_string),
                group.change,
                group
                    .files
                    .iter()
                    .map(|file| (file.path.as_str(), file.change))
                    .collect(),
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            (
                None,
                Change::Modified,
                vec![("bench.sqlite", Change::Added)]
            ),
            (
                Some("amp".into()),
                Change::Deleted,
                vec![
                    ("projects/amp/analysis.json", Change::Deleted),
                    ("projects/amp/circuit.json", Change::Deleted),
                    ("projects/amp/notes.md", Change::Deleted),
                ]
            ),
            (
                Some("pedals/fuzz".into()),
                Change::Modified,
                vec![
                    ("projects/pedals/fuzz/audio/riff.wav", Change::Added),
                    ("projects/pedals/fuzz/notes.md", Change::Modified),
                ]
            ),
            (
                Some("pedals/tremolo".into()),
                Change::Added,
                vec![
                    ("projects/pedals/tremolo/analysis.json", Change::Added),
                    ("projects/pedals/tremolo/circuit.json", Change::Added),
                    ("projects/pedals/tremolo/notes.md", Change::Added),
                ]
            ),
        ]
    );
}

#[test]
fn commit_takes_one_project_and_the_database_and_writes_its_message() {
    let world = world();
    let here = &world.here;
    here.store
        .create(&path("pedals"), "fuzz", &Start::Empty)
        .unwrap();
    here.store
        .create(&ProjectPath::root(), "amp", &Start::Empty)
        .unwrap();
    fs::write(here.root().join("bench.sqlite"), "db").unwrap();
    fs::write(here.root().join("README.md"), "mine\n").unwrap();

    // One project: its files and the database, nothing else.
    let Committed::Commit { id, message } = here
        .versions
        .commit(Some(&path("pedals/fuzz")), None)
        .unwrap()
    else {
        panic!("nothing committed");
    };
    assert_eq!(
        message,
        "Add pedals/fuzz\n\n- Update the database\n- Add pedals/fuzz"
    );
    assert_eq!(id, here.git(&["rev-parse", "--short", "HEAD"]).trim());
    let committed: Vec<String> = here
        .git(&["show", "--format=", "--name-only", "HEAD"])
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(
        committed,
        [
            "bench.sqlite",
            "projects/pedals/fuzz/analysis.json",
            "projects/pedals/fuzz/circuit.json",
            "projects/pedals/fuzz/notes.md",
        ]
    );
    let left: Vec<Option<String>> = here
        .versions
        .status()
        .unwrap()
        .changes
        .iter()
        .map(|group| group.project.as_ref().map(ToString::to_string))
        .collect();
    assert_eq!(left, [None, Some("amp".into())]);

    // A message of the user's own, and everything that is left.
    let all = here
        .versions
        .commit(None, Some("The amp, and my README"))
        .unwrap();
    assert!(
        matches!(all, Committed::Commit { message, .. } if message == "The amp, and my README")
    );
    assert_eq!(here.versions.status().unwrap().changes, []);
    assert_eq!(
        here.versions.commit(None, None).unwrap(),
        Committed::Nothing
    );

    // A change, a folder of projects, a deletion.
    here.write(
        "pedals/fuzz",
        "circuit.json",
        "{\"format\": 1, \"parts\": [1], \"nets\": []}\n",
    );
    here.write("pedals/fuzz", "notes.md", "# fuzz\nBiased by ear.\n");
    here.store
        .create(&path("pedals"), "tremolo", &Start::Empty)
        .unwrap();
    here.versions.commit(Some(&path("pedals")), None).unwrap();
    here.store.delete(&path("amp")).unwrap();
    here.versions.commit(Some(&path("amp")), None).unwrap();
    assert_eq!(
        here.log(),
        [
            "Delete amp",
            "Change 2 projects",
            "The amp, and my README",
            "Add pedals/fuzz",
            "Start the projects repository",
        ]
    );
    let body = here.git(&["log", "-1", "--skip=1", "--format=%b"]);
    assert_eq!(
        body.trim(),
        "- Change pedals/fuzz: circuit and notes\n- Add pedals/tremolo"
    );
    // No attribution of any kind is added to a message.
    let everything = here.git(&["log", "--format=%B"]);
    assert!(!everything.to_lowercase().contains("co-authored"));
    assert!(!everything.to_lowercase().contains("generated"));

    let unknown = here.versions.commit(Some(&path("nope")), None);
    assert!(matches!(unknown, Err(VersionError::NoSuchProject(_))));
}

#[test]
fn sync_pushes_and_pulls_by_fast_forward() {
    let world = world();
    let (here, there) = (&world.here, &world.there);

    // Push from here.
    here.store
        .create(&path("pedals"), "fuzz", &Start::Empty)
        .unwrap();
    here.versions.commit(None, None).unwrap();
    assert_eq!(
        here.versions.status().unwrap().distance,
        Some(Distance {
            ahead: 1,
            behind: 0
        })
    );
    assert_eq!(
        here.versions.sync().unwrap(),
        Synced {
            pulled: 0,
            pushed: 1
        }
    );

    // Pull there, change it, push back.
    assert_eq!(
        there.versions.sync().unwrap(),
        Synced {
            pulled: 1,
            pushed: 0
        }
    );
    assert!(
        there
            .store
            .directory(&path("pedals/fuzz"))
            .join("circuit.json")
            .is_file()
    );
    there.write(
        "pedals/fuzz",
        "notes.md",
        "# fuzz\nFrom the other machine.\n",
    );
    there.versions.commit(None, None).unwrap();
    assert_eq!(
        there.versions.sync().unwrap(),
        Synced {
            pulled: 0,
            pushed: 1
        }
    );

    // Here it arrives by fast-forward, beside an uncommitted change to
    // another file, which is kept.
    here.write(
        "pedals/fuzz",
        "analysis.json",
        "{\"format\": 1, \"analyses\": [1]}\n",
    );
    assert_eq!(
        here.versions.sync().unwrap(),
        Synced {
            pulled: 1,
            pushed: 0
        }
    );
    let notes = fs::read_to_string(here.store.directory(&path("pedals/fuzz")).join("notes.md"));
    assert_eq!(notes.unwrap(), "# fuzz\nFrom the other machine.\n");
    assert_eq!(here.versions.status().unwrap().changes.len(), 1);
    assert_eq!(here.log()[0], "Change pedals/fuzz: notes");

    // Nothing to do is not an error.
    assert_eq!(
        here.versions.sync().unwrap(),
        Synced {
            pulled: 0,
            pushed: 0
        }
    );
}

#[test]
fn a_diverged_history_stops_and_changes_nothing() {
    let world = world();
    let (here, there) = (&world.here, &world.there);
    here.store
        .create(&ProjectPath::root(), "amp", &Start::Empty)
        .unwrap();
    here.versions.commit(None, None).unwrap();
    there
        .store
        .create(&ProjectPath::root(), "fuzz", &Start::Empty)
        .unwrap();
    there.versions.commit(None, None).unwrap();
    there.versions.sync().unwrap();

    let head = here.git(&["rev-parse", "HEAD"]);
    let error = here.versions.sync().unwrap_err();
    let VersionError::Diverged(distance) = &error else {
        panic!("{error}");
    };
    assert_eq!(
        *distance,
        Distance {
            ahead: 1,
            behind: 1
        }
    );
    let message = error.to_string();
    assert!(message.contains("have diverged"), "{message}");
    assert!(message.contains("Nothing was changed"), "{message}");
    assert!(message.contains("git pull --rebase"), "{message}");

    // Nothing was merged, and nothing was pushed over the other side.
    assert_eq!(here.git(&["rev-parse", "HEAD"]), head);
    assert_eq!(here.versions.status().unwrap().changes, []);
    assert!(!here.store.directory(&path("fuzz")).exists());
    assert_eq!(
        there.git(&["rev-parse", "HEAD"]),
        there.git(&["rev-parse", "origin/main"])
    );
    assert_eq!(there.versions.sync().unwrap().pulled, 0);

    // Once the user has brought them together, sync goes on.
    here.git(&[
        "-c",
        "user.name=t",
        "-c",
        "user.email=t@t",
        "pull",
        "--quiet",
        "--rebase",
    ]);
    assert_eq!(
        here.versions.sync().unwrap(),
        Synced {
            pulled: 0,
            pushed: 1
        }
    );
}

#[test]
fn sync_without_a_remote_says_how_to_set_one() {
    let dir = TempDir::new().unwrap();
    Repository::init(dir.path(), &git()).unwrap();
    let copy = Copy::at(dir.path());
    let status = copy.versions.status().unwrap();
    assert_eq!((status.remote, status.distance), (None, None));
    let error = copy.versions.sync().unwrap_err();
    assert!(matches!(error, VersionError::NoRemote));
    assert!(error.to_string().contains("daudio projects remote URL"));

    // Setting it twice changes the address.
    copy.versions
        .set_remote("https://example.com/a.git")
        .unwrap();
    copy.versions
        .set_remote("https://example.com/b.git")
        .unwrap();
    assert_eq!(
        copy.versions.remote().as_deref(),
        Some("https://example.com/b.git")
    );
}
