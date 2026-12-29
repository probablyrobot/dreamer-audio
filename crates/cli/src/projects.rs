//! `daudio projects`: the projects repository and what is in it.
//!
//! A change goes through the running backend, so its pages follow. With no
//! backend running it is made on disk directly: there is nobody to tell.

use std::path::{Path, PathBuf};

use clap::Subcommand;
use daudio_core::{Node, NodeKind, ProjectOp, ProjectOpResult, ProjectPath};
use daudio_server::client::{self, Status};
use daudio_server::db::Database;
use daudio_server::git::Git;
use daudio_server::projects::{Change, Committed, Initialized, Repository, Store, Versions};
use daudio_server::runtime;
use serde_json::{Value, json};

use crate::settings;

type Failure = Box<dyn std::error::Error>;

#[derive(Subcommand)]
pub enum Projects {
    /// Make a projects repository: the directory, a git repository, and
    /// the files every one starts with. A directory with anything else in
    /// it is never changed.
    Init {
        /// Where to make it [default: as for --projects]
        directory: Option<PathBuf>,
    },
    /// Bring the instructions for agents in the projects repository up to
    /// this build's: `AGENTS.md`, the skills and `.mcp.json`. What you
    /// wrote in them is kept: a skill you changed is left as it is, and
    /// this build's is written beside it as `SKILL.md.daudio`.
    UpdateInstructions {
        /// Put this build's text of a skill in place of yours, by the
        /// skill's name. May be given more than once.
        #[arg(long, value_name = "SKILL")]
        replace: Vec<String>,
    },
    /// Show the projects as a tree. The selected one is marked `*`.
    List {
        /// Print the tree as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Make a project.
    New {
        name: String,
        /// The folder to make it in, made if it is not there [default: the top]
        #[arg(long, default_value = "")]
        folder: Folder,
        /// Start from this built-in template instead of an empty circuit;
        /// `daudio projects templates` lists them.
        #[arg(long, conflicts_with = "from")]
        template: Option<String>,
        /// Start as a copy of this project.
        #[arg(long, value_name = "PROJECT")]
        from: Option<ProjectPath>,
    },
    /// List what a new project can start from with `new --template`.
    Templates,
    /// Make an empty folder.
    Mkdir { path: ProjectPath },
    /// Give a project or folder another name.
    Rename { path: ProjectPath, name: String },
    /// Move a project or folder into another folder; `/` is the top.
    Move { path: ProjectPath, folder: Folder },
    /// Copy a project: beside it as "NAME copy" unless told otherwise.
    Duplicate {
        path: ProjectPath,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        folder: Option<Folder>,
    },
    /// Move a project or folder to `.trash/` in the repository.
    Delete { path: ProjectPath },
    /// Show what changed since the last commit, by project, and how far
    /// this repository and its remote are apart.
    Status {
        /// Print the status as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Commit a project's (or folder's) files and the database, or with no
    /// project, everything that changed.
    Commit {
        /// The commit message [default: written from what changed]
        #[arg(short, long)]
        message: Option<String>,
        project: Option<ProjectPath>,
    },
    /// Set the remote to exchange commits with, or show it.
    Remote { url: Option<String> },
    /// Fetch, then fast-forward or push. Stops, changing nothing, when
    /// both sides have new commits.
    Sync,
    /// Find projects by the words of their names, notes and parts. Needs
    /// the backend running: it keeps the index.
    Search {
        #[arg(required = true)]
        words: Vec<String>,
        /// Print the results as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Print the database as text. This is what `git diff` shows for
    /// `bench.sqlite`; git runs it with a file of its own.
    Dump {
        /// The database file [default: the repository's bench.sqlite]
        file: Option<PathBuf>,
    },
    /// Select a project for every pane. Needs the backend running.
    Select {
        /// The project, or nothing with --none.
        #[arg(required_unless_present = "none")]
        path: Option<ProjectPath>,
        /// Select no project.
        #[arg(long, conflicts_with = "path")]
        none: bool,
    },
}

/// A folder as typed: a path, or `/` or nothing for the top.
#[derive(Clone)]
pub struct Folder(ProjectPath);

impl std::str::FromStr for Folder {
    type Err = daudio_core::NameError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "" | "/" | "." => Ok(Self(ProjectPath::root())),
            path => ProjectPath::parse(path.trim_end_matches('/')).map(Self),
        }
    }
}

pub async fn run(command: Projects, projects: &Path) -> Result<(), Failure> {
    let op = match command {
        Projects::Init { directory } => return init(directory),
        Projects::UpdateInstructions { replace } => {
            let Some(repository) = Repository::open(projects)? else {
                return Err(format!(
                    "{0} is not a projects repository; make one with `daudio projects init {0}`",
                    projects.display()
                )
                .into());
            };
            let done = repository.update_instructions(&replace)?;
            if done.is_empty() {
                println!("the instructions are current");
            }
            for one in done {
                println!("{}", one.said());
            }
            return Ok(());
        }
        Projects::List { json } => return list(projects, json).await,
        Projects::Templates => {
            for (name, about) in daudio_server::projects::templates_about() {
                println!("{name}: {about}");
            }
            return Ok(());
        }
        Projects::Select { path, .. } => return select(projects, path).await,
        Projects::Status { json } => return status(projects, json),
        Projects::Commit { message, project } => {
            return commit(projects, project.as_ref(), message.as_deref()).await;
        }
        Projects::Remote { url } => return remote(projects, url.as_deref()).await,
        Projects::Sync => return sync(projects).await,
        Projects::Search { words, json } => return search(projects, &words.join(" "), json).await,
        Projects::Dump { file } => return dump(projects, file),
        Projects::New {
            name,
            folder,
            template,
            from,
        } => ProjectOp::Create {
            name,
            folder: folder.0,
            template,
            from,
        },
        Projects::Mkdir { path } => ProjectOp::CreateFolder { path },
        Projects::Rename { path, name } => ProjectOp::Rename { path, name },
        Projects::Move { path, folder } => ProjectOp::Move {
            path,
            folder: folder.0,
        },
        Projects::Duplicate { path, name, folder } => ProjectOp::Duplicate {
            path,
            name,
            folder: folder.map(|folder| folder.0),
        },
        Projects::Delete { path } => ProjectOp::Delete { path },
    };
    let result = apply(projects, &op).await?;
    match (&result.path, &result.trash) {
        (Some(path), _) => println!("{path}"),
        (None, Some(trash)) => println!("moved to {trash}"),
        (None, None) => {}
    }
    Ok(())
}

/// The backend for this projects repository, if one is running.
pub(crate) enum Backend {
    Running(daudio_core::ServerInfo),
    None(Store),
}

pub(crate) async fn backend(projects: &Path) -> Result<Backend, Failure> {
    match client::status(&runtime::default_runtime_dir()?, projects).await? {
        Status::Running(info) => Ok(Backend::Running(info)),
        Status::NotAnswering(info) => Err(format!(
            "process {} holds the lock for {} but does not answer; end it with `kill {}`",
            info.pid, info.projects, info.pid
        )
        .into()),
        Status::NotRunning => match Repository::open(projects)? {
            Some(repository) => Ok(Backend::None(Store::new(repository))),
            None => Err(format!(
                "{0} is not a projects repository; make one with `daudio projects init {0}`",
                projects.display()
            )
            .into()),
        },
    }
}

async fn apply(projects: &Path, op: &ProjectOp) -> Result<ProjectOpResult, Failure> {
    match backend(projects).await? {
        Backend::Running(info) => {
            let answer = client::post(&info, "/api/projects/op", &serde_json::to_value(op)?)
                .await
                .map_err(without_status)?;
            Ok(serde_json::from_value(answer)?)
        }
        Backend::None(store) => Ok(store.apply(op)?.0),
    }
}

/// The backend's message, without the HTTP status the client adds.
pub(crate) fn without_status(error: std::io::Error) -> Failure {
    let text = error.to_string();
    match text.rfind(" (") {
        Some(at) if text.ends_with(')') => text[..at].to_owned().into(),
        _ => text.into(),
    }
}

async fn list(projects: &Path, as_json: bool) -> Result<(), Failure> {
    let listed: Value = match backend(projects).await? {
        Backend::Running(info) => client::get(&info, "/api/projects").await?,
        Backend::None(store) => json!({ "tree": store.tree()?, "selected": null }),
    };
    if as_json {
        println!("{}", serde_json::to_string_pretty(&listed)?);
        return Ok(());
    }
    let tree: Vec<Node> = serde_json::from_value(listed["tree"].clone())?;
    let selected: Option<ProjectPath> = serde_json::from_value(listed["selected"].clone())?;
    if tree.is_empty() {
        println!("no projects yet; make one with `daudio projects new NAME`");
    }
    print_tree(&tree, 0, selected.as_ref());
    Ok(())
}

fn print_tree(nodes: &[Node], depth: usize, selected: Option<&ProjectPath>) {
    for node in nodes {
        let mark = if selected == Some(&node.path) {
            "*"
        } else {
            " "
        };
        let slash = if node.kind == NodeKind::Folder {
            "/"
        } else {
            ""
        };
        println!("{mark} {}{}{slash}", "  ".repeat(depth), node.name);
        print_tree(&node.children, depth + 1, selected);
    }
}

async fn search(projects: &Path, query: &str, as_json: bool) -> Result<(), Failure> {
    let Backend::Running(info) = backend(projects).await? else {
        return Err(
            "the backend is not running, and it keeps the search index; start it with \
             `daudio up`"
                .into(),
        );
    };
    let query: String = url_encoded(query);
    let found = client::get(&info, &format!("/api/search?q={query}")).await?;
    if as_json {
        println!("{}", serde_json::to_string_pretty(&found)?);
        return Ok(());
    }
    let hits = found["hits"].as_array().cloned().unwrap_or_default();
    if hits.is_empty() {
        println!("nothing found");
    }
    for hit in hits {
        let path = hit["path"].as_str().unwrap_or_default();
        let excerpt = hit["excerpt"]
            .as_str()
            .unwrap_or_default()
            .replace('\n', " ");
        println!("{path}\n    {excerpt}");
    }
    Ok(())
}

/// Percent-encodes everything but letters and digits.
pub(crate) fn url_encoded(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' => char::from(byte).to_string(),
            other => format!("%{other:02X}"),
        })
        .collect()
}

fn dump(projects: &Path, file: Option<PathBuf>) -> Result<(), Failure> {
    let file = match file {
        Some(file) => file,
        None => match Repository::open(projects)? {
            Some(repository) => repository.database(),
            None => {
                return Err(format!("{} is not a projects repository", projects.display()).into());
            }
        },
    };
    // git gives an empty file for a database that was not there.
    if std::fs::metadata(&file)?.len() == 0 {
        return Ok(());
    }
    // Read only: showing a diff must not change or migrate anything.
    print!("{}", Database::open_read_only(&file)?.dump()?);
    Ok(())
}

fn versions(projects: &Path) -> Result<Versions, Failure> {
    match Repository::open(projects)? {
        Some(repository) => Ok(Versions::new(repository, Git::new())),
        None => Err(format!(
            "{0} is not a projects repository; make one with `daudio projects init {0}`",
            projects.display()
        )
        .into()),
    }
}

/// Tells a running backend that the versions changed, so its pages follow.
async fn versions_changed(projects: &Path) {
    if let Ok(Status::Running(info)) = client::status(
        &runtime::default_runtime_dir().unwrap_or_default(),
        projects,
    )
    .await
    {
        let _ = client::post(&info, "/api/versions/refresh", &json!({})).await;
    }
}

fn status(projects: &Path, as_json: bool) -> Result<(), Failure> {
    let status = versions(projects)?.status()?;
    if as_json {
        println!("{}", serde_json::to_string_pretty(&status)?);
        return Ok(());
    }
    match (&status.remote, status.distance) {
        (None, _) => println!("on {}, no remote set", status.branch),
        (Some(remote), None) => println!("on {}, not yet on {remote}", status.branch),
        (Some(remote), Some(distance)) => println!(
            "on {}, {} ahead and {} behind {remote} (as of the last sync)",
            status.branch, distance.ahead, distance.behind
        ),
    }
    if status.changes.is_empty() {
        println!("nothing changed since the last commit");
    }
    for group in &status.changes {
        let word = |change| match change {
            Change::Added => "new",
            Change::Modified => "changed",
            Change::Deleted => "deleted",
        };
        match &group.project {
            Some(project) => println!("{project}: {}", word(group.change)),
            None => println!("outside the projects:"),
        }
        let prefix = match &group.project {
            Some(project) => format!("projects/{project}/"),
            None => String::new(),
        };
        for file in &group.files {
            let name = file.path.strip_prefix(&prefix).unwrap_or(&file.path);
            println!("  {:<8} {name}", word(file.change));
        }
    }
    Ok(())
}

async fn commit(
    projects: &Path,
    project: Option<&ProjectPath>,
    message: Option<&str>,
) -> Result<(), Failure> {
    match versions(projects)?.commit(project, message)? {
        Committed::Nothing => println!("nothing to commit"),
        Committed::Commit { id, message } => {
            println!("{id} {}", message.lines().next().unwrap_or_default());
            versions_changed(projects).await;
        }
    }
    Ok(())
}

async fn remote(projects: &Path, url: Option<&str>) -> Result<(), Failure> {
    let versions = versions(projects)?;
    match url {
        Some(url) => {
            versions.set_remote(url)?;
            println!("the remote is {url}");
            versions_changed(projects).await;
        }
        None => match versions.remote() {
            Some(url) => println!("{url}"),
            None => println!("no remote set; set one with `daudio projects remote URL`"),
        },
    }
    Ok(())
}

async fn sync(projects: &Path) -> Result<(), Failure> {
    let versions = versions(projects)?;
    let synced = versions.sync()?;
    match (synced.pulled, synced.pushed) {
        (0, 0) => println!("already in step with the remote"),
        (pulled, 0) => println!("took {pulled} commit(s) from the remote"),
        (0, pushed) => println!("gave {pushed} commit(s) to the remote"),
        (pulled, pushed) => println!("took {pulled} and gave {pushed} commit(s)"),
    }
    let left = versions.status()?.changes.len();
    if left > 0 {
        println!("{left} project(s) or files have changes that are not committed");
    }
    versions_changed(projects).await;
    Ok(())
}

async fn select(projects: &Path, path: Option<ProjectPath>) -> Result<(), Failure> {
    let Backend::Running(info) = backend(projects).await? else {
        return Err(
            "the backend is not running, so there are no panes to select for; start it with \
             `daudio up`"
                .into(),
        );
    };
    client::post(&info, "/api/project/select", &json!({ "project": path }))
        .await
        .map_err(without_status)?;
    match path {
        Some(path) => println!("selected {path}"),
        None => println!("selected nothing"),
    }
    Ok(())
}

fn init(directory: Option<PathBuf>) -> Result<(), Failure> {
    // `DAUDIO_PROJECTS` and the settings file apply when no directory is
    // named, as for every other command.
    let from_env = std::env::var_os("DAUDIO_PROJECTS")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    let named = directory.is_some();
    let root = match directory.or(from_env) {
        Some(path) => std::path::absolute(path)?,
        None => settings::projects(None)?,
    };
    match Repository::init(&root, &Git::new())? {
        Initialized::Created(repository) => {
            println!(
                "made the projects repository {}",
                repository.root().display()
            );
            // A repository made somewhere else is found again only if
            // something says where it is.
            if named && settings::projects(None)? != root {
                if settings::remember_projects(&root)? {
                    println!("recorded it in {}", settings::file()?.display());
                } else {
                    println!(
                        "to use it, set `projects` in {} or DAUDIO_PROJECTS",
                        settings::file()?.display()
                    );
                }
            }
        }
        Initialized::AlreadyThere(repository) => println!(
            "{} is a projects repository already; nothing in it was changed",
            repository.root().display()
        ),
    }
    Ok(())
}
