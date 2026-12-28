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

    /// A new project, with nothing committed of it.
    #[allow(dead_code)]
    fn write_new(&self, project: &str) {
        self.store
            .create(&ProjectPath::root(), project, &Start::Empty)
            .unwrap();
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

#[cfg(unix)]
#[test]
fn a_sync_takes_no_symbolic_link_from_the_remote() {
    let world = world();
    let (here, there) = (&world.here, &world.there);
    here.store
        .create(&path("pedals"), "fuzz", &Start::Empty)
        .unwrap();
    here.versions.commit(None, None).unwrap();
    here.versions.sync().unwrap();
    there.versions.sync().unwrap();

    // Somebody else's copy commits links with git itself, which the
    // app's own commit refuses: one among what the projects share, one
    // in a project.
    let outside = tempfile::TempDir::new().unwrap();
    fs::write(outside.path().join("private"), "private\n").unwrap();
    fs::create_dir_all(there.root().join("refs")).unwrap();
    let coloured = "refs/a\u{1b}[31m.pdf";
    for place in ["refs/sheet.pdf", "projects/pedals/fuzz/notes.md", coloured] {
        let at = there.root().join(place);
        let _ = fs::remove_file(&at);
        std::os::unix::fs::symlink(outside.path().join("private"), at).unwrap();
        there.git(&["add", "--", place]);
    }
    // The author is given here: the tests' git reads nobody's settings,
    // and not every system makes one up from the account.
    there.git(&[
        "-c",
        "user.name=t",
        "-c",
        "user.email=t@t",
        "commit",
        "--quiet",
        "-m",
        "Add a sheet",
    ]);
    there.git(&["push", "--quiet", "origin", "HEAD"]);

    let before = here.git(&["rev-parse", "HEAD"]);
    let error = here.versions.sync().unwrap_err();
    let VersionError::Brings(links) = &error else {
        panic!("{error}");
    };
    assert_eq!(
        links,
        &[
            std::path::PathBuf::from("projects/pedals/fuzz/notes.md"),
            std::path::PathBuf::from(coloured),
            std::path::PathBuf::from("refs/sheet.pdf"),
        ]
    );
    let said = error.to_string();
    // A name from somebody else's commit does nothing to a terminal.
    assert!(
        !said.contains('\u{1b}') && said.contains("`refs/a\\u{1b}[31m.pdf`"),
        "{said}"
    );
    assert!(
        said.contains("`refs/sheet.pdf`") && said.contains("Nothing was taken"),
        "{said}"
    );
    // Nothing here changed: the commit, the files, the repository still
    // opens.
    assert_eq!(here.git(&["rev-parse", "HEAD"]), before);
    assert!(!here.root().join("refs").exists());
    assert!(
        here.root()
            .join("projects/pedals/fuzz/notes.md")
            .symlink_metadata()
            .is_ok_and(|about| about.is_file())
    );
    assert!(Repository::open(here.root()).unwrap().is_some());
    assert_eq!(here.git(&["status", "--porcelain"]), "");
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

#[test]
fn git_is_never_run_on_a_repository_that_holds_the_projects() {
    // A projects repository inside another work tree, with no `.git` of
    // its own: git, left to look upward, would commit to and push the
    // one that holds it.
    let dir = TempDir::new().unwrap();
    let git: Git = git();
    let outer = dir.path().join("outer");
    fs::create_dir(&outer).unwrap();
    git.run(&outer, &["init", "--quiet", "--initial-branch=main"])
        .unwrap();
    fs::write(outer.join("theirs.txt"), "theirs\n").unwrap();
    git.run(&outer, &["add", "--all"]).unwrap();
    git.commit(&outer, "Theirs").unwrap();
    let remote = dir.path().join("remote.git");
    fs::create_dir(&remote).unwrap();
    git.run(
        &remote,
        &["init", "--quiet", "--bare", "--initial-branch=main"],
    )
    .unwrap();
    git.run(
        &outer,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    )
    .unwrap();

    let inner = outer.join("projects-of-mine");
    Repository::init(&inner, &git).unwrap();
    // Its own repository taken away, as a copy of the files alone has it.
    fs::rename(inner.join(".git"), dir.path().join("taken")).unwrap();
    let copy = Copy::at(&inner);
    copy.store
        .create(&ProjectPath::root(), "amp", &Start::Empty)
        .unwrap();

    let before = git.run(&outer, &["log", "--format=%H"]).unwrap();
    let refused = |error: VersionError| {
        let said = error.to_string();
        assert!(
            said.contains("is not a git repository of its own") && said.contains("git init"),
            "{said}"
        );
    };
    refused(copy.versions.status().unwrap_err());
    refused(copy.versions.commit(None, None).unwrap_err());
    refused(
        copy.versions
            .set_remote("https://example.com/a.git")
            .unwrap_err(),
    );
    // The one that holds it has a remote, and this one, as far as it can
    // be asked, has none: nothing is fetched or pushed.
    assert!(matches!(
        copy.versions.sync().unwrap_err(),
        VersionError::NoRemote
    ));
    assert_eq!(copy.versions.remote(), None);

    // A `.git` that is no repository is no way up either.
    fs::create_dir(inner.join(".git")).unwrap();
    for error in [
        copy.versions.status().unwrap_err(),
        copy.versions.commit(None, None).unwrap_err(),
    ] {
        assert!(matches!(error, VersionError::Git(_)), "{error}");
    }
    assert!(matches!(
        copy.versions.sync().unwrap_err(),
        VersionError::NoRemote
    ));

    assert_eq!(git.run(&outer, &["log", "--format=%H"]).unwrap(), before);
    assert_eq!(
        git.run(&outer, &["remote", "get-url", "origin"])
            .unwrap()
            .trim(),
        remote.to_str().unwrap()
    );
    assert_eq!(
        git.run(&outer, &["ls-remote", "origin"]).unwrap(),
        "",
        "something was pushed"
    );
    // Nothing of the inner one is staged in the outer.
    assert_eq!(
        git.run(&outer, &["diff", "--cached", "--name-only"])
            .unwrap(),
        ""
    );
}

#[test]
fn a_commit_of_one_project_takes_its_name_as_it_is_written() {
    // `a*` is a name, and as a pattern it would be `ab` too.
    let world = world();
    for name in ["a*", "ab", "a[b]", "b"] {
        world
            .here
            .store
            .create(&ProjectPath::root(), name, &Start::Empty)
            .unwrap();
    }
    world.here.versions.commit(None, Some("Four")).unwrap();
    for name in ["a*", "ab", "a[b]", "b"] {
        world.here.write(name, "notes.md", "# changed\n");
    }

    let changed = |copy: &Copy| -> Vec<String> {
        copy.versions
            .status()
            .unwrap()
            .changes
            .iter()
            .filter_map(|group| group.project.as_ref().map(ToString::to_string))
            .collect()
    };
    assert_eq!(changed(&world.here), ["a*", "a[b]", "ab", "b"]);
    world
        .here
        .versions
        .commit(Some(&path("a*")), Some("Only the star"))
        .unwrap();
    assert_eq!(changed(&world.here), ["a[b]", "ab", "b"]);
    assert_eq!(
        world
            .here
            .git(&["show", "--format=", "--name-only", "HEAD"])
            .trim(),
        "projects/a*/notes.md"
    );
    world
        .here
        .versions
        .commit(Some(&path("a[b]")), Some("Only the brackets"))
        .unwrap();
    assert_eq!(changed(&world.here), ["ab", "b"]);
    assert_eq!(
        world
            .here
            .git(&["show", "--format=", "--name-only", "HEAD"])
            .trim(),
        "projects/a[b]/notes.md"
    );
}

#[test]
fn sync_on_no_branch_says_so_and_changes_nothing() {
    let world = world();
    world.here.git(&["checkout", "--quiet", "--detach"]);
    world.here.write_new("amp");
    let error = world.here.versions.sync().unwrap_err();
    assert!(matches!(error, VersionError::Detached), "{error}");
    let said = error.to_string();
    assert!(
        said.contains("on no branch") && said.contains("git switch"),
        "{said}"
    );
    // Back on the branch it goes on as ever.
    world.here.git(&["switch", "--quiet", "main"]);
    assert_eq!(
        world.here.versions.sync().unwrap(),
        Synced {
            pulled: 0,
            pushed: 0
        }
    );
}

#[test]
fn a_remote_is_an_address_and_never_an_option() {
    let dir = TempDir::new().unwrap();
    Repository::init(dir.path(), &git()).unwrap();
    let copy = Copy::at(dir.path());
    for url in [
        "--upload-pack=touch pwned",
        "-f",
        "",
        "https://example.com/a.git\nmore",
    ] {
        let error = copy.versions.set_remote(url).unwrap_err();
        assert!(
            matches!(error, VersionError::BadRemote(_)),
            "{url:?}: {error}"
        );
        assert!(error.to_string().contains("not an address for a remote"));
    }
    assert_eq!(copy.versions.remote(), None);
    assert_eq!(copy.git(&["remote"]), "");
    assert!(!dir.path().join("pwned").exists());
}

#[cfg(unix)]
#[test]
fn nothing_is_committed_or_exchanged_while_a_project_holds_a_link() {
    let world = world();
    let outside = world._dir.path().join("private.txt");
    fs::write(&outside, "not for anybody\n").unwrap();
    world.here.write_new("amp");
    world.here.versions.commit(None, Some("An amp")).unwrap();
    let notes = world.here.store.directory(&path("amp")).join("notes.md");
    fs::rename(&notes, world._dir.path().join("notes-kept.md")).unwrap();
    std::os::unix::fs::symlink(&outside, &notes).unwrap();

    let log = world.here.log();
    for error in [
        world.here.versions.commit(None, None).unwrap_err(),
        world
            .here
            .versions
            .commit(Some(&path("amp")), None)
            .unwrap_err(),
        world.here.versions.sync().unwrap_err(),
    ] {
        assert!(matches!(error, VersionError::Linked(_)), "{error}");
        let said = error.to_string();
        assert!(
            said.contains("`projects/amp/notes.md` is a symbolic link")
                && said.contains("Nothing was changed"),
            "{said}"
        );
    }
    assert_eq!(world.here.log(), log);
    // What is wrong is still told.
    assert!(world.here.versions.status().is_ok());

    // With the file itself back, it goes on.
    fs::rename(&notes, world._dir.path().join("the-link")).unwrap();
    fs::write(&notes, "# amp\n\nmine\n").unwrap();
    assert!(matches!(
        world.here.versions.commit(None, None).unwrap(),
        Committed::Commit { .. }
    ));
    assert!(world.here.versions.sync().is_ok());
}
