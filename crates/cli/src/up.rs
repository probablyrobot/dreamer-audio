//! `daudio up`: open the workbench window, or select it when it is open.

use std::fs::{self, File};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use daudio_core::{Page, ServerInfo, WORKSPACE, WORKSPACE_MARKER, WorkspaceSpec};
use daudio_server::client::{self, Status};
use daudio_server::projects::Repository;
use daudio_server::runtime;

use crate::dream::{Dream, DreamError};

type Failure = Box<dyn std::error::Error>;

pub async fn up(projects: &Path, harness: &str) -> Result<(), Failure> {
    let missing = || {
        format!(
            "{0} is not a projects repository. Make one with `daudio projects init {0}`, or \
             name another with --projects.",
            projects.display()
        )
    };
    let Ok(projects) = projects.canonicalize() else {
        return Err(missing().into());
    };
    if Repository::open(&projects)?.is_none() {
        return Err(missing().into());
    }
    // Before anything is started or written.
    let dream = Dream::find()?;

    let info = backend(&projects).await?;
    let spec = WorkspaceSpec {
        base_url: &info.base_url(),
        token: &info.token,
        projects: &info.projects,
        harness,
    };
    let file = dream
        .config_dir()?
        .join("workspaces")
        .join(format!("{WORKSPACE}.yaml"));
    write_workspace(&file, &spec.to_yaml())?;

    match dream.session(WORKSPACE) {
        Some(session) => {
            // The window is open. Its pages may point at a backend that has
            // since restarted: load the address in force in each.
            let mut loaded = 0;
            for pane in &session.panes {
                let Some(current) = &pane.web else { continue };
                let Some(page) = Page::of_url(current) else {
                    continue;
                };
                let wanted = spec.page_url(page);
                if *current != wanted {
                    dream.load(pane.id, &wanted)?;
                    loaded += 1;
                }
            }
            if let Some(window) = session.window {
                dream.select_window(window)?;
            }
            match loaded {
                0 => println!("the workbench is open; selected it"),
                n => println!("the workbench is open; selected it and reloaded {n} pages"),
            }
            // A window opened before a page was added has no pane of it.
            for page in Page::ALL {
                let shown = session
                    .panes
                    .iter()
                    .filter_map(|pane| pane.web.as_deref())
                    .any(|url| Page::of_url(url) == Some(page));
                if !shown {
                    println!(
                        "this window has no {} pane: close it and run `daudio up` again for one, \
                         or open the address `daudio url {}` prints in a pane",
                        page.title(),
                        page.path()
                    );
                }
            }
        }
        None => {
            if let Err(error) = dream.workspace_up(WORKSPACE) {
                place_pages(&dream, &spec, error)?;
            }
            if let Some(window) = dream.session(WORKSPACE).and_then(|session| session.window) {
                dream.select_window(window)?;
            }
            println!(
                "opened the workbench for {} ({})",
                info.projects,
                info.base_url()
            );
        }
    }
    Ok(())
}

/// Finishes a `dream workspace up` that made the session and then failed.
///
/// Dreamer 0.29.1 does: its daemon is asked to put a page into a pane before
/// it has noticed the session that was just made, and answers "no pane".
/// The panes are there, as shells, each with its title. This puts each page
/// into the pane with its title, waiting for the daemon to know the pane.
/// With no session, the failure was something else and is reported as it is.
fn place_pages(dream: &Dream, spec: &WorkspaceSpec, error: DreamError) -> Result<(), Failure> {
    let Some(session) = dream.session(WORKSPACE) else {
        return Err(error.into());
    };
    let deadline = Instant::now() + Duration::from_secs(10);
    for page in Page::ALL {
        let Some(pane) = session
            .panes
            .iter()
            .find(|pane| pane.web.is_none() && pane.title == page.title())
        else {
            continue;
        };
        while !dream.open_into(pane.id, &spec.page_url(page))? {
            if Instant::now() > deadline {
                return Err(error.into());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    Ok(())
}

/// The running backend for `projects`, started here if there is none.
async fn backend(projects: &Path) -> Result<ServerInfo, Failure> {
    let runtime_dir = runtime::default_runtime_dir()?;
    match client::status(&runtime_dir, projects).await? {
        Status::Running(info) => return Ok(info),
        Status::NotAnswering(info) => {
            return Err(format!(
                "process {} holds the lock for {} but does not answer; end it with `kill {}`",
                info.pid, info.projects, info.pid
            )
            .into());
        }
        Status::NotRunning => {}
    }

    let log = start_backend(projects)?;
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Status::Running(info) = client::status(&runtime_dir, projects).await? {
            return Ok(info);
        }
        if Instant::now() > deadline {
            return Err(format!("the backend did not start; its log is {}", log.display()).into());
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Starts `daudio serve` so that it outlives this command: in its own
/// process group, with its output in the log. Returns the log's path.
fn start_backend(projects: &Path) -> io::Result<PathBuf> {
    let state = runtime::default_state_dir()?;
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&state)?;
    let path = state.join("serve.log");
    let log = File::options()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(&path)?;
    Command::new(std::env::current_exe()?)
        .arg("serve")
        .arg("--projects")
        .arg(projects)
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        .process_group(0)
        .spawn()?;
    Ok(path)
}

/// Writes the workspace file, readable only by the user since it holds the
/// token. A file that `daudio up` did not write is left alone.
fn write_workspace(path: &Path, text: &str) -> Result<(), Failure> {
    if let Ok(existing) = fs::read_to_string(path)
        && !existing.starts_with(WORKSPACE_MARKER)
    {
        return Err(format!(
            "{} was not written by `daudio up` and is left as it is. Move it away, or put \
             this line first in it to let `daudio up` replace it:\n{WORKSPACE_MARKER}",
            path.display()
        )
        .into());
    }
    if let Some(directory) = path.parent() {
        fs::create_dir_all(directory)?;
    }
    let temporary = path.with_extension("yaml.tmp");
    let _ = fs::remove_file(&temporary);
    let mut file = File::options()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&temporary)?;
    file.write_all(text.as_bytes())?;
    fs::rename(&temporary, path)?;
    Ok(())
}
