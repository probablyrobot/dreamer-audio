//! `daudio`: the program the user and the agent run.

use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("--version" | "-V") => {
            println!("{} {}", daudio_core::PROGRAM, daudio_server::version());
            ExitCode::SUCCESS
        }
        Some("--help" | "-h") | None => {
            println!("{}", usage());
            ExitCode::SUCCESS
        }
        Some(other) => {
            eprintln!(
                "{}: unknown command `{other}`\n\n{}",
                daudio_core::PROGRAM,
                usage()
            );
            ExitCode::from(2)
        }
    }
}

fn usage() -> String {
    format!(
        "{program} {version}\nAn analog electronics workbench for Dreamer.\n\nUsage: {program} [--version | --help]",
        program = daudio_core::PROGRAM,
        version = daudio_server::version(),
    )
}
