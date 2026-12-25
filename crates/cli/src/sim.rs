//! `daudio sim`: what the simulator is given.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Subcommand;
use daudio_core::ProjectPath;
use daudio_core::models::Library;
use daudio_core::netlist::{Netlist, Options, netlist};
use serde_json::json;

use crate::circuit;

type Failure = Box<dyn std::error::Error>;

#[derive(Subcommand)]
pub enum SimCommand {
    /// Print the SPICE netlist of the circuit: its models, supplies,
    /// source, load and components, with no analysis. The same circuit
    /// gives the same text. Exits 1, saying why, if the circuit cannot be
    /// simulated.
    Netlist {
        /// Print only the netlist's hash, the name its runs are kept under.
        #[arg(long)]
        hash: bool,
    },
}

/// The netlist of a project's circuit, or what keeps it from being
/// simulated, a line for each.
pub(crate) async fn netlist_of(
    projects: &std::path::Path,
    chosen: Option<&ProjectPath>,
) -> Result<(ProjectPath, Result<Netlist, Vec<String>>), Failure> {
    let (_, project, circuit) = circuit::on_disk(projects, chosen).await?;
    let made = netlist(&circuit, Library::generic(), Options::default())
        .map_err(|problems| problems.iter().map(ToString::to_string).collect());
    Ok((project, made))
}

pub async fn run(
    command: SimCommand,
    target: circuit::Target,
    projects: std::io::Result<PathBuf>,
) -> Result<ExitCode, Failure> {
    let projects = projects?;
    match command {
        SimCommand::Netlist { hash } => {
            let (project, made) = netlist_of(&projects, target.project()).await?;
            match made {
                Ok(made) if target.json() => println!(
                    "{:#}",
                    json!({ "project": project, "hash": made.hash(), "netlist": made.text })
                ),
                Ok(made) if hash => println!("{}", made.hash()),
                Ok(made) => print!("{}", made.text),
                Err(problems) => {
                    if target.json() {
                        println!("{:#}", json!({ "project": project, "problems": problems }));
                    } else {
                        eprintln!("{project} cannot be simulated:");
                        for problem in &problems {
                            eprintln!("  {problem}");
                        }
                    }
                    return Ok(ExitCode::FAILURE);
                }
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}
