//! `daudio build`: the production plan of a project, the little the
//! project keeps for it, and the log of the units that were built
//! (`docs/build.md`).

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, Subcommand};
use daudio_core::ProjectPath;
use daudio_core::build::{BuildOp, Unit};
use daudio_core::circuit::Circuit;
use daudio_core::parts::Part;
use daudio_server::build::{self, Given, Planned};
use daudio_server::client;
use serde_json::{Value, json};

use crate::circuit;
use crate::projects::{Backend, backend, without_status};
use crate::sim::{self, Which};

type Failure = Box<dyn std::error::Error>;

/// What a plan is, for the command's help and the tools'.
pub(crate) const ABOUT: &str = "A production plan is worked out from the project each time and \
    kept nowhere: what must hold before anything is ordered, what to order from whom, how to \
    put it together, how to wire it, and what a built unit is held to. Readiness is gates, \
    each `pass`, `fail` or `not known`, each with the command that shows it: the circuit has \
    no problems; the targets are met; the board is its circuit and passes its rules; each \
    chosen part's package is the footprint the board has for it; everything fits the \
    enclosure; no part is over its heat; every line of the bill is a real part; every line has \
    an offer in the region; nothing recorded of sources is wrong. Orders are the parts by \
    seller for the whole batch with spares (a rule of ours, said in the plan), the board from \
    a maker and the enclosure with its drilling, the longest stated lead first; what a page \
    did not state (a lead time, shipping) is not known and said so. Assembly is steps, the \
    lowest parts first, each part by its reference, its value and where it is on the board, \
    with the board's picture and those parts ringed; a stripboard's cuts and links come \
    first. Wiring is every wire that is on no board, with a length worked out from where its \
    ends are in the box: between jacks, a footswitch and the board it is the usual true \
    bypass, which no schematic says and the plan says is ours. The test sheet's voltages and \
    supply current are the run at rest's, each with a tolerance of ours. Nothing in it is a \
    certification. A written plan says what it was made from, and `daudio build check` says \
    when the project has changed since. What a project keeps (build.json): how many are \
    built, how the board is ordered, what a serial number starts with.";

const NEEDS_BACKEND: &str = "the backend is not running, and it is the one that writes the \
    log of built units; start it with `daudio up` or `daudio serve`";

#[derive(Args)]
pub struct Target {
    /// The project [default: the selected one]
    #[arg(long, global = true, value_name = "PATH")]
    project: Option<ProjectPath>,
    /// Print the answer as JSON.
    #[arg(long, global = true)]
    json: bool,
}

#[derive(Subcommand)]
pub enum BuildCommand {
    /// Work the plan out and print it, or write it into a directory:
    /// plan.md, checklist.md, plan.pdf, plan.json, the pictures and each
    /// seller's order. This is what `daudio build` alone does.
    #[command(after_help = ABOUT)]
    Plan {
        /// Write the files into this directory, which is made if it is
        /// not there. Never one inside a projects repository.
        #[arg(long, value_name = "DIR")]
        to: Option<PathBuf>,
        /// Run nothing: without a run at rest the test sheet has no
        /// figures, and the targets are not measured.
        #[arg(long)]
        no_run: bool,
    },
    /// Write everything the design is into one directory and one
    /// archive beside it in there: the schematic, the bill of materials,
    /// the board's files for a maker, the enclosure's drawings, solids
    /// and artwork, pictures of the box, the plan, a cover and a
    /// manifest of every file with its hash. A design that is not ready
    /// is packaged all the same, and says so on its cover.
    #[command(after_help = ABOUT)]
    Package {
        /// The directory, which is made if it is not there and must be
        /// empty. Never one inside a projects repository.
        #[arg(long, value_name = "DIR")]
        to: PathBuf,
        /// Run nothing: the plan then lacks its figures, and says so.
        #[arg(long)]
        no_run: bool,
        /// How the artwork is put on the box: uv, waterslide,
        /// waterslide-mirrored, etch or screen.
        #[arg(long, value_name = "PROCESS", default_value = "uv")]
        art: String,
        /// The day the package is of [default: today]: 2027-01-31. Its
        /// drawings carry it, and the age of what pages said is counted
        /// to it. The same project on the same day is the same bytes.
        #[arg(long, value_name = "DAY")]
        day: Option<String>,
    },
    /// Say whether a plan written before is still of the project: give
    /// its plan.json. Fails when it is out of date.
    Check {
        #[arg(value_name = "PLAN.JSON")]
        plan: PathBuf,
        #[arg(long)]
        no_run: bool,
    },
    /// How many are built: 1, 10.
    Units { units: u32 },
    /// The board as a maker is told: its thickness in millimetres and
    /// its finish. An empty one is the usual again (1.6, HASL).
    Board {
        #[arg(long, value_name = "MM")]
        thickness: Option<String>,
        #[arg(long)]
        finish: Option<String>,
    },
    /// What a serial number starts with: OD gives OD-0001. Empty for the
    /// project's name.
    Serial { prefix: String },
    /// Log a unit that was built, in place of the record of its serial
    /// number, and say which readings are outside the test sheet.
    Unit {
        serial: String,
        /// What was measured, by the test sheet's name: --reading
        /// vref=4.48. May be given more than once.
        #[arg(long = "reading", value_name = "NAME=VALUE")]
        readings: Vec<String>,
        /// pass or fail.
        #[arg(long)]
        result: Option<String>,
        #[arg(long)]
        note: Option<String>,
        /// The day it was built [default: today]: 2027-01-31
        #[arg(long, value_name = "DAY")]
        built: Option<String>,
    },
    /// The units that were built, with what was measured on each.
    Built,
}

/// The project's plan. With `run` the circuit is run at rest and the
/// targets are measured, in the backend if it is running; without, the
/// plan says what it lacks.
pub(crate) async fn planned(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    run: bool,
    day: Option<&str>,
) -> Result<(ProjectPath, Circuit, Vec<Part>, Planned), Failure> {
    let (store, project, circuit) = circuit::on_disk(projects, chosen).await?;
    let catalogue = daudio_server::parts::all_of(store.repository())?;
    let shelf = crate::buying::shelf(projects)?;
    let directory = store.directory(&project);
    let rest = if run {
        sim::analysed(projects, Some(&project), Which::Named("op".to_owned()))
            .await
            .ok()
            .and_then(|report| build::rest_of(&report))
    } else {
        None
    };
    let targets = daudio_server::measure::targets(&directory)?;
    let verdicts = if run && !targets.targets.is_empty() {
        crate::measure::checked(projects, Some(&project))
            .await
            .ok()
            .map(|(_, verdicts, _)| verdicts)
    } else {
        None
    };
    let refs = daudio_server::refs::library_of(store.repository())
        .map(|(_, problems)| problems)
        .unwrap_or_default();
    let today = day.map_or_else(crate::buying::today, str::to_owned);
    let planned = build::planned(&Given {
        directory: &directory,
        name: project.name().unwrap_or("project"),
        circuit: &circuit,
        catalogue: &catalogue,
        shelf: &shelf,
        rest: rest.as_ref(),
        verdicts: verdicts.as_deref(),
        refs: &refs,
        today: &today,
    })?;
    Ok((project, circuit, catalogue, planned))
}

/// Where the finished box is seen from, in a package's pictures.
pub(crate) const SIDES: [&str; 5] = ["three-quarter", "top", "front", "back", "left"];

/// Writes everything a design is into a directory of its own, with a
/// cover, a manifest and one archive of it all: each file by the writer
/// there is for it. The package, and the archive's name.
pub(crate) async fn package(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    to: &Path,
    run: bool,
    art: &str,
    day: Option<&str>,
) -> Result<(ProjectPath, daudio_core::package::Package, String), Failure> {
    use daudio_core::circuit::Arrangement;
    use daudio_core::package::{Entry, MANIFEST, Package, tar};
    use daudio_core::view::Overlays;
    use daudio_server::render;
    daudio_core::enclosure::art::process_named(art)?;
    // The one thing of a package that is not the project's: the day its
    // drawings carry and the age of an offer is counted to. It is asked
    // of the clock once, here, or given.
    let day = match day {
        Some(day) => {
            chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d")
                .map_err(|_| format!("`{day}` is not a day: write it as 2027-01-31"))?;
            day.to_owned()
        }
        None => crate::buying::today(),
    };
    let (project, circuit, catalogue, planned) = planned(projects, chosen, run, Some(&day)).await?;
    outside(projects, to, "a package")?;
    if std::fs::read_dir(to).is_ok_and(|mut entries| entries.next().is_some()) {
        return Err(format!(
            "{} is not empty: a package is written into a directory of its own",
            to.display()
        )
        .into());
    }
    let (store, _, _) = circuit::on_disk(projects, Some(&project)).await?;
    let name = project.name().unwrap_or("design").to_owned();
    let (commit, changed) = build::revision(
        &daudio_server::git::Git::new(),
        store.repository(),
        &project,
    );
    let mut package = Package::of(&planned.plan, &commit, changed);
    package.day.clone_from(&day);
    package.name.clone_from(&name);
    // Each file as it is written: where, what it was made from, what it
    // is.
    let mut listed: Vec<(String, String, String)> = Vec::new();
    let put = |folder: &str, file: &str, bytes: &[u8]| -> Result<String, Failure> {
        let directory = to.join(folder);
        std::fs::create_dir_all(&directory)
            .map_err(|error| format!("{} cannot be made: {error}", directory.display()))?;
        let path = directory.join(file);
        std::fs::write(&path, bytes)
            .map_err(|error| format!("{} cannot be written: {error}", path.display()))?;
        Ok(if folder.is_empty() {
            file.to_owned()
        } else {
            format!("{folder}/{file}")
        })
    };
    // What an exporter wrote into a folder, by the names it gave back.
    let under =
        |folder: &str, wrote: Vec<(String, String)>, of: &str| -> Vec<(String, String, String)> {
            wrote
                .into_iter()
                .map(|(path, about)| {
                    let file = Path::new(&path)
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or(path);
                    (format!("{folder}/{file}"), of.to_owned(), about)
                })
                .collect()
        };

    // The schematic, both ways it is arranged.
    for (arrangement, ending, about) in [
        (Arrangement::Staged, "", "the schematic, by stage"),
        (
            Arrangement::Single,
            "-single",
            "the schematic, as a single sheet",
        ),
    ] {
        let wanted = circuit::Wanted {
            arrangement,
            stage: None,
            dark: false,
            title: true,
            day: Some(&day),
            overlays: Overlays::default(),
        };
        let (_, picture) = circuit::pictured(projects, Some(&project), wanted).await?;
        for (file, bytes) in [
            (
                format!("{name}{ending}.svg"),
                picture.svg.clone().into_bytes(),
            ),
            (format!("{name}{ending}.pdf"), render::pdf(&picture)?),
        ] {
            listed.push((
                put("schematic", &file, &bytes)?,
                "circuit.json".to_owned(),
                about.to_owned(),
            ));
        }
    }

    // The bill of materials, and what to buy where as far as pages said.
    let (_, list) = crate::bom::shown(projects, Some(&project), run).await?;
    let from = "circuit.json, bom.json, the catalogue and, where there is one, the run at rest";
    for (file, text, about) in [
        (
            format!("{name}-bom.csv"),
            list.csv(),
            "the bill of materials, for a spreadsheet",
        ),
        (
            format!("{name}-bom.md"),
            list.table(),
            "the bill of materials, as a table",
        ),
    ] {
        listed.push((
            put("bom", &file, text.as_bytes())?,
            from.to_owned(),
            about.to_owned(),
        ));
    }
    match &planned.buying {
        Some(buying) => listed.push((
            put(
                "bom",
                &format!("{name}-buying.txt"),
                buying.text().as_bytes(),
            )?,
            "the bill of materials and the offers kept, for the units of the plan".to_owned(),
            "what to buy where, as far as pages said".to_owned(),
        )),
        None => package
            .lacks
            .push("where to buy: no offer is kept for any line of the bill".to_owned()),
    }

    // The board, as a maker is given it.
    if planned.board.is_some() {
        let (_, wrote, _) =
            crate::board::export(projects, Some(&project), &to.join("board"), true).await?;
        listed.extend(under("board", wrote, "board.json and circuit.json"));
    } else {
        package
            .lacks
            .push("the board's files: the project has no board (`daudio board new`)".to_owned());
    }

    // The enclosure: drawings, templates, artwork, solids; and how the
    // finished box looks.
    let (_, found, _, _) = crate::enclosure::shown(projects, Some(&project), &[]).await?;
    if found.shape.is_some() && !found.items.is_empty() {
        let (_, wrote) =
            crate::enclosure::export(projects, Some(&project), &to.join("enclosure"), art).await?;
        listed.extend(under(
            "enclosure",
            wrote,
            "enclosure.json and, for the box as solids, board.json",
        ));
        for side in SIDES {
            let look = crate::enclosure::look_of(Some(side), None, None, false)?;
            let (_, picture) = crate::enclosure::shaded_picture(
                projects,
                Some(&project),
                &look,
                [1200, 900],
                false,
            )
            .await?;
            listed.push((
                put("pictures", &format!("{name}-{side}.png"), &picture.bytes)?,
                "enclosure.json and board.json".to_owned(),
                format!("the finished box, seen {}", look.said()),
            ));
        }
        // The artwork as its designer looks at it, panel by panel, and
        // what is said of it: the brief, the marks, the measure.
        let panels: Vec<String> = found
            .art_panels()
            .iter()
            .map(|panel| (*panel).to_owned())
            .collect();
        for panel in &panels {
            let (_, picture) = crate::enclosure::looked(projects, Some(&project), panel).await?;
            listed.push((
                put(
                    "pictures",
                    &format!("{name}-art-{panel}.png"),
                    &picture.bytes,
                )?,
                "enclosure.json".to_owned(),
                format!("the {panel}'s artwork, with what is on the panel drawn over it"),
            ));
        }
        if !panels.is_empty() || found.artwork.brief.is_some() {
            let seen = daudio_server::enclosure::seen(&found);
            let said = format!(
                "{}\n{}",
                crate::enclosure::art_text(&project, &found),
                seen.text()
            );
            listed.push((
                put("enclosure", &format!("{name}-artwork.txt"), said.as_bytes())?,
                "enclosure.json and the pictures of the project's art/".to_owned(),
                "the artwork: what was asked for, its marks from the back, and how much of \
                 what is seen each family of colour takes"
                    .to_owned(),
            ));
            if let Some(brief) = &found.artwork.brief {
                if let Some(words) = &brief.said {
                    package.artwork.push(format!("Asked for: \"{words}\""));
                }
                for (what, kept) in [
                    ("The subject", &brief.subject),
                    ("The mood", &brief.mood),
                    ("To dominate", &brief.dominant),
                ] {
                    if let Some(kept) = kept {
                        package.artwork.push(format!("{what}: {kept}"));
                    }
                }
            }
            if let Some(first) = seen.text().lines().next() {
                package.artwork.push(format!("Measured: {first}"));
            }
            package
                .artwork
                .extend(seen.faults.iter().map(|fault| format!("Wrong: {fault}")));
        }
    } else {
        package.lacks.push(
            "the enclosure's files and the pictures of the box: the project has no box with \
             anything on it (`daudio enclosure box`, `daudio enclosure place-all`)"
                .to_owned(),
        );
    }

    // The plan.
    let made_from = format!("the project as plan {} has it", planned.plan.of);
    for (file, bytes) in build::files(&planned, &circuit, &catalogue)? {
        let about = match file.as_str() {
            "plan.md" => "the production plan".to_owned(),
            "plan.pdf" => "the production plan, to print".to_owned(),
            "checklist.md" => "the plan as lists to tick".to_owned(),
            "plan.json" => "the plan as data, which says what it was made from".to_owned(),
            other if other.starts_with("order-") => "what to give one seller".to_owned(),
            _ => "a picture of the plan".to_owned(),
        };
        listed.push((put("plan", &file, &bytes)?, made_from.clone(), about));
    }

    // The manifest is of the files as they are in the directory.
    for (file, of, about) in listed {
        let bytes = std::fs::read(to.join(&file))
            .map_err(|error| format!("{file} cannot be read back: {error}"))?;
        package.files.push(Entry {
            sha256: build::sha256(&bytes),
            bytes: bytes.len() as u64,
            file,
            of,
            about,
        });
    }
    package.put_in_order();
    // The cover says what is in the folders, and is listed too.
    let pages = package.pages(&daudio_core::scene::PAPER);
    for (file, bytes, about) in [
        (
            "cover.md",
            package.cover().into_bytes(),
            "the cover: the design, its version, the commit, and whether it is ready",
        ),
        ("cover.pdf", build::pdf(&pages)?, "the cover, to print"),
    ] {
        put("", file, &bytes)?;
        package.files.push(Entry {
            file: file.to_owned(),
            sha256: build::sha256(&bytes),
            bytes: bytes.len() as u64,
            of: "the plan's gates and this manifest's list".to_owned(),
            about: about.to_owned(),
        });
    }
    package.put_in_order();
    put("", MANIFEST, package.manifest().as_bytes())?;

    // One archive of it all, the manifest first.
    let mut kept: Vec<(String, Vec<u8>)> = vec![(
        format!("{name}/{MANIFEST}"),
        package.manifest().into_bytes(),
    )];
    for entry in &package.files {
        let bytes = std::fs::read(to.join(&entry.file))
            .map_err(|error| format!("{} cannot be read back: {error}", entry.file))?;
        kept.push((format!("{name}/{}", entry.file), bytes));
    }
    let held: Vec<(String, &[u8])> = kept
        .iter()
        .map(|(file, bytes)| (file.clone(), bytes.as_slice()))
        .collect();
    let archive = format!("{name}.tar");
    put("", &archive, &tar(&held)?)?;
    Ok((project, package, archive))
}

/// A package as a command and a tool say it.
pub(crate) fn packaged_text(
    project: &ProjectPath,
    to: &Path,
    package: &daudio_core::package::Package,
    archive: &str,
) -> String {
    let mut text = format!(
        "{project}: packaged into {}: {} files, the manifest, and {archive} of them all\n\
         version {}, {}\n{}\n",
        to.display(),
        package.files.len(),
        package.version,
        if package.commit.is_empty() {
            "no commit".to_owned()
        } else if package.changed {
            format!("commit {} with changes not committed", package.commit)
        } else {
            format!("commit {}", package.commit)
        },
        package.standing()
    );
    for gate in package.gates.iter().filter(|gate| gate.state != "pass") {
        text.push_str(&format!(
            "  {}: {} ({}); `{}` shows it\n",
            gate.name, gate.state, gate.said, gate.command
        ));
    }
    for lack in &package.lacks {
        text.push_str(&format!("  not here: {lack}\n"));
    }
    text
}

/// Refuses a directory inside the projects repository, asked before
/// anything is made: the nearest directory above it that is there, as
/// it really is, and the rest of the path under that.
fn outside(projects: &Path, to: &Path, what: &str) -> Result<(), Failure> {
    let whole = std::path::absolute(to)?;
    let mut there = whole.as_path();
    while !there.exists() {
        match there.parent() {
            Some(above) => there = above,
            None => break,
        }
    }
    let rest = whole.strip_prefix(there).unwrap_or(Path::new(""));
    let (inside, repository) = (there.canonicalize()?.join(rest), projects.canonicalize()?);
    if inside.starts_with(&repository) {
        return Err(format!(
            "{} is inside the projects repository: {what} is written somewhere else",
            to.display()
        )
        .into());
    }
    Ok(())
}

/// Writes a plan's files into a directory, which may not be in a
/// projects repository. The names written.
pub(crate) fn write(
    projects: &Path,
    to: &Path,
    planned: &Planned,
    circuit: &Circuit,
    catalogue: &[Part],
) -> Result<Vec<String>, Failure> {
    let files = build::files(planned, circuit, catalogue)?;
    outside(projects, to, "a plan")?;
    std::fs::create_dir_all(to).map_err(|error| format!("{}: {error}", to.display()))?;
    let mut names = Vec::new();
    for (name, bytes) in files {
        let file = to.join(&name);
        std::fs::write(&file, bytes).map_err(|error| format!("{}: {error}", file.display()))?;
        names.push(name);
    }
    Ok(names)
}

/// Changes what the project keeps for building, all or none.
pub(crate) async fn edit(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    ops: &[BuildOp],
) -> Result<(ProjectPath, Vec<String>), Failure> {
    let (store, project, _) = circuit::on_disk(projects, chosen).await?;
    let said = build::edit(&store.directory(&project), ops)?;
    Ok((project, said))
}

/// Gives the backend a built unit to log. Its answer: the unit as kept,
/// and which readings are outside the test sheet.
pub(crate) async fn log(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    unit: &Unit,
) -> Result<Value, Failure> {
    match backend(projects).await? {
        Backend::Running(info) => {
            let mut body = json!({ "unit": unit });
            if let Some(project) = chosen {
                body["project"] = json!(project);
            }
            client::post(&info, "/api/build/unit", &body)
                .await
                .map_err(without_status)
        }
        Backend::None(_) => Err(NEEDS_BACKEND.into()),
    }
}

/// The units built of a project.
pub(crate) async fn built(
    projects: &Path,
    chosen: Option<&ProjectPath>,
) -> Result<(ProjectPath, Vec<Unit>), Failure> {
    let (store, project, _) = circuit::on_disk(projects, chosen).await?;
    let units = build::units_of(store.repository(), &project.to_string())?;
    Ok((project, units))
}

/// A reading as a command gives it: `vref=4.48`.
pub(crate) fn reading(text: &str) -> Result<(String, String), Failure> {
    match text.split_once('=') {
        Some((name, value)) if !name.trim().is_empty() => {
            Ok((name.trim().to_owned(), value.trim().to_owned()))
        }
        _ => Err(format!("a reading is NAME=VALUE, and `{text}` is not").into()),
    }
}

/// What logging a unit answered, in words.
pub(crate) fn logged_text(answer: &Value) -> String {
    let mut text = format!(
        "{}: unit {} {}\n",
        answer["project"].as_str().unwrap_or_default(),
        answer["unit"]["serial"].as_str().unwrap_or_default(),
        if answer["changed"] == true {
            "is logged"
        } else {
            "was already logged as it is"
        }
    );
    for line in answer["outside"].as_array().into_iter().flatten() {
        text.push_str(&format!(
            "  outside: {}\n",
            line.as_str().unwrap_or_default()
        ));
    }
    text
}

/// The log of built units, in words.
pub(crate) fn built_text(project: &ProjectPath, units: &[Unit]) -> String {
    if units.is_empty() {
        return format!("{project}: no unit is logged\n");
    }
    let mut text = format!("{project}:\n");
    for unit in units {
        text.push_str(&format!(
            "{}  {}  {}{}{}\n",
            unit.serial,
            unit.built,
            if unit.result.is_empty() {
                "no result"
            } else {
                &unit.result
            },
            if unit.of.is_empty() {
                String::new()
            } else {
                format!("  built to plan {}", unit.of)
            },
            if unit.note.is_empty() {
                String::new()
            } else {
                format!("  {}", unit.note)
            }
        ));
        for (name, value) in &unit.readings {
            text.push_str(&format!("    {name}: {value}\n"));
        }
    }
    text
}

pub async fn run(
    command: Option<BuildCommand>,
    target: Target,
    projects: std::io::Result<PathBuf>,
) -> Result<ExitCode, Failure> {
    let projects = projects?;
    let chosen = target.project.as_ref();
    let op = match command.unwrap_or(BuildCommand::Plan {
        to: None,
        no_run: false,
    }) {
        BuildCommand::Plan { to, no_run } => {
            let (project, circuit, catalogue, planned) =
                planned(&projects, chosen, !no_run, None).await?;
            let written = match &to {
                Some(to) => Some(write(&projects, to, &planned, &circuit, &catalogue)?),
                None => None,
            };
            if target.json {
                println!(
                    "{:#}",
                    json!({ "project": project, "plan": planned.plan, "written": written })
                );
            } else if let (Some(to), Some(names)) = (&to, &written) {
                println!(
                    "{project}: wrote the plan to {}: {}\n{}",
                    to.display(),
                    names.join(", "),
                    if planned.plan.ready {
                        "every gate passes".to_owned()
                    } else {
                        format!(
                            "not ready: {} of {} gates do not pass",
                            planned
                                .plan
                                .gates
                                .iter()
                                .filter(|gate| gate.state != "pass")
                                .count(),
                            planned.plan.gates.len()
                        )
                    }
                );
            } else {
                print!("{project}:\n{}", planned.plan.text());
            }
            return Ok(ExitCode::SUCCESS);
        }
        BuildCommand::Package {
            to,
            no_run,
            art,
            day,
        } => {
            let (project, package, archive) =
                package(&projects, chosen, &to, !no_run, &art, day.as_deref()).await?;
            if target.json {
                println!(
                    "{:#}",
                    json!({ "project": project, "to": to, "archive": archive, "package": package })
                );
            } else {
                print!("{}", packaged_text(&project, &to, &package, &archive));
            }
            return Ok(ExitCode::SUCCESS);
        }
        BuildCommand::Check { plan, no_run } => {
            let text = std::fs::read_to_string(&plan)
                .map_err(|error| format!("{}: {error}", plan.display()))?;
            let (project, _, _, planned) = planned(&projects, chosen, !no_run, None).await?;
            let stale = build::out_of_date(&text, &planned.plan)?;
            if target.json {
                println!(
                    "{:#}",
                    json!({ "project": project, "out_of_date": stale, "of": planned.plan.of })
                );
            } else if stale {
                println!(
                    "{project}: {} is out of date: the project has changed since it was \
                     written; write it again with `daudio build plan --to DIR`",
                    plan.display()
                );
            } else {
                println!("{project}: {} is of the project as it is", plan.display());
            }
            return Ok(if stale {
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            });
        }
        BuildCommand::Unit {
            serial,
            readings,
            result,
            note,
            built,
        } => {
            let unit = Unit {
                serial,
                built: built.unwrap_or_else(crate::buying::today),
                of: String::new(),
                readings: readings
                    .iter()
                    .map(|text| reading(text))
                    .collect::<Result<_, _>>()?,
                result: result.unwrap_or_default(),
                note: note.unwrap_or_default(),
            };
            let answer = log(&projects, chosen, &unit).await?;
            if target.json {
                println!("{answer:#}");
            } else {
                print!("{}", logged_text(&answer));
            }
            return Ok(ExitCode::SUCCESS);
        }
        BuildCommand::Built => {
            let (project, units) = built(&projects, chosen).await?;
            if target.json {
                println!("{:#}", json!({ "project": project, "units": units }));
            } else {
                print!("{}", built_text(&project, &units));
            }
            return Ok(ExitCode::SUCCESS);
        }
        BuildCommand::Units { units } => BuildOp::Units { units },
        BuildCommand::Board { thickness, finish } => BuildOp::Board { thickness, finish },
        BuildCommand::Serial { prefix } => BuildOp::Serial { prefix },
    };
    let (project, said) = edit(&projects, chosen, &[op]).await?;
    if target.json {
        println!("{:#}", json!({ "project": project, "result": said }));
    } else {
        println!("{project}: {}", said.join("; "));
    }
    Ok(ExitCode::SUCCESS)
}
