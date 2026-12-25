//! `daudio circuit`: checking and tidying circuit files, by path.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Subcommand;
use daudio_core::circuit::Circuit;

#[derive(Subcommand)]
pub enum CircuitCommand {
    /// Say what is wrong with circuit files, naming the component and the
    /// field. Exits 1 if anything is.
    Check {
        #[arg(required = true, value_name = "FILE")]
        files: Vec<PathBuf>,
    },
    /// Rewrite circuit files in the one way they are written: keys in
    /// order, one component per line. A file that is not a circuit is
    /// left as it is.
    Format {
        #[arg(required = true, value_name = "FILE")]
        files: Vec<PathBuf>,
        /// Change nothing; exit 1 if a file would change.
        #[arg(long)]
        check: bool,
    },
}

fn read(file: &PathBuf) -> Result<(String, Circuit), String> {
    let text = std::fs::read_to_string(file).map_err(|error| error.to_string())?;
    let circuit = Circuit::from_json(&text).map_err(|error| error.to_string())?;
    Ok((text, circuit))
}

pub fn run(command: CircuitCommand) -> ExitCode {
    let mut clean = true;
    match command {
        CircuitCommand::Check { files } => {
            for file in &files {
                match read(file) {
                    Err(error) => {
                        clean = false;
                        println!("{}: {error}", file.display());
                    }
                    Ok((_, circuit)) => {
                        let problems = circuit.problems();
                        clean &= problems.is_empty();
                        for problem in &problems {
                            println!("{}: {problem}", file.display());
                        }
                        if problems.is_empty() {
                            println!(
                                "{}: ok, {} components on {} nets",
                                file.display(),
                                circuit.components.len(),
                                circuit.used_nets().len()
                            );
                        }
                    }
                }
            }
        }
        CircuitCommand::Format { files, check } => {
            for file in &files {
                match read(file) {
                    Err(error) => {
                        clean = false;
                        eprintln!("{}: {error}", file.display());
                    }
                    Ok((text, circuit)) => {
                        let tidy = circuit.to_json();
                        if tidy == text {
                            continue;
                        }
                        if check {
                            clean = false;
                            println!("{}: would be rewritten", file.display());
                        } else if let Err(error) = std::fs::write(file, tidy) {
                            clean = false;
                            eprintln!("{}: {error}", file.display());
                        } else {
                            println!("{}: rewritten", file.display());
                        }
                    }
                }
            }
        }
    }
    if clean {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
