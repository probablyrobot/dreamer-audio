//! `daudio parts`: the catalogue of real parts, searched and shown
//! without a backend, and added to, changed and taken from with one.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, Subcommand};
use daudio_core::parts::{Change, Condition, FigureFrom, Measure, Part, Query, params};
use daudio_server::client;
use daudio_server::parts;
use daudio_server::projects::Repository;
use serde_json::{Value, json};

use crate::projects::{Backend, backend, without_status};

type Failure = Box<dyn std::error::Error>;

/// What a part is and what is said of one, for the command's help and
/// the tools'.
pub(crate) fn about() -> String {
    let mut text = "A part is something that can be bought: a maker's number (TL072, BC549C), or \
        a class many makers have (R-MF-0.25W-1, a quarter-watt 1% metal film resistor). It is \
        not a model: `model` names the SPICE model that simulates it, which for most is a \
        generic one of its class. A new projects repository has the parts that come with the \
        app; `add` records another, with where it came from. Say only what the source says: a \
        parameter nobody gave is left out.\n\nParameters are written as on a schematic (400, \
        625m, 10M, 1%). These have a meaning, and a part may have others, which are words:\n"
        .to_owned();
    for param in params() {
        let how = match param.measure {
            Measure::Of(unit) => unit.quantity(),
            Measure::Value => "a value",
            Measure::Percent => "a percentage",
            Measure::Number => "a number",
            Measure::Text => "words",
        };
        writeln!(text, "  {} ({how}): {}", param.name, param.what).ok();
    }
    text
}

/// How a search is asked, for the command's help and the tool's.
pub(crate) const ASKING: &str = "Everything given must hold. A condition is a parameter, one of \
    >= <= > < = !=, and a value: voltage>=400, tolerance<=1%, power>=0.5, dielectric=C0G, \
    gain_min>=300. A part that does not have the parameter is not found by it. `value` finds \
    the parts made in that value: 4.7k for resistors and potentiometers, 100n for capacitors.";

/// What is said of a part when it is added, and what can be changed.
#[derive(Args, Default)]
pub struct Said {
    /// Who makes it; `any` for a class that many do.
    #[arg(long)]
    manufacturer: Option<String>,
    /// The maker's number for it, as one orders it.
    #[arg(long)]
    number: Option<String>,
    /// A parameter and its value: voltage=400, tolerance=1%,
    /// package=TO-92. May be given more than once.
    #[arg(long = "param", value_name = "NAME=VALUE")]
    params: Vec<String>,
    /// The address of its datasheet.
    #[arg(long, value_name = "ADDRESS")]
    datasheet: Option<String>,
    /// The SPICE model that simulates it (`daudio models list`).
    #[arg(long)]
    model: Option<String>,
    /// What else is worth knowing, in a line.
    #[arg(long)]
    notes: Option<String>,
    /// A part that can stand in for it, and it for that one. May be
    /// given more than once.
    #[arg(long = "alternate", value_name = "ID")]
    alternates: Vec<String>,
    /// Where the record came from: the datasheet, a distributor's page,
    /// a measurement.
    #[arg(long)]
    source: Option<String>,
    /// Whose the values given with `--param` here are: `sheet` (read on
    /// the maker's datasheet), `measured` (on the part in hand),
    /// `model` (read from a model) or `typed` (nothing to show for it).
    /// Kept with each of them, with the day.
    #[arg(long, value_name = "WHOSE")]
    whose: Option<String>,
    /// With `--whose`: the conditions the values hold under, in words:
    /// "100 µA, 5 V".
    #[arg(long, requires = "whose", value_name = "CONDITIONS")]
    at: Option<String>,
    /// With `--whose`: the day they were read or measured [default:
    /// today]
    #[arg(long, requires = "whose", value_name = "YYYY-MM-DD")]
    day: Option<String>,
    /// With `--whose`: where they were read, where that is not the
    /// part's datasheet.
    #[arg(long, requires = "whose", value_name = "ADDRESS")]
    address: Option<String>,
    /// With `--whose`: which point of the part's spread they are:
    /// `typical`, `least` or `most`.
    #[arg(long, requires = "whose", value_name = "POINT")]
    point: Option<String>,
}

impl Said {
    /// Whose each of the named parameters is, as said beside them;
    /// nothing where nothing was said.
    fn whose(&self, names: impl Iterator<Item = String>) -> BTreeMap<String, FigureFrom> {
        let Some(whose) = &self.whose else {
            return BTreeMap::new();
        };
        let from = FigureFrom {
            whose: whose.trim().to_owned(),
            address: self.address.clone().unwrap_or_default().trim().to_owned(),
            day: self
                .day
                .clone()
                .map_or_else(crate::buying::today, |day| day.trim().to_owned()),
            at: self.at.clone().unwrap_or_default().trim().to_owned(),
            point: self.point.clone().unwrap_or_default().trim().to_owned(),
        };
        names.map(|name| (name, from.clone())).collect()
    }
}

#[derive(Subcommand)]
pub enum PartsCommand {
    /// Find parts: by words of their id, number, maker or notes, by kind,
    /// and by what their parameters are.
    #[command(after_help = ASKING)]
    Search {
        /// Words that must all be in its id, number, maker, model, notes
        /// or an alternate.
        text: Vec<String>,
        /// Only this kind of component: resistor, capacitor, npn, opamp, ...
        #[arg(long)]
        kind: Option<String>,
        /// What a parameter must be: voltage>=400. May be given more
        /// than once.
        #[arg(long = "where", value_name = "CONDITION", allow_hyphen_values = true)]
        conditions: Vec<String>,
        /// A value it must be made in: 4.7k, 100n.
        #[arg(long)]
        value: Option<String>,
        /// Only the parts this model simulates.
        #[arg(long)]
        model: Option<String>,
    },
    /// Print everything known of a part.
    Show { id: String },
    /// Add a part to the catalogue. Needs the backend to be running: it
    /// is the database's one writer.
    #[command(after_help = about())]
    Add {
        /// What to call it here: the part number where that is enough.
        #[arg(required_unless_present = "from")]
        id: Option<String>,
        /// The kind of component it is: resistor, capacitor, npn, ...
        #[arg(long, required_unless_present = "from")]
        kind: Option<String>,
        #[command(flatten)]
        said: Said,
        /// A record to read instead, as `remove` leaves one in the trash.
        #[arg(long, value_name = "FILE", conflicts_with_all = ["id", "kind"])]
        from: Option<PathBuf>,
    },
    /// Change what is said of a part. Only what is given changes. Needs
    /// the backend.
    #[command(after_help = about())]
    Edit {
        id: String,
        /// The kind of component it is.
        #[arg(long)]
        kind: Option<String>,
        #[command(flatten)]
        said: Said,
        /// A parameter to take away. May be given more than once.
        #[arg(long = "unset", value_name = "NAME")]
        unset: Vec<String>,
        /// A part that cannot stand in for it after all. May be given
        /// more than once.
        #[arg(long = "no-alternate", value_name = "ID")]
        no_alternates: Vec<String>,
        /// With `--whose`: a parameter that is there already, to say
        /// whose its value is without changing it. May be given more
        /// than once.
        #[arg(long = "whose-of", value_name = "NAME", requires = "whose")]
        whose_of: Vec<String>,
        /// A parameter to say nothing more of whose it is. May be given
        /// more than once.
        #[arg(long = "no-whose", value_name = "NAME")]
        no_whose: Vec<String>,
    },
    /// Take a part out of the catalogue. Its record goes to the projects
    /// repository's trash. Needs the backend.
    Remove { id: String },
    /// Say which figures a run of the project's circuit models that
    /// nobody has stated, part by part: a capacitor's ESR and leakage,
    /// an inductor's winding, a potentiometer's track, a transformer's
    /// windings, a loudspeaker's figures, the range of a transistor's
    /// gain and of a JFET's saturation current and cut-off. Each with
    /// what is run in its place and whose that is: nothing, a figure
    /// of ours, or the class's of its model. So they can be read from
    /// the parts' sheets and stated.
    Missing {
        /// The project [default: the selected one]
        #[arg(long)]
        project: Option<daudio_core::ProjectPath>,
    },
    /// Say what the seed of this build has that the catalogue has not:
    /// records added to the seed since the catalogue was made, and
    /// parameters its records lack. With `--add`, give them to it: no
    /// value that is there is changed. Needs the backend to add.
    Seed {
        #[arg(long)]
        add: bool,
        /// Give one part the seed's values where its record says
        /// otherwise: all that `daudio parts seed` lists for it, or
        /// only those named with `--figure`. Needs the backend.
        #[arg(long, value_name = "ID", conflicts_with = "add")]
        take: Option<String>,
        /// With `--take`: one thing to take, a parameter's name or
        /// `manufacturer`, `model`, `datasheet`, `notes`. May be given
        /// more than once.
        #[arg(long = "figure", value_name = "NAME", requires = "take")]
        figures: Vec<String>,
    },
    /// A part's live figures: what the live engine plays for it, and
    /// where that came from. With an id alone, get them from the part's
    /// model and keep them beside it: read from a card figure for
    /// figure, or fitted to a diode's subcircuit by running it in
    /// ngspice, with how far the fit is from the model. `--take SOURCE`
    /// makes the figures somebody else's source offers the part's
    /// model, for ngspice and live alike; `--given` does the same with
    /// figures you measured or typed; `--forget` takes the record away.
    /// A tube's figures are read from its model: the numbers Koren's
    /// equations are written with there. An op-amp whose model was
    /// brought in (its maker's) is fitted to runs of that model: its
    /// gain-bandwidth, slew rate and swing as ngspice shows them, in
    /// the one pole that is played, and ngspice goes on running the
    /// model itself. Otherwise an op-amp's are the ones its
    /// own record states: `--stated` writes a model from its
    /// gain-bandwidth, its slew rate and what else of it the record
    /// has (`aol`, `swing`, `ib`, `rin`, `cin`, `rout`), says which
    /// figures were ours for want of the record's, and makes that the
    /// part's model.
    /// `--offered` lists the figures that come with the app, each with
    /// its source's terms, and `--all` gets them for every part that has
    /// a model and no record. Needs the backend, but for `--offered`.
    Live {
        id: Option<String>,
        /// The source to take the part's figures from: `livespice`,
        /// `germaniumbjts`.
        #[arg(long, value_name = "SOURCE")]
        take: Option<String>,
        /// Figures of your own as JSON, with where they are from:
        /// `{"device": "d", "how": "measured", "params": {"is": "2e-9",
        /// "n": "1.8"}, "source": "my bench, ten parts", "license":
        /// "none stated"}`.
        #[arg(long, value_name = "JSON")]
        given: Option<String>,
        /// Write an op-amp's model from what its record states.
        #[arg(long)]
        stated: bool,
        #[arg(long)]
        forget: bool,
        #[arg(long)]
        offered: bool,
        #[arg(long)]
        all: bool,
    },
    /// Confirm a part on a page of its maker or of a seller: the page
    /// is read through the search provider, and if it names the
    /// maker's number the record gets the page, the day and, where the
    /// page says, whether the part is still made. A part is a real one
    /// to order once it has a maker, the maker's number, a datasheet
    /// and this. Needs a provider's key and the backend.
    Confirm {
        id: String,
        /// The page that names it.
        #[arg(value_name = "ADDRESS")]
        page: String,
        /// The address of its datasheet, to write into the record too.
        #[arg(long, value_name = "ADDRESS")]
        datasheet: Option<String>,
    },
}

/// `name=value`, apart.
fn named(texts: &[String]) -> Result<BTreeMap<String, String>, Failure> {
    let mut params = BTreeMap::new();
    for text in texts {
        let Some((name, value)) = text.split_once('=') else {
            return Err(format!(
                "`{text}` is not a parameter and its value: write voltage=400 or package=TO-92"
            )
            .into());
        };
        if params
            .insert(name.trim().to_owned(), value.trim().to_owned())
            .is_some()
        {
            return Err(format!("{} is given twice", name.trim()).into());
        }
    }
    Ok(params)
}

/// The parts of a projects repository, read from its database.
pub(crate) fn all(projects: &Path) -> Result<Vec<Part>, Failure> {
    let Some(repository) = Repository::open(projects)? else {
        return Err(format!(
            "{0} is not a projects repository; make one with `daudio projects init {0}`",
            projects.display()
        )
        .into());
    };
    Ok(parts::all_of(&repository)?)
}

/// What a run of a project's circuit models and nobody states.
pub(crate) async fn missing(
    projects: &Path,
    chosen: Option<&daudio_core::ProjectPath>,
) -> Result<(daudio_core::ProjectPath, daudio_core::missing::Missing), Failure> {
    let (store, project, circuit) = crate::circuit::on_disk(projects, chosen).await?;
    let catalogue = parts::all_of(store.repository())?;
    Ok((project, daudio_core::missing::missing(&circuit, &catalogue)))
}

pub(crate) fn searched(projects: &Path, query: &Query) -> Result<Vec<Part>, Failure> {
    Ok(parts::search(&all(projects)?, query)?)
}

pub(crate) fn list_text(found: &[Part]) -> String {
    if found.is_empty() {
        return "no part in the catalogue is that\n".to_owned();
    }
    let mut text = String::new();
    for part in found {
        writeln!(text, "{}", part.line()).ok();
    }
    text
}

pub(crate) fn shown(projects: &Path, id: &str) -> Result<Part, Failure> {
    let all = all(projects)?;
    Ok(parts::find(&all, id)?.clone())
}

const NEEDS_BACKEND: &str = "the backend is not running, and it is the one that writes the \
    parts catalogue; start it with `daudio up` or `daudio serve`";

pub(crate) async fn add(projects: &Path, part: &Part) -> Result<Part, Failure> {
    match backend(projects).await? {
        Backend::Running(info) => {
            let answer = client::post(&info, "/api/parts/add", &serde_json::to_value(part)?)
                .await
                .map_err(without_status)?;
            Ok(serde_json::from_value(answer["part"].clone())?)
        }
        Backend::None(_) => Err(NEEDS_BACKEND.into()),
    }
}

/// Where the catalogue's records say otherwise than the seed, in
/// lines; nothing where they do not.
fn differs_said(projects: &Path) -> Result<String, Failure> {
    let differs = daudio_core::parts::seed_differs(&all(projects)?);
    if differs.is_empty() {
        return Ok(String::new());
    }
    let mut text = format!(
        "{} of the catalogue {} otherwise than the seed of this build:\n",
        if differs.len() == 1 {
            "1 record".to_owned()
        } else {
            format!("{} records", differs.len())
        },
        if differs.len() == 1 { "says" } else { "say" },
    );
    for one in &differs {
        text.push_str(&format!("  {}\n", one.id));
        for figure in &one.figures {
            text.push_str(&format!("    {}\n", figure.said()));
        }
    }
    text.push_str(
        "none of these is changed by `--add`, and none without being asked for: `daudio parts \
         seed --take ID` gives one part the seed's for all that is listed under it, and with \
         `--figure NAME` (more than once) only for those. A value that is said to be set here \
         is its owner's: take the seed's only where the seed's is the better sourced\n",
    );
    Ok(text)
}

/// Gives one part the seed's values where its record says otherwise,
/// all of them or those named; with what to print.
pub(crate) async fn seed_taken(
    projects: &Path,
    id: &str,
    figures: &[String],
) -> Result<(Value, String), Failure> {
    let Backend::Running(info) = backend(projects).await? else {
        return Err(NEEDS_BACKEND.into());
    };
    let answer = client::post(
        &info,
        "/api/parts/seed",
        &json!({ "take": id, "figures": figures }),
    )
    .await
    .map_err(without_status)?;
    let taken: Vec<daudio_core::parts::Differing> =
        serde_json::from_value(answer["taken"].clone())?;
    let mut text = format!(
        "{} now has the seed's for:\n",
        answer["part"]["id"].as_str().unwrap_or(id)
    );
    for one in &taken {
        text.push_str(&match (one.name.as_str(), one.have.is_empty()) {
            ("notes", _) => "  notes\n".to_owned(),
            (name, true) => format!("  {name}: {}, where it had none\n", one.seed),
            (name, false) => format!("  {name}: {}, where it had {}\n", one.seed, one.have),
        });
    }
    Ok((answer, text))
}

/// What the seed has that the catalogue has not, and with `add` given
/// to it; with what to print.
pub(crate) async fn seeded(
    projects: &Path,
    add: bool,
) -> Result<(Vec<daudio_core::parts::Gain>, String), Failure> {
    let gained: Vec<daudio_core::parts::Gain> = if add {
        match backend(projects).await? {
            Backend::Running(info) => {
                let answer = client::post(&info, "/api/parts/seed", &json!({}))
                    .await
                    .map_err(without_status)?;
                serde_json::from_value(answer["gained"].clone())?
            }
            Backend::None(_) => return Err(NEEDS_BACKEND.into()),
        }
    } else {
        daudio_core::parts::seed_gain(&all(projects)?)
    };
    let mut text = String::new();
    if gained.is_empty() {
        text.push_str("the catalogue has everything the seed of this build has\n");
        text.push_str(&differs_said(projects)?);
        return Ok((gained, text));
    }
    let records = gained.iter().filter(|one| one.record.is_some()).count();
    let more = gained.len() - records;
    text.push_str(&format!(
        "{} {} and {} with parameters it lacked{}\n",
        if add { "added" } else { "the seed has" },
        if records == 1 {
            "1 record".to_owned()
        } else {
            format!("{records} records")
        },
        if more == 1 {
            "1 record".to_owned()
        } else {
            format!("{more} records")
        },
        if add {
            ""
        } else {
            " that the catalogue has not"
        },
    ));
    for one in &gained {
        text.push_str(&format!("  {}\n", one.said()));
    }
    if !add {
        text.push_str(
            "nothing was changed; `daudio parts seed --add` gives them to the catalogue, and \
             changes no value that is there\n",
        );
    }
    text.push_str(&differs_said(projects)?);
    Ok((gained, text))
}

/// The part after the change, and whether anything was different.
pub(crate) async fn edit(
    projects: &Path,
    id: &str,
    change: &Change,
) -> Result<(Part, bool), Failure> {
    match backend(projects).await? {
        Backend::Running(info) => {
            let answer = client::post(
                &info,
                "/api/parts/edit",
                &json!({ "id": id, "change": change }),
            )
            .await
            .map_err(without_status)?;
            Ok((
                serde_json::from_value(answer["part"].clone())?,
                answer["changed"] == true,
            ))
        }
        Backend::None(_) => Err(NEEDS_BACKEND.into()),
    }
}

/// What `daudio parts live` and its tool are asked.
#[derive(Debug, Default)]
pub(crate) struct Living {
    pub id: Option<String>,
    pub take: Option<String>,
    pub given: Option<String>,
    pub forget: bool,
    pub stated: bool,
    pub offered: bool,
    pub all: bool,
}

/// The figures that come with the app, in words.
fn offered_text() -> String {
    let (origins, records, left) = daudio_core::reduced::offered();
    let mut text = String::new();
    for origin in &origins {
        text.push_str(&format!(
            "{} ({}): {}, {}; commit {}, read {}\n  {}\n",
            origin.id,
            origin.name,
            origin.address,
            origin.license,
            origin.commit,
            origin.read,
            origin.taken
        ));
        for offer in records.iter().filter(|offer| offer.from == origin.id) {
            text.push_str(&format!(
                "  {} ({}): {}\n",
                offer.part,
                offer.kind,
                offer.record(origin, "").figures()
            ));
        }
    }
    text.push_str("left where they are:\n");
    for one in &left {
        text.push_str(&format!("  {one}\n"));
    }
    text.push_str(
        "none is in use until it is taken for a part of the catalogue: `daudio parts live ID \
         --take SOURCE`\n",
    );
    text
}

/// A part's live figures got, taken, given or forgotten; the answer as
/// data and as words.
pub(crate) async fn live(projects: &Path, asked: &Living) -> Result<(Value, String), Failure> {
    if asked.offered {
        let (origins, records, left) = daudio_core::reduced::offered();
        return Ok((
            json!({ "origins": origins, "records": records, "left": left }),
            offered_text(),
        ));
    }
    let Backend::Running(info) = backend(projects).await? else {
        return Err(NEEDS_BACKEND.into());
    };
    let ask = |id: &str, mut body: Value| {
        body["id"] = json!(id);
        let info = info.clone();
        async move {
            client::post(&info, "/api/parts/live", &body)
                .await
                .map_err(without_status)
        }
    };
    let said = |answer: &Value| -> String {
        let mut text = String::new();
        for line in answer["checks"].as_array().into_iter().flatten() {
            text.push_str(&format!("{}\n", line.as_str().unwrap_or_default()));
        }
        for line in answer["said"].as_array().into_iter().flatten() {
            text.push_str(&format!("{}\n", line.as_str().unwrap_or_default()));
        }
        if answer["changed"] == false {
            text.push_str("nothing was different\n");
        }
        text
    };
    if asked.all {
        let (mut done, mut text) = (Vec::new(), String::new());
        for part in all(projects)? {
            if part.live.is_some()
                || part.model.is_empty()
                || daudio_core::reduced::device_of(&part.kind)
                    .is_none_or(|device| device == "opamp")
            {
                continue;
            }
            match ask(&part.id, json!({ "op": "model" })).await {
                Ok(answer) => {
                    text.push_str(&said(&answer));
                    done.push(answer);
                }
                Err(why) => {
                    text.push_str(&format!("{}: {why}\n", part.id));
                    done.push(json!({ "id": part.id, "refused": why.to_string() }));
                }
            }
        }
        if done.is_empty() {
            text.push_str("every part that has a model the live engine plays has its figures\n");
        }
        return Ok((json!({ "parts": done }), text));
    }
    let Some(id) = asked.id.as_deref() else {
        return Err("say which part: `daudio parts live ID`, or `--offered`, or `--all`".into());
    };
    let body = match (&asked.take, &asked.given, asked.forget, asked.stated) {
        (None, None, false, true) => json!({ "op": "stated" }),
        (Some(from), None, false, false) => json!({ "op": "take", "from": from }),
        (None, Some(given), false, false) => {
            let record: Value = serde_json::from_str(given)
                .map_err(|error| format!("the figures given are not JSON: {error}"))?;
            let mut record = record;
            // What the backend fills in itself.
            for (name, usual) in [("day", "2000-01-01"), ("license", ""), ("source", "")] {
                if record.get(name).is_none() {
                    record[name] = json!(usual);
                }
            }
            json!({ "op": "given", "record": record })
        }
        (None, None, true, false) => json!({ "op": "forget" }),
        (None, None, false, false) => json!({ "op": "model" }),
        _ => {
            return Err("one of `--take`, `--given`, `--stated` and `--forget` at a time".into());
        }
    };
    let answer = ask(id, body).await?;
    let text = said(&answer);
    Ok((answer, text))
}

pub(crate) async fn remove(projects: &Path, id: &str) -> Result<Part, Failure> {
    match backend(projects).await? {
        Backend::Running(info) => {
            let answer = client::post(&info, "/api/parts/remove", &json!({ "id": id }))
                .await
                .map_err(without_status)?;
            Ok(serde_json::from_value(answer["removed"].clone())?)
        }
        Backend::None(_) => Err(NEEDS_BACKEND.into()),
    }
}

/// What `add` says.
pub(crate) fn added_text(part: &Part) -> String {
    format!("added {}\n", part.text())
}

/// What `edit` says.
pub(crate) fn edited_text(part: &Part, changed: bool) -> String {
    if changed {
        format!("changed {}", part.text())
    } else {
        format!("{} is as it was: nothing of that is different\n", part.id)
    }
}

/// What `remove` says.
pub(crate) fn removed_text(part: &Part) -> String {
    format!(
        "removed {}; its record is in the trash (.trash/parts)\n",
        part.id
    )
}

/// A record read from a file.
pub(crate) fn record(file: &Path) -> Result<Part, Failure> {
    let text = std::fs::read_to_string(file)
        .map_err(|error| format!("{} cannot be read: {error}", file.display()))?;
    serde_json::from_str(&text)
        .map_err(|error| format!("{} is not a part's record: {error}", file.display()).into())
}

pub async fn run(
    command: PartsCommand,
    projects: std::io::Result<PathBuf>,
    as_json: bool,
) -> Result<ExitCode, Failure> {
    let projects = projects?;
    match command {
        PartsCommand::Search {
            text,
            kind,
            conditions,
            value,
            model,
        } => {
            let query = Query {
                text: (!text.is_empty()).then(|| text.join(" ")),
                kind,
                conditions: conditions
                    .iter()
                    .map(|text| Condition::parse(text))
                    .collect::<Result<_, _>>()?,
                value,
                model,
            };
            let found = searched(&projects, &query)?;
            if as_json {
                println!("{:#}", json!({ "parts": found }));
            } else {
                print!("{}", list_text(&found));
            }
        }
        PartsCommand::Show { id } => {
            let part = shown(&projects, &id)?;
            if as_json {
                println!("{:#}", json!(part));
            } else {
                print!("{}", part.text());
            }
        }
        PartsCommand::Add {
            id,
            kind,
            said,
            from,
        } => {
            let part = match from {
                Some(file) => {
                    let had = record(&file)?;
                    // What is said beside the file is said over it.
                    let set = named(&said.params)?;
                    let over = Change {
                        from: said.whose(set.keys().cloned()),
                        manufacturer: said.manufacturer,
                        number: said.number,
                        datasheet: said.datasheet,
                        model: said.model,
                        notes: said.notes,
                        source: said.source,
                        set,
                        alternates: said.alternates,
                        ..Change::default()
                    };
                    had.changed(&over)
                }
                None => Part {
                    from: said.whose(named(&said.params)?.into_keys()),
                    id: id.unwrap_or_default(),
                    kind: kind.unwrap_or_default(),
                    manufacturer: said.manufacturer.unwrap_or_default(),
                    number: said.number.unwrap_or_default(),
                    params: named(&said.params)?,
                    datasheet: said.datasheet.unwrap_or_default(),
                    model: said.model.unwrap_or_default(),
                    notes: said.notes.unwrap_or_default(),
                    alternates: said.alternates,
                    source: said.source.unwrap_or_default(),
                    added: String::new(),
                    live: None,
                },
            };
            let added = add(&projects, &part).await?;
            if as_json {
                println!("{:#}", json!(added));
            } else {
                print!("{}", added_text(&added));
            }
        }
        PartsCommand::Edit {
            id,
            kind,
            said,
            unset,
            no_alternates,
            whose_of,
            no_whose,
        } => {
            let set = named(&said.params)?;
            let change = Change {
                from: said.whose(set.keys().cloned().chain(whose_of)),
                no_from: no_whose,
                kind,
                manufacturer: said.manufacturer,
                number: said.number,
                datasheet: said.datasheet,
                model: said.model,
                notes: said.notes,
                source: said.source,
                set,
                unset,
                alternates: said.alternates,
                no_alternates,
            };
            if change.is_empty() {
                return Err("nothing to change was given; see `daudio parts edit --help`".into());
            }
            let (part, changed) = edit(&projects, &id, &change).await?;
            if as_json {
                println!("{:#}", json!({ "part": part, "changed": changed }));
            } else {
                print!("{}", edited_text(&part, changed));
            }
        }
        PartsCommand::Missing { project } => {
            let (project, found) = missing(&projects, project.as_ref()).await?;
            if as_json {
                println!("{:#}", json!({ "project": project, "missing": found }));
            } else {
                print!("{}", found.text(&project.to_string()));
            }
        }
        PartsCommand::Seed {
            add: _,
            take: Some(id),
            figures,
        } => {
            let (answer, text) = seed_taken(&projects, &id, &figures).await?;
            if as_json {
                println!("{answer:#}");
            } else {
                print!("{text}");
            }
        }
        PartsCommand::Seed {
            add,
            take: None,
            figures: _,
        } => {
            let (gained, text) = seeded(&projects, add).await?;
            if as_json {
                let differs = daudio_core::parts::seed_differs(&all(&projects)?);
                println!(
                    "{:#}",
                    json!({ "gained": gained, "added": add, "differs": differs })
                );
            } else {
                print!("{text}");
            }
        }
        PartsCommand::Live {
            id,
            take,
            given,
            forget,
            stated,
            offered,
            all,
        } => {
            let (data, text) = live(
                &projects,
                &Living {
                    id,
                    take,
                    given,
                    forget,
                    stated,
                    offered,
                    all,
                },
            )
            .await?;
            if as_json {
                println!("{data:#}");
            } else {
                print!("{text}");
            }
        }
        PartsCommand::Confirm {
            id,
            page,
            datasheet,
        } => {
            let (part, said) = crate::buying::confirm(&projects, &id, &page, datasheet).await?;
            if as_json {
                println!("{:#}", json!({ "part": part, "said": said }));
            } else {
                println!("{said}");
            }
        }
        PartsCommand::Remove { id } => {
            let removed = remove(&projects, &id).await?;
            if as_json {
                println!("{:#}", json!(removed));
            } else {
                print!("{}", removed_text(&removed));
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}
