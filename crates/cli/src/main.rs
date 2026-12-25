//! `daudio`: the program the user and the agent run.

mod doctor;
mod dream;
mod settings;
mod up;

use std::io;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};
use daudio_server::client::{self, Status};
use daudio_server::git::Git;
use daudio_server::projects::{Initialized, Repository};
use daudio_server::{Config, Server, WebSource, runtime};
use serde_json::json;

/// An analog electronics workbench for Dreamer.
#[derive(Parser)]
#[command(
    name = daudio_core::PROGRAM,
    version,
    about = "An analog electronics workbench for Dreamer."
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run the backend that the panes and the agent talk to.
    Serve(Serve),
    /// Say whether the backend is running, on which port, and for which
    /// projects repository. Exits 1 when it is not running.
    Status(Status_),
    /// Stop the running backend.
    Stop(Where),
    /// Open the workbench window in Dreamer, starting the backend if it is
    /// not running. Run again, it selects the open window.
    Up(Up),
    /// The projects repository: your circuits, apart from the app.
    Projects {
        #[command(subcommand)]
        command: Projects,
    },
    /// Say what is missing on this machine, each with the command that
    /// fixes it. Exits 1 when something needed is missing.
    Doctor(Doctor),
}

/// Which backend: there is one per projects repository.
#[derive(Args)]
struct Where {
    /// The projects repository [default: `projects` in the settings file,
    /// else ~/Devel/dreamer-audio-projects]
    #[arg(long, env = "DAUDIO_PROJECTS", value_name = "DIR")]
    projects: Option<PathBuf>,
}

impl Where {
    /// The option or `DAUDIO_PROJECTS`, else the settings file, else the
    /// default.
    fn projects(&self) -> io::Result<PathBuf> {
        settings::projects(self.projects.as_deref())
    }
}

#[derive(Args)]
struct Serve {
    #[command(flatten)]
    place: Where,
    /// Listen on this port instead of one the backend chooses.
    #[arg(long)]
    port: Option<u16>,
    /// Serve the pages from this directory instead of the built-in ones.
    /// A development build serves the source tree's `web/` by itself.
    #[arg(long, env = "DAUDIO_WEB_DIR", value_name = "DIR")]
    web_dir: Option<PathBuf>,
}

#[derive(Args)]
struct Up {
    #[command(flatten)]
    place: Where,
    /// The harness to run in the terminal pane, as a command line.
    #[arg(
        long,
        env = "DAUDIO_HARNESS",
        value_name = "COMMAND",
        default_value = "claude"
    )]
    harness: String,
}

#[derive(Subcommand)]
enum Projects {
    /// Make a projects repository: the directory, a git repository, and
    /// the files every one starts with. A directory with anything else in
    /// it is never changed.
    Init {
        /// Where to make it [default: as for --projects]
        directory: Option<PathBuf>,
    },
}

#[derive(Args)]
struct Doctor {
    #[command(flatten)]
    place: Where,
    /// The harness `daudio up` would run, as a command line.
    #[arg(
        long,
        env = "DAUDIO_HARNESS",
        value_name = "COMMAND",
        default_value = "claude"
    )]
    harness: String,
    /// Print the answer as JSON.
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
struct Status_ {
    #[command(flatten)]
    place: Where,
    /// Print the answer as JSON.
    #[arg(long)]
    json: bool,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    // The doctor is the one command that must work when little else does.
    if let Command::Doctor(args) = &cli.command {
        return doctor(args);
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("the async runtime starts");
    let result = runtime.block_on(async {
        match cli.command {
            Command::Serve(args) => serve(args).await,
            Command::Status(args) => status(args).await,
            Command::Stop(args) => stop(args).await,
            Command::Doctor(_) => unreachable!("handled before the runtime starts"),
            Command::Projects { command } => match command {
                Projects::Init { directory } => projects_init(directory),
            },
            Command::Up(args) => match args.place.projects() {
                Ok(projects) => up::up(&projects, &args.harness)
                    .await
                    .map(|()| ExitCode::SUCCESS),
                Err(error) => Err(error.into()),
            },
        }
    });
    match result {
        Ok(code) => code,
        Err(error) => {
            eprintln!("{}: {error}", daudio_core::PROGRAM);
            ExitCode::FAILURE
        }
    }
}

fn doctor(args: &Doctor) -> ExitCode {
    let projects = match args.place.projects() {
        Ok(projects) => projects,
        Err(error) => {
            eprintln!("{}: {error}", daudio_core::PROGRAM);
            return ExitCode::FAILURE;
        }
    };
    let report = doctor::examine(&projects, &args.harness);
    if args.json {
        let text = serde_json::to_string_pretty(&report).expect("a report serializes");
        println!("{text}");
    } else {
        report.print();
    }
    if report.ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

type Outcome = Result<ExitCode, Box<dyn std::error::Error>>;

fn projects_init(directory: Option<PathBuf>) -> Outcome {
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
            "{} is a projects repository already; nothing was changed",
            repository.root().display()
        ),
    }
    Ok(ExitCode::SUCCESS)
}

async fn serve(args: Serve) -> Outcome {
    let config = Config {
        projects: args.place.projects()?,
        runtime_dir: runtime::default_runtime_dir()?,
        port: args.port,
        web: match args.web_dir {
            Some(directory) => WebSource::Directory(directory),
            None => WebSource::for_this_build(),
        },
    };
    let server = Server::start(config).await?;
    let info = server.info();
    println!(
        "{} serve: {} for {} (process {})",
        daudio_core::PROGRAM,
        info.base_url(),
        info.projects,
        info.pid
    );

    let stopper = server.stopper();
    tokio::spawn(async move {
        interrupted().await;
        stopper.stop();
    });
    server.wait().await?;
    Ok(ExitCode::SUCCESS)
}

/// Returns when the process is asked to end: Ctrl-C or a `kill`.
async fn interrupted() {
    use tokio::signal::unix::{SignalKind, signal};
    let mut terminate = signal(SignalKind::terminate()).expect("a SIGTERM handler");
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = terminate.recv() => {}
    }
}

async fn status(args: Status_) -> Outcome {
    let projects = args.place.projects()?;
    let found = client::status(&runtime::default_runtime_dir()?, &projects).await?;
    let (running, info) = match &found {
        Status::Running(info) => (true, Some(info)),
        Status::NotAnswering(info) => (false, Some(info)),
        Status::NotRunning => (false, None),
    };
    if args.json {
        // The token stays in the runtime file.
        let answer = json!({
            "running": running,
            "answering": matches!(found, Status::Running(_)),
            "projects": info.map_or_else(|| projects.to_string_lossy().into_owned(), |i| i.projects.clone()),
            "port": info.map(|i| i.port),
            "pid": info.map(|i| i.pid),
            "version": info.map(|i| i.version.clone()),
            "url": info.map(|i| i.base_url()),
        });
        println!("{}", serde_json::to_string_pretty(&answer)?);
    } else {
        match &found {
            Status::Running(info) => println!(
                "running: {} for {} (process {}, version {})",
                info.base_url(),
                info.projects,
                info.pid,
                info.version
            ),
            Status::NotAnswering(info) => println!(
                "not answering: process {} holds the lock for {} but port {} is silent",
                info.pid, info.projects, info.port
            ),
            Status::NotRunning => println!("not running for {}", projects.display()),
        }
    }
    Ok(if running {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

async fn stop(args: Where) -> Outcome {
    let projects = args.projects()?;
    match client::status(&runtime::default_runtime_dir()?, &projects).await? {
        Status::Running(info) => {
            client::post(&info, "/api/shutdown", &json!({})).await?;
            println!("stopped the backend for {}", info.projects);
            Ok(ExitCode::SUCCESS)
        }
        Status::NotAnswering(info) => Err(format!(
            "process {} holds the lock for {} but does not answer; end it with `kill {}`",
            info.pid, info.projects, info.pid
        )
        .into()),
        Status::NotRunning => {
            println!("not running for {}", projects.display());
            Ok(ExitCode::SUCCESS)
        }
    }
}
