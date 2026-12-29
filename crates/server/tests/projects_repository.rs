//! Making a projects repository, in temporary directories and with git
//! kept away from the user's configuration.

use std::fs;
use std::path::Path;

use daudio_server::git::Git;
use daudio_server::projects::{InitError, Initialized, Repository};
use tempfile::TempDir;

/// git with no configuration but the repository's own: no identity, no
/// hooks, no signing.
fn git() -> Git {
    Git::with_env(&[
        ("GIT_CONFIG_GLOBAL", "/dev/null"),
        ("GIT_CONFIG_NOSYSTEM", "1"),
    ])
}

fn tracked(git: &Git, root: &Path) -> Vec<String> {
    git.run(root, &["ls-files"])
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect()
}

#[test]
fn init_makes_a_clean_git_repository_with_one_commit() {
    let dir = TempDir::new().unwrap();
    let root = dir.path().join("work/projects-repo");
    let git = git();

    let Initialized::Created(repository) = Repository::init(&root, &git).unwrap() else {
        panic!("not created");
    };
    assert_eq!(repository.root(), root);

    // One commit, on main, and nothing left to commit.
    assert_eq!(
        git.run(&root, &["rev-list", "--count", "HEAD"])
            .unwrap()
            .trim(),
        "1"
    );
    assert_eq!(
        git.run(&root, &["branch", "--show-current"])
            .unwrap()
            .trim(),
        "main"
    );
    assert_eq!(git.run(&root, &["status", "--porcelain"]).unwrap(), "");
    let message = git.run(&root, &["log", "-1", "--format=%B"]).unwrap();
    assert_eq!(message.trim(), "Start the projects repository");

    assert_eq!(
        tracked(&git, &root),
        [
            ".claude/skills/board/SKILL.md",
            ".claude/skills/chassis/SKILL.md",
            ".claude/skills/circuit-design/SKILL.md",
            ".claude/skills/circuit-import/SKILL.md",
            ".claude/skills/heat/SKILL.md",
            ".claude/skills/live-play/SKILL.md",
            ".claude/skills/parts-and-buying/SKILL.md",
            ".claude/skills/production/SKILL.md",
            ".claude/skills/simulation/SKILL.md",
            ".gitattributes",
            ".gitignore",
            ".mcp.json",
            "AGENTS.md",
            "CLAUDE.md",
            "README.md",
            "daudio.toml",
            "projects/.gitkeep",
        ]
    );
    assert!(repository.projects_dir().is_dir());
    assert_eq!(repository.database(), root.join("bench.sqlite"));

    // The cache and the database's side files are never versioned; the
    // database itself is.
    fs::create_dir(repository.cache_dir()).unwrap();
    fs::write(repository.cache_dir().join("render.wav"), "x").unwrap();
    fs::write(root.join("bench.sqlite-wal"), "x").unwrap();
    fs::write(root.join("bench.sqlite-shm"), "x").unwrap();
    fs::create_dir_all(repository.trash_dir().join("20261225-104512 fuzz")).unwrap();
    fs::write(
        repository
            .trash_dir()
            .join("20261225-104512 fuzz/circuit.json"),
        "{}",
    )
    .unwrap();
    assert_eq!(git.run(&root, &["status", "--porcelain"]).unwrap(), "");
    fs::write(repository.database(), "x").unwrap();
    assert_eq!(
        git.run(&root, &["status", "--porcelain"]).unwrap().trim(),
        "?? bench.sqlite"
    );
    let attribute = git
        .run(&root, &["check-attr", "diff", "--", "bench.sqlite"])
        .unwrap();
    assert_eq!(attribute.trim(), "bench.sqlite: diff: daudio-sqlite");
    let audio = git
        .run(
            &root,
            &["check-attr", "binary", "--", "projects/fuzz/audio/riff.wav"],
        )
        .unwrap();
    assert!(audio.trim().ends_with("binary: set"), "{audio}");
}

#[test]
fn init_again_changes_nothing() {
    let dir = TempDir::new().unwrap();
    let git = git();
    Repository::init(dir.path(), &git).unwrap();
    fs::write(dir.path().join("README.md"), "mine now\n").unwrap();
    let head = git.run(dir.path(), &["rev-parse", "HEAD"]).unwrap();

    let again = Repository::init(dir.path(), &git).unwrap();
    assert!(matches!(again, Initialized::AlreadyThere(_)));
    assert_eq!(
        fs::read_to_string(dir.path().join("README.md")).unwrap(),
        "mine now\n"
    );
    assert_eq!(git.run(dir.path(), &["rev-parse", "HEAD"]).unwrap(), head);
}

#[test]
fn a_directory_that_is_something_else_is_never_changed() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("thesis.tex"), "\\begin{document}").unwrap();
    let error = Repository::init(dir.path(), &git()).unwrap_err();
    assert!(matches!(error, InitError::NotOurs(_)), "{error}");
    assert!(error.to_string().contains("is left as it is"));
    let names: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(names, ["thesis.tex"]);

    // Nor a file where the directory should be.
    let file = dir.path().join("thesis.tex");
    assert!(matches!(
        Repository::init(&file, &git()).unwrap_err(),
        InitError::NotOurs(_)
    ));
}

#[test]
fn a_repository_from_a_newer_app_is_refused_with_that_reason() {
    let dir = TempDir::new().unwrap();
    Repository::init(dir.path(), &git()).unwrap();
    fs::write(dir.path().join("daudio.toml"), "format = 99\n").unwrap();
    let error = Repository::open(dir.path()).unwrap_err();
    assert!(matches!(error, InitError::Newer { format: 99, .. }));
    assert!(error.to_string().contains("newer dreamer-audio"));
    assert!(Repository::init(dir.path(), &git()).is_err());
}

#[test]
fn open_tells_a_projects_repository_from_any_directory() {
    let dir = TempDir::new().unwrap();
    assert_eq!(Repository::open(dir.path()).unwrap(), None);
    assert_eq!(Repository::open(&dir.path().join("missing")).unwrap(), None);
    Repository::init(dir.path(), &git()).unwrap();
    assert!(Repository::open(dir.path()).unwrap().is_some());
}
