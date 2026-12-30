//! `daudio`: the program the user and the agent run.

mod audio;
mod board;
mod bom;
mod build;
mod buying;
mod circuit;
mod doctor;
mod dream;
mod enclosure;
mod generate;
mod heat;
mod import;
mod live;
mod live_engine;
mod mcp;
mod measure;
mod models;
mod parts;
mod play;
mod projects;
mod refs;
mod search;
mod settings;
mod sim;
#[cfg(test)]
mod skills;
mod sounds;
mod up;

use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};
use daudio_server::client::{self, Status};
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
        #[command(flatten)]
        place: Where,
        #[command(subcommand)]
        command: projects::Projects,
    },
    /// Bring a piece of the selected project's circuit into view on the
    /// canvas: a component (`Q3`), a stage, a net, a port or a probe. Or
    /// change what the canvas shows the project as, or both.
    Show {
        #[command(flatten)]
        place: Where,
        #[arg(required_unless_present_any = ["view", "sheet"])]
        target: Option<String>,
        /// The view to change to: schematic, board or enclosure.
        #[arg(long, value_name = "NAME")]
        view: Option<String>,
        /// The arrangement of the schematic to change to: staged (by
        /// stage) or single (the whole circuit on one sheet).
        #[arg(long, value_name = "NAME")]
        sheet: Option<String>,
    },
    /// Print the address of one of the backend's pages, with its token:
    /// `projects`, `circuit`, `sheet` (the schematic as a single sheet,
    /// alone), `chassis` (the look of the box), `controls`, `plan` (the
    /// production plan), `symbols`.
    Url {
        #[command(flatten)]
        place: Where,
        page: String,
    },
    /// Serve the workbench to an agent as tools, over standard input and
    /// output (the Model Context Protocol). A harness starts this from
    /// the projects repository's `.mcp.json`; it is not run by hand.
    Mcp {
        #[command(flatten)]
        place: Where,
    },
    /// Read and change a project's circuit, one typed change at a time;
    /// check and tidy circuit files.
    Circuit {
        #[command(flatten)]
        place: Where,
        #[command(flatten)]
        target: circuit::Target,
        #[command(subcommand)]
        command: circuit::CircuitCommand,
    },
    /// What the simulator is given: the netlist of a project's circuit.
    Sim {
        #[command(flatten)]
        place: Where,
        #[command(flatten)]
        target: circuit::Target,
        #[command(subcommand)]
        command: sim::SimCommand,
    },
    /// The device models circuits are simulated with: the generic ones
    /// that come with the app, and importing a part's own.
    Models {
        #[command(flatten)]
        place: Where,
        /// Print the answer as JSON.
        #[arg(long, global = true)]
        json: bool,
        #[command(subcommand)]
        command: models::ModelsCommand,
    },
    /// The catalogue of real parts: what can be bought, what it
    /// withstands and which model simulates it.
    Parts {
        #[command(flatten)]
        place: Where,
        /// Print the answer as JSON.
        #[arg(long, global = true)]
        json: bool,
        #[command(subcommand)]
        command: parts::PartsCommand,
    },
    /// Measure the circuit: gain, distortion, clipping, noise and more,
    /// kept with the circuit's hash and held against the project's targets
    #[command(after_help = measure::ABOUT)]
    Measure {
        #[command(flatten)]
        place: Where,
        /// The project [default: the selected one]
        #[arg(long, global = true, value_name = "PATH")]
        project: Option<daudio_core::ProjectPath>,
        /// Print the answer as JSON.
        #[arg(long, global = true)]
        json: bool,
        #[command(subcommand)]
        command: Option<measure::MeasureCommand>,
    },
    /// The sound library: guitar, piano and other sounds to play through
    /// any project's circuit
    #[command(after_help = sounds::ABOUT)]
    Sounds {
        #[command(flatten)]
        place: Where,
        /// Print the answer as JSON.
        #[arg(long, global = true)]
        json: bool,
        #[command(subcommand)]
        command: Option<sounds::SoundsCommand>,
    },
    /// The clips of a project: sound to play through its circuit
    #[command(after_help = audio::ABOUT)]
    Audio {
        #[command(flatten)]
        place: Where,
        #[command(flatten)]
        target: circuit::Target,
        #[command(subcommand)]
        command: Option<audio::AudioCommand>,
    },
    /// Play rendered sound in the analysis pane, and say what is played
    #[command(after_help = play::ABOUT)]
    Play {
        #[command(flatten)]
        place: Where,
        #[command(flatten)]
        target: circuit::Target,
        #[command(subcommand)]
        command: Option<play::PlayCommand>,
    },
    /// Play through the circuit's live model and turn its knobs as it sounds
    #[command(after_help = live::ABOUT)]
    Live {
        #[command(flatten)]
        place: Where,
        #[command(flatten)]
        target: circuit::Target,
        #[command(subcommand)]
        command: Option<live::LiveCommand>,
    },
    /// The board: a footprint and a place for every part of the
    /// project's circuit, and what is left to do before it is that
    /// circuit.
    Board {
        #[command(flatten)]
        place: Where,
        #[command(flatten)]
        target: board::Target,
        #[command(subcommand)]
        command: Option<board::BoardCommand>,
    },
    /// The bill of materials: what to buy to build the project's
    /// circuit, with what each part must withstand.
    Bom {
        #[command(flatten)]
        place: Where,
        #[command(flatten)]
        target: bom::Target,
        #[command(subcommand)]
        command: Option<bom::BomCommand>,
    },
    /// The production plan: readiness, orders, assembly, wiring, the
    /// test sheet, and the log of built units.
    Build {
        #[command(flatten)]
        place: Where,
        #[command(flatten)]
        target: build::Target,
        #[command(subcommand)]
        command: Option<build::BuildCommand>,
    },
    /// Heat: what each part dissipates, how warm it gets and the
    /// heatsink it needs.
    Heat {
        #[command(flatten)]
        place: Where,
        #[command(flatten)]
        target: heat::Target,
        #[command(subcommand)]
        command: Option<heat::HeatCommand>,
    },
    /// The enclosure: the box, what comes through its panels, its
    /// material, and the drawings it is made from.
    Enclosure {
        #[command(flatten)]
        place: Where,
        #[command(flatten)]
        target: enclosure::Target,
        #[command(subcommand)]
        command: Option<enclosure::EnclosureCommand>,
    },
    /// Bring a circuit in from somebody else's file: a SPICE netlist.
    Import {
        #[command(flatten)]
        place: Where,
        /// The project to bring it into, if not the selected one.
        #[arg(long, global = true, value_name = "PATH")]
        project: Option<daudio_core::ProjectPath>,
        /// Print the answer as JSON.
        #[arg(long, global = true)]
        json: bool,
        #[command(subcommand)]
        command: import::ImportCommand,
    },
    /// References: where a part's ratings, a model or a circuit came
    /// from, recorded with what was fetched.
    Ref {
        #[command(flatten)]
        place: Where,
        #[command(flatten)]
        whose: refs::Whose,
        #[command(subcommand)]
        command: refs::RefCommand,
    },
    /// Search the web for parts, datasheets, models and schematics,
    /// through Parallel or Exa when its key is in the environment.
    Search(search::Search),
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
            Command::Circuit {
                place,
                target,
                command,
            } => circuit::run(command, target, place.projects()).await,
            Command::Sim {
                place,
                target,
                command,
            } => sim::run(command, target, place.projects()).await,
            Command::Models {
                place,
                json,
                command,
            } => models::run(command, place.projects(), json).await,
            Command::Parts {
                place,
                json,
                command,
            } => parts::run(command, place.projects(), json).await,
            Command::Measure {
                place,
                project,
                json,
                command,
            } => measure::run(command, project, place.projects(), json).await,
            Command::Sounds {
                place,
                json,
                command,
            } => sounds::run(command, place.projects(), json).await,
            Command::Audio {
                place,
                target,
                command,
            } => audio::run(command, target, place.projects()).await,
            Command::Play {
                place,
                target,
                command,
            } => play::run(command, target, place.projects()).await,
            Command::Live {
                place,
                target,
                command,
            } => live::run(command, target, place.projects()).await,
            Command::Board {
                place,
                target,
                command,
            } => board::run(command, target, place.projects()).await,
            Command::Bom {
                place,
                target,
                command,
            } => bom::run(command, target, place.projects()).await,
            Command::Build {
                place,
                target,
                command,
            } => build::run(command, target, place.projects()).await,
            Command::Heat {
                place,
                target,
                command,
            } => heat::run(command, target, place.projects()).await,
            Command::Enclosure {
                place,
                target,
                command,
            } => enclosure::run(command, target, place.projects()).await,
            Command::Import {
                place,
                project,
                json,
                command,
            } => import::run(command, project, json, place.projects()).await,
            Command::Ref {
                place,
                whose,
                command,
            } => refs::run(command, whose, place.projects()).await,
            Command::Search(args) => search::run(args).await,
            Command::Mcp { place } => {
                // Started in a projects repository, it serves that one.
                let here = match &place.projects {
                    Some(_) => None,
                    None => std::env::current_dir().ok().and_then(|directory| {
                        directory
                            .ancestors()
                            .find(|at| at.join("daudio.toml").is_file())
                            .map(Path::to_owned)
                    }),
                };
                let projects = match here {
                    Some(here) => here,
                    None => place.projects()?,
                };
                mcp::run(&projects).await.map(|()| ExitCode::SUCCESS)
            }
            Command::Show {
                place,
                target,
                view,
                sheet,
            } => shown(&place, target.as_deref(), view.as_deref(), sheet.as_deref()).await,
            Command::Url { place, page } => show(&place, None, &page).await,
            Command::Projects { place, command } => match place.projects() {
                Ok(directory) => projects::run(command, &directory)
                    .await
                    .map(|()| ExitCode::SUCCESS),
                Err(error) => Err(error.into()),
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

async fn serve(args: Serve) -> Outcome {
    let config = Config {
        projects: args.place.projects()?,
        runtime_dir: runtime::default_runtime_dir()?,
        port: args.port,
        web: match args.web_dir {
            Some(directory) => WebSource::Directory(directory),
            None => WebSource::for_this_build(),
        },
        git: daudio_server::git::Git::new(),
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

/// `daudio show TARGET`, or with no target `daudio url PAGE`: both need
/// the running backend.
/// What the canvas was asked to show, as a command and a tool say it.
pub(crate) fn showing(shown: &serde_json::Value) -> String {
    let key = shown["key"].as_str().map(|key| key.replacen(':', " ", 1));
    let said = match (key, shown["view"].as_str()) {
        (Some(key), Some(view)) => format!("showing {key} in the {view}"),
        (Some(key), None) => format!("showing {key}"),
        (None, Some(view)) => format!("showing the {view}"),
        (None, None) if shown["sheet"].is_string() => "showing the schematic".to_owned(),
        (None, None) => "showing nothing new".to_owned(),
    };
    match shown["sheet"].as_str() {
        Some("single") => format!("{said}, on a single sheet"),
        Some(_) => format!("{said}, by stage"),
        None => said,
    }
}

async fn shown(
    place: &Where,
    target: Option<&str>,
    view: Option<&str>,
    sheet: Option<&str>,
) -> Outcome {
    if let Some(problem) = view.and_then(daudio_core::view::view_problem) {
        return Err(problem.into());
    }
    daudio_core::circuit::Arrangement::named(sheet)?;
    let projects = place.projects()?;
    let Status::Running(info) = client::status(&runtime::default_runtime_dir()?, &projects).await?
    else {
        return Err("the backend is not running; start it with `daudio up`".into());
    };
    let shown = client::post(
        &info,
        "/api/circuit/show",
        &json!({ "target": target, "view": view, "sheet": sheet }),
    )
    .await
    .map_err(|error| {
        let text = error.to_string();
        match text.rfind(" (") {
            Some(at) if text.ends_with(')') => text[..at].to_owned(),
            _ => text,
        }
    })?;
    println!("{}", showing(&shown));
    Ok(ExitCode::SUCCESS)
}

async fn show(place: &Where, target: Option<&str>, page: &str) -> Outcome {
    let projects = place.projects()?;
    let Status::Running(info) = client::status(&runtime::default_runtime_dir()?, &projects).await?
    else {
        return Err("the backend is not running; start it with `daudio up`".into());
    };
    match target {
        Some(target) => {
            let shown = client::post(&info, "/api/circuit/show", &json!({ "target": target }))
                .await
                .map_err(|error| {
                    let text = error.to_string();
                    match text.rfind(" (") {
                        Some(at) if text.ends_with(')') => text[..at].to_owned(),
                        _ => text,
                    }
                })?;
            let key = shown["key"].as_str().unwrap_or_default();
            println!("showing {}", key.replacen(':', " ", 1));
        }
        None => println!("{}/{page}#token={}", info.base_url(), info.token),
    }
    Ok(ExitCode::SUCCESS)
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
