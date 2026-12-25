//! `daudio models`: the device models a circuit can be simulated with,
//! and bringing one in from outside.

use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use clap::{Subcommand, ValueEnum};
use daudio_core::models::{Library, Trust};
use daudio_server::client;
use daudio_server::models::{self, Import, Imported, Listed};
use daudio_server::projects::Repository;
use serde_json::json;

use crate::projects::{Backend, backend, without_status};

type Failure = Box<dyn std::error::Error>;

/// What a model is and how one is brought in, for the command's help and
/// the tool's.
pub(crate) const ABOUT: &str = "A model is SPICE text: a `.model` line, or a `.subckt` block for \
    an op-amp or a tube. A component names its model in its `model` field. The models that come \
    with the app are generic: typical of a class of parts (QN_SMALL for a 2N5088 or BC550C, \
    OPAMP_JFET for a TL072, TRIODE_12AX7) and no one part's. A part's own model is imported: \
    from its maker (`vendor`), fitted to a measured part (`measured`), or someone's typical one \
    (`generic`). A `.model` needs nothing more said. A `.subckt` needs the kind of component it \
    is for (opamp, triode, pentode, rectifier_tube, npn, ...), and, where its pins are in \
    another order than ours, the pin of ours on each of its pins in its order: for a subcircuit \
    `.subckt TL072 1 2 3 4 5` whose pins are + - V+ V- OUT that is `+ - v+ v- out` and need not \
    be said; for `.subckt X out inn inp vn vp` it is `out - + v- v+`. Our pins: opamp `+ - v+ v- \
    out`; triode `p g k`; pentode `p g2 g1 k`; rectifier_tube `p1 p2 k`; npn, pnp `c b e`; \
    jfet_n, jfet_p, mosfet_n, mosfet_p `d g s`; diode, led, zener `a k`. Write `0` for a pin of \
    the model to hold at the ground. Other models the text holds that the one asked for uses \
    come with it. Before anything is kept each model is run in a small circuit of its kind (a \
    follower for an op-amp, a biased stage for a tube or transistor), and what it did there is \
    the answer; one that does not do what its kind does is refused, which is how a wrong pin \
    order shows. An imported model is kept in the projects repository's database with its \
    source, its license and the day, never in the app.";

#[derive(Clone, Copy, ValueEnum)]
pub enum TrustName {
    /// The maker's own model of the part.
    Vendor,
    /// Fitted to measurements of a part.
    Measured,
    /// Typical of a family of parts.
    Generic,
}

impl From<TrustName> for Trust {
    fn from(name: TrustName) -> Self {
        match name {
            TrustName::Vendor => Self::Vendor,
            TrustName::Measured => Self::Measured,
            TrustName::Generic => Self::Generic,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
pub enum Channel {
    N,
    P,
}

#[derive(Subcommand)]
pub enum ModelsCommand {
    /// List the models: the generic ones that come with the app, and the
    /// ones imported into this projects repository.
    List {
        /// Only those for this kind of component: npn, opamp, triode, ...
        #[arg(long = "for", value_name = "KIND")]
        kind: Option<String>,
        /// Only the imported ones.
        #[arg(long)]
        imported: bool,
    },
    /// Print everything known of a model, and its SPICE text. Given a
    /// part's name instead (2N5088), says which generic model is of its
    /// class.
    Show { name: String },
    /// Bring in a model from a file or from text: a vendor's `.model` or
    /// `.subckt`, or one of your own. It is run in a test circuit of its
    /// kind first, and refused if it does not do what its kind does.
    /// Needs the backend to be running: it is the database's one writer.
    #[command(after_help = ABOUT)]
    Import {
        /// The file to read; `-` reads standard input.
        #[arg(required_unless_present = "text", conflicts_with = "text")]
        file: Option<PathBuf>,
        /// The SPICE text itself.
        #[arg(long, value_name = "SPICE")]
        text: Option<String>,
        /// Bring in only this model of the text, with what it uses.
        /// May be given more than once.
        #[arg(long = "name", value_name = "MODEL")]
        names: Vec<String>,
        /// The kind of component a subcircuit is a model of.
        #[arg(long = "for", value_name = "KIND")]
        kind: Option<String>,
        /// Our pin on each of the subcircuit's pins, in its order:
        /// "out - + v- v+".
        #[arg(long, value_name = "PINS", allow_hyphen_values = true)]
        pins: Option<String>,
        /// How far to trust it.
        #[arg(long, value_enum)]
        trust: TrustName,
        /// What it is, in a line.
        #[arg(long)]
        what: Option<String>,
        /// The parts it stands for, with commas between.
        #[arg(long, value_name = "PARTS")]
        like: Option<String>,
        /// Where it came from: the address it was fetched from.
        #[arg(long)]
        source: Option<String>,
        /// What is known of the right to copy it.
        #[arg(long)]
        license: Option<String>,
        /// What else is worth knowing.
        #[arg(long)]
        note: Option<String>,
        /// Take the place of a model imported before under the same name.
        #[arg(long)]
        replace: bool,
    },
    /// Make a model of the JFET on the bench from two readings: its
    /// pinch-off voltage (the gate voltage at which it stops conducting)
    /// and its saturation current (what it carries with its gate at its
    /// source and 9 V across it). JFETs of one type differ too much for
    /// a typical model to say where a stage will bias. Needs the backend.
    Jfet {
        /// The model's name: J201_A, Q3_MEASURED.
        name: String,
        /// The pinch-off voltage: -1.2
        #[arg(long, value_name = "VOLTS", allow_hyphen_values = true)]
        vp: String,
        /// The saturation current: 2.4m
        #[arg(long, value_name = "AMPERES", allow_hyphen_values = true)]
        idss: String,
        #[arg(long, value_enum, default_value = "n")]
        channel: Channel,
        /// What else is worth knowing: which part, read how.
        #[arg(long)]
        note: Option<String>,
    },
    /// Take an imported model out of the library. Its text goes to the
    /// projects repository's trash. Needs the backend.
    Remove { name: String },
}

/// The models of a projects repository, read from its database.
pub(crate) fn library(projects: &Path) -> Result<Library, Failure> {
    let Some(repository) = Repository::open(projects)? else {
        return Err(format!(
            "{0} is not a projects repository; make one with `daudio projects init {0}`",
            projects.display()
        )
        .into());
    };
    Ok(models::library_of(&repository)?)
}

pub(crate) fn listed(
    projects: &Path,
    kind: Option<&str>,
    imported: bool,
) -> Result<Vec<Listed>, Failure> {
    if let Some(kind) = kind
        && daudio_core::models::pins_of(kind).is_none()
    {
        return Err(format!("{kind} is not a kind of component that has a model").into());
    }
    let mut all = models::listed(&library(projects)?, kind);
    all.retain(|model| !(imported && model.shipped));
    Ok(all)
}

/// The models as lines, the imported ones first.
pub(crate) fn list_text(models: &[Listed]) -> String {
    let mut text = String::new();
    for shipped in [false, true] {
        for model in models.iter().filter(|model| model.shipped == shipped) {
            text.push_str(&model.line());
            text.push('\n');
        }
    }
    if models.is_empty() {
        text.push_str("none\n");
    }
    text
}

pub(crate) fn shown(projects: &Path, name: &str) -> Result<Listed, Failure> {
    let library = library(projects)?;
    match library.get(name) {
        Some(model) => Ok(Listed::of(model, true)),
        None => {
            let like: Vec<&str> = library
                .like(name)
                .iter()
                .map(|model| model.name.as_str())
                .collect();
            Err(if like.is_empty() {
                format!("there is no model named {name}; see `daudio models list`")
            } else {
                format!(
                    "there is no model named {name}; {} is a generic model of its class, or \
                     import the part's own",
                    like.join(" or ")
                )
            }
            .into())
        }
    }
}

const NEEDS_BACKEND: &str = "the backend is not running, and it is the one that writes the \
    model library; start it with `daudio up` or `daudio serve`";

pub(crate) async fn import(projects: &Path, import: &Import) -> Result<Imported, Failure> {
    match backend(projects).await? {
        Backend::Running(info) => {
            let answer = client::post_within(
                &info,
                "/api/models/import",
                &serde_json::to_value(import)?,
                Duration::from_secs(600),
            )
            .await
            .map_err(without_status)?;
            Ok(serde_json::from_value(answer)?)
        }
        Backend::None(_) => Err(NEEDS_BACKEND.into()),
    }
}

pub(crate) async fn remove(projects: &Path, name: &str) -> Result<Listed, Failure> {
    match backend(projects).await? {
        Backend::Running(info) => {
            let answer = client::post(&info, "/api/models/remove", &json!({ "name": name }))
                .await
                .map_err(without_status)?;
            Ok(serde_json::from_value(answer["removed"].clone())?)
        }
        Backend::None(_) => Err(NEEDS_BACKEND.into()),
    }
}

/// Words with spaces or commas between.
pub(crate) fn words(text: &str) -> Vec<String> {
    text.split(|c: char| c.is_whitespace() || c == ',')
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The text of a model file, and what to call where it came from.
pub(crate) fn file_text(file: &Path) -> Result<(String, String), Failure> {
    if file == Path::new("-") {
        let mut text = String::new();
        std::io::stdin().read_to_string(&mut text)?;
        return Ok((text, String::new()));
    }
    let bytes = std::fs::read(file).map_err(|error| format!("{}: {error}", file.display()))?;
    // Vendors' files are often in an older encoding; the comments are
    // where that shows, and they are not what is simulated.
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let name = file
        .file_name()
        .map(|name| format!("the file {}", name.to_string_lossy()))
        .unwrap_or_default();
    Ok((text, name))
}

pub async fn run(
    command: ModelsCommand,
    projects: std::io::Result<PathBuf>,
    as_json: bool,
) -> Result<ExitCode, Failure> {
    let projects = projects?;
    match command {
        ModelsCommand::List { kind, imported } => {
            let models = listed(&projects, kind.as_deref(), imported)?;
            if as_json {
                println!("{:#}", json!({ "models": models }));
            } else {
                print!("{}", list_text(&models));
            }
            // What the database holds that is not in the list, and why.
            if let Some(repository) = Repository::open(&projects)? {
                for note in models::left_out_of(&repository)? {
                    eprintln!("note: {note}");
                }
            }
        }
        ModelsCommand::Show { name } => {
            let model = shown(&projects, &name)?;
            if as_json {
                println!("{:#}", json!(model));
            } else {
                print!("{}", model.text());
            }
        }
        ModelsCommand::Import {
            file,
            text,
            names,
            kind,
            pins,
            trust,
            what,
            like,
            source,
            license,
            note,
            replace,
        } => {
            let (text, from) = match (text, file) {
                (Some(text), _) => (text, String::new()),
                (None, Some(file)) => file_text(&file)?,
                (None, None) => unreachable!("clap asks for one"),
            };
            let request = Import {
                text,
                names,
                kind,
                pins: pins.as_deref().map(words),
                trust: trust.into(),
                what: what.unwrap_or_default(),
                like: like.as_deref().map(words).unwrap_or_default(),
                source: source.unwrap_or(from),
                license: license.unwrap_or_default(),
                note: note.unwrap_or_default(),
                replace,
            };
            let imported = import(&projects, &request).await?;
            if as_json {
                println!("{:#}", json!(imported));
            } else {
                print!("{}", imported.text());
            }
        }
        ModelsCommand::Jfet {
            name,
            vp,
            idss,
            channel,
            note,
        } => {
            let channel = match channel {
                Channel::N => "n",
                Channel::P => "p",
            };
            let request =
                models::measured_jfet(&name, channel, &vp, &idss, note.as_deref().unwrap_or(""))?;
            let imported = import(&projects, &request).await?;
            if as_json {
                println!("{:#}", json!(imported));
            } else {
                print!("{}", imported.text());
            }
        }
        ModelsCommand::Remove { name } => {
            let removed = remove(&projects, &name).await?;
            if as_json {
                println!("{:#}", json!({ "removed": removed }));
            } else {
                println!(
                    "removed {}; its text is in the trash (.trash/models)",
                    removed.name
                );
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}
