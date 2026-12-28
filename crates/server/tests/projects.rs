//! Projects: each operation on disk, the same over HTTP with its events,
//! and a change made behind the backend's back.

mod common;

use std::fs;

use common::{Bench, connect, event_where, git, next_event, path};
use daudio_core::{Event, Node, NodeKind, ProjectOp, ProjectPath};
use daudio_server::client;
use daudio_server::projects::{ProjectError, Start};
use serde_json::{Value, json};

/// The tree as indented lines: `pedals/`, `  fuzz`.
fn outline(nodes: &[Node]) -> Vec<String> {
    fn walk(nodes: &[Node], depth: usize, out: &mut Vec<String>) {
        for node in nodes {
            let mark = if node.kind == NodeKind::Folder {
                "/"
            } else {
                ""
            };
            out.push(format!("{}{}{mark}", "  ".repeat(depth), node.name));
            walk(&node.children, depth + 1, out);
        }
    }
    let mut out = Vec::new();
    walk(nodes, 0, &mut out);
    out
}

#[test]
fn the_tree_is_folders_then_projects_by_name() {
    let bench = Bench::empty();
    let store = bench.store();
    assert_eq!(store.tree().unwrap(), []);

    for (folder, name) in [
        ("", "zener test"),
        ("", "Amp"),
        ("pedals", "fuzz"),
        ("pedals", "Big Muff"),
        ("pedals/modulation", "phaser"),
        ("amps/tube", "5F2-A"),
    ] {
        store.create(&path(folder), name, &Start::Empty).unwrap();
    }
    store.create_folder(&path("empty folder")).unwrap();
    // What is not a project or folder made here is not shown.
    fs::create_dir(store.directory(&ProjectPath::root()).join(".hidden")).unwrap();
    fs::write(store.directory(&ProjectPath::root()).join("stray.txt"), "x").unwrap();
    // A directory inside a project belongs to the project.
    fs::create_dir(store.directory(&path("pedals/fuzz")).join("audio")).unwrap();

    assert_eq!(
        outline(&store.tree().unwrap()),
        [
            "amps/",
            "  tube/",
            "    5F2-A",
            "empty folder/",
            "pedals/",
            "  modulation/",
            "    phaser",
            "  Big Muff",
            "  fuzz",
            "Amp",
            "zener test",
        ]
    );
    let tree = store.tree().unwrap();
    assert_eq!(tree[2].children[2].path, path("pedals/fuzz"));
    assert_eq!(tree[2].projects().len(), 3);
    assert_eq!(store.kind(&path("pedals")), Some(NodeKind::Folder));
    assert_eq!(store.kind(&path("pedals/fuzz")), Some(NodeKind::Project));
    assert_eq!(store.kind(&path("pedals/fuzz/audio")), None);
    assert_eq!(store.kind(&path("nope")), None);
    assert_eq!(store.kind(&ProjectPath::root()), Some(NodeKind::Folder));
}

#[test]
fn create_writes_a_project_and_checks_its_name() {
    let bench = Bench::empty();
    let store = bench.store();

    let made = store
        .create(&path("pedals/dirt"), "fuzz face", &Start::Empty)
        .unwrap();
    assert_eq!(made, path("pedals/dirt/fuzz face"));
    let directory = store.directory(&made);
    // An empty circuit that is valid as it stands, named after the project.
    let circuit = fs::read_to_string(directory.join("circuit.json")).unwrap();
    let circuit = daudio_core::circuit::Circuit::from_json(&circuit).unwrap();
    assert_eq!(circuit, daudio_core::circuit::Circuit::empty("fuzz face"));
    assert_eq!(circuit.problems(), []);
    assert_eq!(
        fs::read_to_string(directory.join("notes.md")).unwrap(),
        "# fuzz face\n"
    );
    assert!(directory.join("analysis.json").is_file());

    let same = store.create(&path("pedals/dirt"), "fuzz face", &Start::Empty);
    assert!(matches!(same, Err(ProjectError::Exists(_))));
    for bad in ["", "a/b", ".hidden", "..", " padded", "new\nline"] {
        let result = store.create(&ProjectPath::root(), bad, &Start::Empty);
        assert!(matches!(result, Err(ProjectError::Name(_))), "{bad:?}");
    }
    // A project does not hold other projects.
    let inside = store.create(&made, "inner", &Start::Empty);
    assert!(
        matches!(inside, Err(ProjectError::NotAFolder(_))),
        "{inside:?}"
    );
    let deeper = store.create(&path("pedals/dirt/fuzz face/audio"), "inner", &Start::Empty);
    assert!(
        matches!(deeper, Err(ProjectError::NotAFolder(_))),
        "{deeper:?}"
    );

    let template = store.create(&ProjectPath::root(), "t", &Start::Template("empty".into()));
    assert_eq!(template.unwrap(), path("t"));
    let unknown = store.create(&ProjectPath::root(), "u", &Start::Template("nope".into()));
    let message = unknown.unwrap_err().to_string();
    assert!(message.contains("no template named `nope`"), "{message}");
    assert!(message.contains("empty"), "{message}");
    assert_eq!(store.kind(&path("u")), None);

    // Every template is a circuit with nothing wrong, drawn, and says in
    // its notes what it started from.
    for name in daudio_server::projects::templates() {
        let made = store
            .create(
                &ProjectPath::root(),
                &format!("from {name}"),
                &Start::Template(name.into()),
            )
            .unwrap();
        let directory = store.directory(&made);
        let circuit = daudio_core::circuit::Circuit::from_json(
            &fs::read_to_string(directory.join("circuit.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(circuit.problems(), Vec::new(), "{name}");
        let notes = fs::read_to_string(directory.join("notes.md")).unwrap();
        if name == "empty" {
            assert!(circuit.components.is_empty());
            assert_eq!(notes, "# from empty\n");
        } else {
            assert!(
                circuit.components.iter().all(|part| part.at.is_some()),
                "{name}"
            );
            assert!(
                notes.contains(&format!("Started from the template `{name}`")),
                "{notes}"
            );
        }
        assert!(directory.join("analysis.json").is_file());
    }
}

#[test]
fn create_from_another_project_and_duplicate_copy_everything() {
    let bench = Bench::new();
    let store = bench.store();
    let fuzz = store.directory(&path("pedals/fuzz"));
    fs::write(fuzz.join("notes.md"), "# Fuzz\nGermanium.\n").unwrap();
    fs::create_dir(fuzz.join("audio")).unwrap();
    fs::write(fuzz.join("audio/riff.wav"), [1u8, 2, 3]).unwrap();

    let from = Start::Project(path("pedals/fuzz"));
    let made = store.create(&path("amps"), "fuzz v2", &from).unwrap();
    assert_eq!(made, path("amps/fuzz v2"));
    let copy = store.directory(&made);
    assert_eq!(
        fs::read_to_string(copy.join("notes.md")).unwrap(),
        "# Fuzz\nGermanium.\n"
    );
    assert_eq!(fs::read(copy.join("audio/riff.wav")).unwrap(), [1, 2, 3]);
    assert!(fuzz.join("audio/riff.wav").is_file());

    assert_eq!(
        store.duplicate(&path("pedals/fuzz"), None, None).unwrap(),
        path("pedals/fuzz copy")
    );
    assert_eq!(
        store.duplicate(&path("pedals/fuzz"), None, None).unwrap(),
        path("pedals/fuzz copy 2")
    );
    assert_eq!(
        store
            .duplicate(
                &path("pedals/fuzz"),
                Some(&ProjectPath::root()),
                Some("octave fuzz")
            )
            .unwrap(),
        path("octave fuzz")
    );
    let taken = store.duplicate(
        &path("pedals/fuzz"),
        Some(&ProjectPath::root()),
        Some("amp"),
    );
    assert!(matches!(taken, Err(ProjectError::Exists(_))));
    let folder = store.duplicate(&path("pedals"), None, None);
    assert!(matches!(folder, Err(ProjectError::NotAProject(_))));
    let missing = store.create(&ProjectPath::root(), "x", &Start::Project(path("nope")));
    assert!(matches!(missing, Err(ProjectError::NotFound(_))));
}

/// Every name in a directory, hidden ones too, in order.
fn listed(directory: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[cfg(unix)]
#[test]
fn a_symbolic_link_is_never_followed_out_of_the_repository() {
    use std::os::unix::fs::symlink;

    let bench = Bench::new();
    let store = bench.store();
    let outside = tempfile::TempDir::new().unwrap();
    let private = outside.path().join("private.md");
    fs::write(&private, "the words of a private file\n").unwrap();
    let elsewhere = outside.path().join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();

    // A project's notes linked to a file outside, as a clone may have it.
    let fuzz = store.directory(&path("pedals/fuzz"));
    fs::rename(fuzz.join("notes.md"), outside.path().join("kept.md")).unwrap();
    symlink(&private, fuzz.join("notes.md")).unwrap();
    // Not read for the search index, which is versioned.
    let sources = store.search_sources().unwrap();
    let of_fuzz = sources
        .iter()
        .find(|source| source.path == path("pedals/fuzz"))
        .unwrap();
    assert_eq!(of_fuzz.notes, "");
    assert!(
        sources
            .iter()
            .all(|source| !source.notes.contains("private"))
    );
    // Not copied into a file of the repository's own, by either way.
    let link = std::path::PathBuf::from("projects/pedals/fuzz/notes.md");
    for refused in [
        store.duplicate(&path("pedals/fuzz"), None, None),
        store.create(
            &ProjectPath::root(),
            "from fuzz",
            &Start::Project(path("pedals/fuzz")),
        ),
    ] {
        match refused {
            Err(ProjectError::Linked(found)) => assert_eq!(found, link),
            other => panic!("{other:?}"),
        }
    }
    let error = store.must_be_project(&path("pedals/fuzz")).unwrap_err();
    assert_eq!(error.code(), "linked");
    assert!(
        error
            .to_string()
            .contains("`projects/pedals/fuzz/notes.md` is a symbolic link"),
        "{error}"
    );
    assert_eq!(
        outline(&store.tree().unwrap()),
        ["pedals/", "  fuzz", "amp"]
    );
    assert_eq!(listed(&store.directory(&path("pedals"))), ["fuzz"]);
    assert_eq!(store.links().unwrap(), [link]);
    // The project beside it is as it was.
    store.must_be_project(&path("amp")).unwrap();

    // A folder that is a link is no folder of the repository's: nothing
    // is made in it or moved into it.
    symlink(&elsewhere, store.directory(&path("out"))).unwrap();
    assert_eq!(store.kind(&path("out")), None);
    assert_eq!(
        outline(&store.tree().unwrap()),
        ["pedals/", "  fuzz", "amp"]
    );
    assert!(matches!(
        store.create(&path("out"), "leak", &Start::Empty),
        Err(ProjectError::Exists(_))
    ));
    assert!(matches!(
        store.create_folder(&path("out/deeper")),
        Err(ProjectError::Exists(_))
    ));
    assert!(matches!(
        store.move_to(&path("amp"), &path("out")),
        Err(ProjectError::NotFound(_))
    ));
    assert!(matches!(
        store.duplicate(&path("amp"), Some(&path("out")), None),
        Err(ProjectError::NotFound(_))
    ));
    assert_eq!(listed(&elsewhere), Vec::<String>::new());
    store.must_be_project(&path("amp")).unwrap();

    // A project whose circuit is a link is not one.
    let other = outside.path().join("circuit.json");
    fs::write(
        &other,
        fs::read(store.directory(&path("amp")).join("circuit.json")).unwrap(),
    )
    .unwrap();
    fs::create_dir(store.directory(&path("borrowed"))).unwrap();
    symlink(
        &other,
        store.directory(&path("borrowed")).join("circuit.json"),
    )
    .unwrap();
    assert_eq!(store.kind(&path("borrowed")), Some(NodeKind::Folder));
    assert!(matches!(
        store.must_be_project(&path("borrowed")),
        Err(ProjectError::NotAProject(_))
    ));
    assert_eq!(store.links().unwrap().len(), 3);
}

#[cfg(unix)]
#[test]
fn a_repository_is_not_opened_through_a_link_among_what_its_projects_share() {
    use daudio_server::projects::{InitError, Repository, links_under};
    use std::os::unix::fs::symlink;

    let outside = tempfile::TempDir::new().unwrap();
    let elsewhere = outside.path().join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    let private = outside.path().join("private.wav");
    fs::write(&private, [1u8, 2, 3]).unwrap();

    // Each of these is read or written by the app for every project: a
    // sound of the library, a reference's file, the trash a deletion
    // moves into, the cache, the database, the instructions it writes.
    let cases: [(&str, bool); 14] = [
        (".cache/runs/amp/1.part", false),
        (".cache/sim/run-1/out.raw", false),
        (".cache/ui", true),
        (".cache/ui/projects-pane.json", false),
        (".cache/sim/runs", true),
        (".trash/refs", true),
        ("sounds", true),
        ("sounds/riff.wav", false),
        ("refs", true),
        ("refs/sheet.pdf", false),
        (".trash", true),
        (".cache", true),
        ("AGENTS.md", false),
        (".claude", true),
    ];
    for (place, directory) in cases {
        let bench = Bench::new();
        let root = bench.projects.path();
        let at = root.join(place);
        if let Ok(about) = at.symlink_metadata() {
            // What the repository starts with there is kept outside it.
            let _ = about;
            fs::rename(
                &at,
                outside
                    .path()
                    .join(format!("kept {}", place.replace('/', " "))),
            )
            .unwrap();
        }
        fs::create_dir_all(at.parent().unwrap()).unwrap();
        symlink(if directory { &elsewhere } else { &private }, &at).unwrap();

        match Repository::open(root) {
            Err(InitError::Linked { link, .. }) => {
                assert_eq!(link, std::path::Path::new(place));
            }
            other => panic!("{place}: {other:?}"),
        }
        let error = Repository::open(root).unwrap_err().to_string();
        assert!(
            error.contains(&format!("`{place}`")) && error.contains("is a symbolic link"),
            "{error}"
        );
        assert_eq!(
            links_under(root).unwrap(),
            [std::path::PathBuf::from(place)]
        );
        // With the link away it opens as before.
        fs::rename(
            &at,
            outside
                .path()
                .join(format!("link {}", place.replace('/', " "))),
        )
        .unwrap();
        assert!(Repository::open(root).unwrap().is_some(), "{place}");
    }
    assert_eq!(listed(&elsewhere), Vec::<String>::new());

    // A link of somebody's own at the root is never opened by the app,
    // and is left alone; so is one in a folder that was deleted, which
    // is moved to the trash as it is.
    let bench = Bench::new();
    fs::create_dir_all(bench.projects.path().join(".trash/old amp")).unwrap();
    symlink(
        &private,
        bench.projects.path().join(".trash/old amp/notes.md"),
    )
    .unwrap();
    symlink(&elsewhere, bench.projects.path().join("my-notes")).unwrap();
    assert!(Repository::open(bench.projects.path()).unwrap().is_some());
    assert_eq!(
        links_under(bench.projects.path()).unwrap(),
        Vec::<std::path::PathBuf>::new()
    );
}

#[cfg(unix)]
#[test]
fn a_copy_that_fails_leaves_no_half_of_a_project() {
    use std::os::unix::fs::PermissionsExt;

    let bench = Bench::new();
    let store = bench.store();
    let fuzz = store.directory(&path("pedals/fuzz"));
    fs::create_dir(fuzz.join("audio")).unwrap();
    fs::write(fuzz.join("audio/riff.wav"), [1u8, 2, 3]).unwrap();
    // A file that cannot be read stops the copy part of the way.
    let locked = fuzz.join("audio/zz-locked.wav");
    fs::write(&locked, [4u8]).unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::read(&locked).is_ok() {
        // Whoever runs this reads everything: nothing here can fail.
        return;
    }

    let failed = store.duplicate(&path("pedals/fuzz"), None, None);
    assert!(matches!(failed, Err(ProjectError::Io(_))), "{failed:?}");
    let failed = store.create(
        &path("amps"),
        "fuzz v2",
        &Start::Project(path("pedals/fuzz")),
    );
    assert!(matches!(failed, Err(ProjectError::Io(_))), "{failed:?}");
    // Nothing where the copies were to be, shown or hidden.
    assert_eq!(listed(&store.directory(&path("pedals"))), ["fuzz"]);
    assert_eq!(
        listed(&store.directory(&path("amps"))),
        Vec::<String>::new()
    );
    assert_eq!(store.kind(&path("pedals/fuzz copy")), None);
    // What was made of them is in the trash, not unlinked.
    let trash = listed(&store.repository().trash_dir());
    assert_eq!(trash.len(), 2, "{trash:?}");
    assert!(
        trash[0].ends_with("fuzz copy (a copy that failed)"),
        "{trash:?}"
    );
    assert!(
        trash
            .iter()
            .any(|name| name.contains("fuzz v2 (a copy that failed)")),
        "{trash:?}"
    );
    // And the name is free again once the file can be read.
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(
        store.duplicate(&path("pedals/fuzz"), None, None).unwrap(),
        path("pedals/fuzz copy")
    );
}

#[test]
fn a_change_of_case_alone_never_replaces_another_entry() {
    let bench = Bench::new();
    let store = bench.store();
    let folder = store.directory(&path("pedals"));
    // Whether this file system tells `Fuzz` from `fuzz`.
    let apart = fs::create_dir(folder.join("FUZZ")).is_ok();
    if apart {
        // An empty folder of the other spelling is another entry: a
        // rename onto it would replace it.
        let taken = store.rename(&path("pedals/fuzz"), "FUZZ");
        assert!(matches!(taken, Err(ProjectError::Exists(_))), "{taken:?}");
        assert_eq!(listed(&folder), ["FUZZ", "fuzz"]);
        assert_eq!(store.kind(&path("pedals/fuzz")), Some(NodeKind::Project));
        assert_eq!(store.kind(&path("pedals/FUZZ")), Some(NodeKind::Folder));
    }
    // With nothing of that spelling there, it is the same entry renamed.
    assert_eq!(
        store.rename(&path("pedals/fuzz"), "Fuzz").unwrap(),
        path("pedals/Fuzz")
    );
    assert!(listed(&folder).contains(&"Fuzz".to_owned()));
    assert!(!listed(&folder).contains(&"fuzz".to_owned()));
    assert_eq!(store.kind(&path("pedals/Fuzz")), Some(NodeKind::Project));
}

#[test]
fn rename_and_move_keep_the_contents_and_refuse_what_is_taken() {
    let bench = Bench::new();
    let store = bench.store();
    fs::write(
        store.directory(&path("pedals/fuzz")).join("notes.md"),
        "kept",
    )
    .unwrap();

    let renamed = store.rename(&path("pedals/fuzz"), "Fuzz Face").unwrap();
    assert_eq!(renamed, path("pedals/Fuzz Face"));
    assert_eq!(store.kind(&path("pedals/fuzz")), None);
    assert_eq!(
        fs::read_to_string(store.directory(&renamed).join("notes.md")).unwrap(),
        "kept"
    );
    // A change of case alone is a rename, not a clash with itself.
    let recased = store.rename(&renamed, "fuzz face").unwrap();
    assert_eq!(recased, path("pedals/fuzz face"));
    let names: Vec<String> = fs::read_dir(store.directory(&path("pedals")))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["fuzz face"]);

    let moved = store.move_to(&recased, &ProjectPath::root()).unwrap();
    assert_eq!(moved, path("fuzz face"));
    // Into a folder that is made on the way.
    let deep = store.move_to(&moved, &path("pedals")).unwrap();
    assert_eq!(deep, path("pedals/fuzz face"));

    // A whole folder moves with what is in it.
    store.create_folder(&path("archive")).unwrap();
    assert_eq!(
        store.move_to(&path("pedals"), &path("archive")).unwrap(),
        path("archive/pedals")
    );
    assert_eq!(
        store.kind(&path("archive/pedals/fuzz face")),
        Some(NodeKind::Project)
    );

    store
        .create(&ProjectPath::root(), "preamp", &Start::Empty)
        .unwrap();
    assert!(matches!(
        store.rename(&path("amp"), "preamp"),
        Err(ProjectError::Exists(_))
    ));
    assert!(matches!(
        store.rename(&path("amp"), "a/b"),
        Err(ProjectError::Name(_))
    ));
    assert!(matches!(
        store.rename(&path("nope"), "x"),
        Err(ProjectError::NotFound(_))
    ));
    assert!(matches!(
        store.move_to(&path("archive"), &path("archive/pedals")),
        Err(ProjectError::IntoItself(_))
    ));
    assert!(matches!(
        store.move_to(&path("amp"), &path("preamp")),
        Err(ProjectError::NotAFolder(_))
    ));
    assert!(matches!(
        store.move_to(&path("amp"), &path("no such folder")),
        Err(ProjectError::NotFound(_))
    ));
    assert!(matches!(
        store.rename(&ProjectPath::root(), "x"),
        Err(ProjectError::Root)
    ));
}

#[test]
fn delete_moves_to_the_trash_and_unlinks_nothing() {
    let bench = Bench::new();
    let store = bench.store();
    let git = git();
    let root = bench.projects.path();
    git.run(root, &["add", "--all"]).unwrap();
    git.commit(root, "Add two projects").unwrap();
    fs::write(
        store.directory(&path("pedals/fuzz")).join("notes.md"),
        "precious",
    )
    .unwrap();

    let trash = store.delete(&path("pedals/fuzz")).unwrap();
    assert_eq!(store.kind(&path("pedals/fuzz")), None);
    assert!(trash.starts_with(root.join(".trash")));
    let name = trash.file_name().unwrap().to_string_lossy().into_owned();
    assert!(name.ends_with(" fuzz"), "{name}");
    assert_eq!(name.len(), "20261225-104512 fuzz".len());
    assert_eq!(
        fs::read_to_string(trash.join("notes.md")).unwrap(),
        "precious"
    );
    assert!(trash.join("circuit.json").is_file());

    // The same name deleted in the same second gets its own place.
    store
        .create(&path("pedals"), "fuzz", &Start::Empty)
        .unwrap();
    let second = store.delete(&path("pedals/fuzz")).unwrap();
    assert_ne!(second, trash);
    assert!(trash.join("notes.md").is_file());

    // git sees a deletion, and the trash is not versioned.
    let status = git.run(root, &["status", "--porcelain"]).unwrap();
    let changed: Vec<&str> = status.lines().collect();
    assert_eq!(
        changed,
        [
            " D projects/pedals/fuzz/analysis.json",
            " D projects/pedals/fuzz/circuit.json",
            " D projects/pedals/fuzz/notes.md",
        ]
    );

    // A folder goes with everything in it.
    let folder = store.delete(&path("pedals")).unwrap();
    assert!(folder.is_dir());
    assert!(matches!(
        store.delete(&path("pedals")),
        Err(ProjectError::NotFound(_))
    ));
    assert!(matches!(
        store.delete(&ProjectPath::root()),
        Err(ProjectError::Root)
    ));
}

#[tokio::test]
async fn every_operation_works_over_http_and_is_announced() {
    let bench = Bench::new();
    let server = bench.start().await;
    let info = server.info().clone();
    let mut socket = connect(&server).await;
    let op = |op: ProjectOp| {
        let info = info.clone();
        async move {
            let body = serde_json::to_value(&op).unwrap();
            client::post(&info, "/api/projects/op", &body).await
        }
    };

    let listed = client::get(&info, "/api/projects").await.unwrap();
    assert_eq!(listed["selected"], Value::Null);
    assert_eq!(
        listed["templates"],
        json!(["empty", "booster", "overdrive", "tube-amp", "power-amp"])
    );
    assert_eq!(
        listed["tree"],
        json!([
            { "name": "pedals", "path": "pedals", "kind": "folder", "children": [
                { "name": "fuzz", "path": "pedals/fuzz", "kind": "project" },
            ]},
            { "name": "amp", "path": "amp", "kind": "project" },
        ])
    );

    // Create, and select what was made.
    let made = op(ProjectOp::Create {
        name: "tremolo".into(),
        folder: path("pedals"),
        template: None,
        from: None,
    })
    .await
    .unwrap();
    assert_eq!(made, json!({ "path": "pedals/tremolo" }));
    assert_eq!(next_event(&mut socket).await, Event::ProjectsChanged);
    client::post(
        &info,
        "/api/project/select",
        &json!({ "project": "pedals/tremolo" }),
    )
    .await
    .unwrap();
    let selected = |event: &Event| matches!(event, Event::ProjectSelected { .. });
    assert_eq!(
        event_where(&mut socket, selected).await,
        Event::ProjectSelected {
            project: Some(path("pedals/tremolo"))
        }
    );

    // The selection follows a rename of the project, and of a folder above it.
    let renamed = op(ProjectOp::Rename {
        path: path("pedals/tremolo"),
        name: "optical tremolo".into(),
    })
    .await
    .unwrap();
    assert_eq!(renamed, json!({ "path": "pedals/optical tremolo" }));
    assert_eq!(
        event_where(&mut socket, selected).await,
        Event::ProjectSelected {
            project: Some(path("pedals/optical tremolo"))
        }
    );
    op(ProjectOp::Rename {
        path: path("pedals"),
        name: "stompboxes".into(),
    })
    .await
    .unwrap();
    assert_eq!(
        event_where(&mut socket, selected).await,
        Event::ProjectSelected {
            project: Some(path("stompboxes/optical tremolo"))
        }
    );

    // Move, duplicate, folder.
    let moved = op(ProjectOp::Move {
        path: path("amp"),
        folder: path("stompboxes"),
    })
    .await
    .unwrap();
    assert_eq!(moved, json!({ "path": "stompboxes/amp" }));
    let copied = op(ProjectOp::Duplicate {
        path: path("stompboxes/amp"),
        folder: None,
        name: None,
    })
    .await
    .unwrap();
    assert_eq!(copied, json!({ "path": "stompboxes/amp copy" }));
    let folder = op(ProjectOp::CreateFolder {
        path: path("amps/tube"),
    })
    .await
    .unwrap();
    assert_eq!(folder, json!({ "path": "amps/tube" }));

    // Errors keep their kind.
    let taken = op(ProjectOp::Rename {
        path: path("stompboxes/amp"),
        name: "fuzz".into(),
    })
    .await
    .unwrap_err()
    .to_string();
    assert!(
        taken.contains("already exists") && taken.contains("409"),
        "{taken}"
    );
    let missing = op(ProjectOp::Delete { path: path("nope") })
        .await
        .unwrap_err();
    assert!(missing.to_string().contains("404"), "{missing}");
    let bad = client::post(
        &info,
        "/api/projects/op",
        &json!({ "op": "create", "name": "x", "folder": "../outside" }),
    )
    .await;
    assert!(bad.is_err());
    let select = json!({ "project": "stompboxes" });
    let folder = client::post(&info, "/api/project/select", &select).await;
    assert!(folder.unwrap_err().to_string().contains("is a folder"));

    // Deleting the selected project's folder selects nothing.
    let deleted = op(ProjectOp::Delete {
        path: path("stompboxes"),
    })
    .await
    .unwrap();
    let trash = deleted["trash"].as_str().unwrap();
    assert!(
        std::path::Path::new(trash)
            .join("fuzz/circuit.json")
            .is_file()
    );
    assert_eq!(
        event_where(&mut socket, selected).await,
        Event::ProjectSelected { project: None }
    );

    let listed = client::get(&info, "/api/projects").await.unwrap();
    assert_eq!(
        listed["tree"],
        json!([{ "name": "amps", "path": "amps", "kind": "folder", "children": [
            { "name": "tube", "path": "amps/tube", "kind": "folder" },
        ]}])
    );
    server.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_rename_behind_the_backends_back_is_picked_up() {
    let bench = Bench::new();
    let store = bench.store();
    let server = bench.start().await;
    let info = server.info().clone();
    let mut socket = connect(&server).await;
    client::post(
        &info,
        "/api/project/select",
        &json!({ "project": "pedals/fuzz" }),
    )
    .await
    .unwrap();
    assert!(matches!(
        next_event(&mut socket).await,
        Event::ProjectSelected { .. }
    ));

    // By hand, or by `git checkout`: the backend is not asked.
    fs::rename(
        store.directory(&path("pedals/fuzz")),
        store.directory(&path("pedals/fuzz face")),
    )
    .unwrap();

    // Every page is told to read the tree again, and the selected project,
    // which is no longer there, is no longer selected.
    let changed = |event: &Event| *event == Event::ProjectsChanged;
    event_where(&mut socket, changed).await;
    assert_eq!(
        next_event(&mut socket).await,
        Event::ProjectSelected { project: None }
    );
    let listed = client::get(&info, "/api/projects").await.unwrap();
    assert_eq!(listed["selected"], Value::Null);
    assert_eq!(
        listed["tree"][0]["children"],
        json!([{ "name": "fuzz face", "path": "pedals/fuzz face", "kind": "project" }])
    );

    // A project made by hand is picked up the same way, and one whose
    // contents change keeps its selection.
    client::post(&info, "/api/project/select", &json!({ "project": "amp" }))
        .await
        .unwrap();
    let by_hand = store.directory(&path("by hand"));
    fs::create_dir(&by_hand).unwrap();
    fs::write(by_hand.join("circuit.json"), "{}").unwrap();
    event_where(&mut socket, changed).await;
    let listed = client::get(&info, "/api/projects").await.unwrap();
    assert_eq!(listed["tree"][2]["path"], "by hand");
    assert_eq!(listed["selected"], "amp");

    server.shutdown().await.unwrap();
}

#[tokio::test]
async fn the_versions_status_is_served_and_a_refresh_is_announced() {
    let bench = Bench::new();
    let server = bench.start().await;
    let info = server.info().clone();
    let mut socket = connect(&server).await;

    let status = client::get(&info, "/api/versions").await.unwrap();
    assert_eq!(status["branch"], "main");
    assert_eq!(status["remote"], Value::Null);
    assert_eq!(status["distance"], Value::Null);
    let changed: Vec<&str> = status["changes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|group| group["project"].as_str().unwrap_or("-"))
        .collect();
    // The database the backend made on starting is outside the projects.
    assert_eq!(changed, ["-", "amp", "pedals/fuzz"]);
    assert_eq!(status["changes"][0]["files"][0]["path"], "bench.sqlite");
    assert_eq!(status["changes"][1]["change"], "added");
    assert_eq!(
        status["changes"][1]["files"][1],
        json!({ "path": "projects/amp/circuit.json", "change": "added" })
    );

    // The backend never commits; when the command line has, it says so.
    client::post(&info, "/api/versions/refresh", &json!({}))
        .await
        .unwrap();
    assert_eq!(next_event(&mut socket).await, Event::VersionsChanged);
    server.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_pane_remembers_a_small_value_in_the_cache() {
    let bench = Bench::new();
    let server = bench.start().await;
    let info = server.info().clone();

    let nothing = client::get(&info, "/api/ui/projects-pane").await.unwrap();
    assert_eq!(nothing, json!({ "value": null }));
    let value = json!({ "closed": ["pedals"] });
    client::post(&info, "/api/ui/projects-pane", &value)
        .await
        .unwrap();
    let kept = client::get(&info, "/api/ui/projects-pane").await.unwrap();
    assert_eq!(kept, json!({ "value": value }));

    // It is in the part of the repository that is never versioned.
    assert!(
        bench
            .projects
            .path()
            .join(".cache/ui/projects-pane.json")
            .is_file()
    );
    let status = git()
        .run(bench.projects.path(), &["status", "--porcelain"])
        .unwrap();
    assert!(!status.contains(".cache"), "{status}");

    // A key cannot name a file anywhere else.
    for key in ["..%2F..%2Fdaudio", "A", "a.b"] {
        let refused = client::post(&info, &format!("/api/ui/{key}"), &value).await;
        assert!(refused.is_err(), "{key}");
    }
    assert!(bench.projects.path().join("daudio.toml").is_file());
    let big = json!({ "closed": "x".repeat(70_000) });
    assert!(client::post(&info, "/api/ui/big", &big).await.is_err());

    // Many at once to one key: each is written whole under a name of its
    // own, so none fails, what is kept is one of them, and nothing is
    // left beside it.
    let posts: Vec<_> = (0..48)
        .map(|n| {
            let info = info.clone();
            tokio::spawn(async move {
                let value = json!({ "n": n, "pad": "x".repeat(8 * 1024) });
                client::post(&info, "/api/ui/busy", &value).await.map(drop)
            })
        })
        .collect();
    for post in posts {
        post.await.unwrap().unwrap();
    }
    let kept = client::get(&info, "/api/ui/busy").await.unwrap();
    assert!(
        kept["value"]["n"].as_u64().is_some_and(|n| n < 48),
        "{kept}"
    );
    assert_eq!(kept["value"]["pad"].as_str().map(str::len), Some(8 * 1024));
    let mut left: Vec<String> = fs::read_dir(bench.projects.path().join(".cache/ui"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    assert_eq!(left, ["busy.json", "projects-pane.json"]);
    server.shutdown().await.unwrap();
}
