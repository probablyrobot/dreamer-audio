//! ngspice held to its run directory (`docs/ngspice.md`, "Held to its
//! directory").
//!
//! A deck is text, and ngspice does what a deck says: it can start a
//! program and write a file. What a model's text may hold is checked
//! before ngspice sees it (`daudio_core::models`); this is the second
//! line, for what that check misses. The simulator is started so that
//! it can write nowhere but the run's own directory, start no program
//! and reach no network, by what the system itself has for that:
//!
//! - macOS: `sandbox-exec` with a profile written here.
//! - Linux: Landlock, on a kernel that has it (5.13 and later). There
//!   it may also make and write a file in `/tmp`, where the C library
//!   puts `tmpfile()` whatever the environment says.
//!
//! Where neither is there the run is made all the same, and
//! [`Hold::said`] says that nothing held it.

use std::path::{Path, PathBuf};

/// How a run of ngspice is held.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hold {
    /// By `sandbox-exec`, with this profile.
    Profile(String),
    /// By Landlock: it may write under this directory and execute this
    /// program, and whether it may start any other.
    Landlock {
        directory: PathBuf,
        program: PathBuf,
        starts: bool,
    },
    /// Not held, and why.
    Nothing(String),
}

/// macOS's own program for starting one under a profile.
const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";

/// The file a name on the path is, as the system would find it.
fn found(program: &Path) -> Option<PathBuf> {
    if program.components().count() > 1 {
        return program.canonicalize().ok();
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|directory| directory.join(program))
        .find(|file| file.is_file())
        .and_then(|file| file.canonicalize().ok())
}

/// Whether a program is a script: a text that names the program that
/// reads it. Such a stand-in for ngspice has to start programs to be
/// one, so it is held to its directory and kept off the network, and
/// not kept from starting them. Which program is run is the user's to
/// say (`DAUDIO_NGSPICE`, the path); no deck says it.
fn script(program: &Path) -> bool {
    use std::io::Read;
    let mut first = [0_u8; 2];
    std::fs::File::open(program)
        .and_then(|mut file| file.read_exact(&mut first))
        .is_ok()
        && first == *b"#!"
}

/// A path as a profile's string.
fn quoted(path: &Path) -> Option<String> {
    let text = path.to_str()?;
    // A profile is Scheme: a quote or a backslash in a path would end
    // the string early, and a control character has no business there.
    if text
        .chars()
        .any(|c| c == '"' || c == '\\' || c.is_control())
    {
        return None;
    }
    Some(format!("\"{text}\""))
}

/// The profile ngspice is started under on macOS.
fn profile(program: &Path, directory: &Path, starts: bool) -> Option<String> {
    let (program, directory) = (quoted(program)?, quoted(directory)?);
    let mut profile = String::from("(version 1)\n(allow default)\n(deny network*)\n");
    if !starts {
        // The one program it is, and no other: a deck's `shell` and
        // `system` have nothing to start and nothing to start it with.
        profile.push_str(&format!(
            "(deny process-fork)\n(deny process-exec*)\n(allow process-exec* (literal {program}))\n"
        ));
    }
    profile.push_str(&format!(
        "(deny file-write*)\n(allow file-write* (subpath {directory}))\n\
         (allow file-write* (literal \"/dev/null\") (literal \"/dev/tty\") \
         (literal \"/dev/dtracehelper\"))\n"
    ));
    Some(profile)
}

impl Hold {
    /// How a run of `program` in `directory` is held on this system.
    pub fn of(program: &Path, directory: &Path) -> Self {
        let Some(program) = found(program) else {
            return Self::Nothing(format!("{} was not found", program.display()));
        };
        let Ok(directory) = directory.canonicalize() else {
            return Self::Nothing(format!("{} is not there", directory.display()));
        };
        let starts = script(&program);
        if cfg!(target_os = "macos") {
            if !Path::new(SANDBOX_EXEC).is_file() {
                return Self::Nothing(format!("this system has no {SANDBOX_EXEC}"));
            }
            return match profile(&program, &directory, starts) {
                Some(profile) => Self::Profile(profile),
                None => Self::Nothing(
                    "the path of ngspice or of its run directory cannot be written in a \
                     sandbox profile"
                        .to_owned(),
                ),
            };
        }
        if cfg!(target_os = "linux") {
            return match linux::ready() {
                Ok(()) => Self::Landlock {
                    directory,
                    program,
                    starts,
                },
                Err(why) => Self::Nothing(why),
            };
        }
        Self::Nothing("nothing of this system is used to hold a program".to_owned())
    }

    /// The command that starts `program` held so, before its arguments.
    pub fn command(&self, program: &Path) -> tokio::process::Command {
        match self {
            Self::Profile(profile) => {
                let mut command = tokio::process::Command::new(SANDBOX_EXEC);
                command.arg("-p").arg(profile).arg(program);
                command
            }
            Self::Landlock { .. } | Self::Nothing(_) => tokio::process::Command::new(program),
        }
    }

    /// Starts a command that [`Hold::command`] made. Landlock holds the
    /// thread that asks for it and every program started from it, so
    /// the program is started from a thread of its own that is held
    /// first and ends at once; the rest of this process is not held.
    pub fn spawn(
        &self,
        mut command: tokio::process::Command,
    ) -> std::io::Result<tokio::process::Child> {
        let Self::Landlock {
            directory,
            program,
            starts,
        } = self
        else {
            return command.spawn();
        };
        let (directory, program, starts) = (directory.clone(), program.clone(), *starts);
        let runtime = tokio::runtime::Handle::current();
        std::thread::spawn(move || {
            let _entered = runtime.enter();
            linux::hold(&directory, &program, starts).map_err(std::io::Error::other)?;
            command.spawn()
        })
        .join()
        .unwrap_or_else(|_| Err(std::io::Error::other("the thread ngspice is started from")))
    }

    /// What holds the run, in words, or that nothing does.
    pub fn said(&self) -> String {
        match self {
            Self::Profile(profile) if profile.contains("(deny process-exec*)") => {
                "held by macOS's sandbox: it writes only in its run directory, starts no \
                 program and reaches no network"
                    .to_owned()
            }
            Self::Profile(_) => "held by macOS's sandbox: it writes only in its run directory \
                                 and reaches no network; it may start programs, being a script \
                                 in ngspice's place"
                .to_owned(),
            Self::Landlock { starts: false, .. } => {
                "held by Landlock: it writes only in its run directory and in /tmp, where it \
                 can make a file and remove none, starts no program, and reaches nothing by \
                 TCP on a kernel from 6.7"
                    .to_owned()
            }
            Self::Landlock { starts: true, .. } => {
                "held by Landlock: it writes only in its run directory and in /tmp, and \
                 reaches nothing by TCP on a kernel from 6.7; it may start the system's \
                 programs, being a script in ngspice's place"
                    .to_owned()
            }
            Self::Nothing(why) => format!(
                "NOT held: ngspice runs with your rights and only the check of a model's text \
                 stands between a model and your files ({why})"
            ),
        }
    }

    pub fn holds(&self) -> bool {
        !matches!(self, Self::Nothing(_))
    }
}

#[cfg(not(target_os = "linux"))]
mod linux {
    use std::path::Path;

    pub fn ready() -> Result<(), String> {
        Err("this is not Linux".to_owned())
    }

    pub fn hold(_directory: &Path, _program: &Path, _starts: bool) -> Result<(), String> {
        Ok(())
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::path::Path;

    use landlock::{
        ABI, Access, AccessFs, AccessNet, PathBeneath, PathFd, Ruleset, RulesetAttr,
        RulesetCreatedAttr, RulesetStatus,
    };

    /// The rights that are asked for: every way of writing a file that
    /// Landlock knows of up to its third version (which added cutting
    /// a file short), and of reaching the network by TCP up to its
    /// fourth. A kernel that has fewer holds what it has.
    const FILES: ABI = ABI::V3;
    const NETWORK: ABI = ABI::V4;

    /// Where the programs that read a script, and the loader every
    /// program is started through, are kept.
    const SYSTEM: [&str; 8] = [
        "/bin",
        "/sbin",
        "/usr/bin",
        "/usr/sbin",
        "/lib",
        "/lib64",
        "/usr/lib",
        "/usr/lib64",
    ];

    /// Where the loader is: a program is started through it, and the
    /// kernel asks for the right to execute it as for the program.
    const LOADERS: [&str; 4] = ["/lib", "/lib64", "/usr/lib", "/usr/lib64"];

    /// Where the C library's `tmpfile()` makes its file, whatever the
    /// environment says, and ngspice makes one in every run.
    const TEMPORARY: &str = "/tmp";

    fn ruleset(directory: &Path, program: &Path, starts: bool) -> Result<RulesetStatus, String> {
        let said = |error: &dyn std::fmt::Display| format!("Landlock: {error}");
        let writing = AccessFs::from_write(FILES);
        let mut rules = Ruleset::default()
            .handle_access(writing | AccessFs::Execute)
            .map_err(|error| said(&error))?
            .handle_access(AccessNet::from_all(NETWORK))
            .map_err(|error| said(&error))?
            .create()
            .map_err(|error| said(&error))?
            .add_rule(PathBeneath::new(
                PathFd::new(directory).map_err(|error| said(&error))?,
                writing,
            ))
            .map_err(|error| said(&error))?
            .add_rule(PathBeneath::new(
                PathFd::new(program).map_err(|error| said(&error))?,
                AccessFs::Execute,
            ))
            .map_err(|error| said(&error))?;
        // What every program writes to and nothing is kept in.
        if let Ok(null) = PathFd::new("/dev/null") {
            rules = rules
                .add_rule(PathBeneath::new(null, AccessFs::WriteFile))
                .map_err(|error| said(&error))?;
        }
        // A file may be made and written there, and none removed.
        if let Ok(temporary) = PathFd::new(TEMPORARY) {
            rules = rules
                .add_rule(PathBeneath::new(
                    temporary,
                    AccessFs::MakeReg | AccessFs::WriteFile | AccessFs::Truncate,
                ))
                .map_err(|error| said(&error))?;
        }
        let executable: &[&str] = if starts { &SYSTEM } else { &LOADERS };
        for place in executable {
            if let Ok(place) = PathFd::new(place) {
                rules = rules
                    .add_rule(PathBeneath::new(place, AccessFs::Execute))
                    .map_err(|error| said(&error))?;
            }
        }
        rules
            .restrict_self()
            .map(|status| status.ruleset)
            .map_err(|error| said(&error))
    }

    /// Whether this kernel has Landlock, found by holding a thread that
    /// does nothing else.
    pub fn ready() -> Result<(), String> {
        static READY: std::sync::OnceLock<Result<(), String>> = std::sync::OnceLock::new();
        READY
            .get_or_init(|| {
                std::thread::spawn(|| {
                    let here = std::env::temp_dir();
                    match ruleset(&here, Path::new("/proc/self/exe"), false)? {
                        RulesetStatus::NotEnforced => {
                            Err("this kernel has no Landlock, or has it switched off".to_owned())
                        }
                        _ => Ok(()),
                    }
                })
                .join()
                .unwrap_or_else(|_| Err("Landlock could not be tried".to_owned()))
            })
            .clone()
    }

    /// Holds the calling thread, and what is started from it.
    pub fn hold(directory: &Path, program: &Path, starts: bool) -> Result<(), String> {
        match ruleset(directory, program, starts)? {
            RulesetStatus::NotEnforced => {
                Err("Landlock did not hold the thread ngspice is started from".to_owned())
            }
            _ => Ok(()),
        }
    }
}
