//! `daudio enclosure art generate`: pictures for a box from an image
//! model, kept as candidates. The request is made here, by this
//! process, and only when somebody asks for a picture; what would be
//! sent where is worked out first, with nothing sent, and said.

use std::path::{Path, PathBuf};

use base64::Engine as _;
use daudio_core::ProjectPath;
use daudio_core::enclosure::EnclosureOp;
use daudio_core::enclosure::ask::{Asked, Target};
use daudio_core::enclosure::candidate::MOST;
use daudio_core::imagegen::{
    BFL_REGIONS, MODELS, MOST_AT_ONCE, Model, PPI, Provider, Reference, Sized, bfl_base, model,
    prompt_problem, sized, told,
};
use daudio_server::enclosure;
use daudio_server::imagegen::{ImageError, Keys, OPENAI, SET_UP, Wanted, base, make};

use crate::settings::Images;

type Failure = Box<dyn std::error::Error>;

/// What generating is, for the command's help and the tool's.
pub(crate) const ABOUT: &str = "Asks an image model for pictures for a panel of the box, or \
    with a wrap for the whole box unfolded about its top, and keeps what comes back as \
    candidates: on no panel until one is chosen. Two providers can be asked, each only where \
    its key is in the environment: OpenAI (OPENAI_API_KEY) and Black Forest Labs' FLUX \
    (BFL_API_KEY); `both` asks each, to compare. The words are the kept brief's, or the \
    prompt's; round them the request says what the box is: the face and its size, the box's \
    colour and how it is made, and each thing that comes through the face with how wide it \
    stands and where. The picture is asked for at the face's proportions and at 300 pixels to \
    an inch of it, or as many as the model makes. What goes to the provider is the prompt, the \
    model's name, the size and a reference picture if one is named; the provider charges the \
    key's account for each picture.";

/// Who is asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum By {
    One(Provider),
    /// Each provider, to compare: one without a key is said to be
    /// absent and not asked.
    Both,
}

impl By {
    pub(crate) fn named(name: &str) -> Result<Self, String> {
        match name {
            "both" => Ok(Self::Both),
            name => Provider::named(name)
                .map(Self::One)
                .ok_or_else(|| "it is openai, bfl or both".to_owned()),
        }
    }
}

/// What is asked for.
#[derive(Debug, Clone)]
pub(crate) struct Request {
    /// What it is for. With none, what the candidate it is to be like
    /// is for.
    pub target: Option<Target>,
    /// The words, in place of the kept brief's.
    pub prompt: Option<String>,
    /// Send the words as they are, with nothing of the box round them.
    pub exact: bool,
    pub by: Option<By>,
    /// How many of each provider.
    pub count: u32,
    /// Pixels to an inch; the print's 300 unless said.
    pub ppi: Option<f64>,
    /// A picture to go beside the prompt, which what is made is to be
    /// close to.
    pub like: Option<Like>,
}

/// What a drawing is said to be from when a tool was given its shapes
/// in the call and read no file for it.
pub(crate) const DRAWN_HERE: &str = "drawn here";

/// The picture a new one is to be like.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Like {
    /// A file. One the user named on the command line can be anywhere;
    /// one a tool names has to be in the projects repository, so that a
    /// harness cannot be led to send any file of the user's away.
    File { file: PathBuf, from_tool: bool },
    /// A candidate, by its name: more like that one.
    Candidate(String),
    /// The panel's artwork as it is. A tool sends it only where nothing
    /// of it was brought in from a file: a picture or a drawing that a
    /// tool laid on the panel from anywhere on the computer would
    /// otherwise go to a provider by this way round.
    Artwork { from_tool: bool },
}

/// One provider's part of a request, ready to send.
#[derive(Debug, Clone)]
pub(crate) struct Part {
    pub model: &'static Model,
    pub base: String,
    pub sized: Sized,
}

/// A request worked out, with nothing sent yet.
#[derive(Debug, Clone)]
pub(crate) struct Planned {
    pub project: ProjectPath,
    pub asked: Asked,
    pub count: u32,
    pub parts: Vec<Part>,
    /// A provider that was to be asked with the others and has no key.
    pub absent: Vec<String>,
    /// The picture that goes with the prompt: what it is called, and
    /// its pixels as they are sent, a PNG written here.
    pub reference: Option<(String, Reference)>,
    /// The same pixels, to hold what comes back against.
    pub reference_png: Option<Vec<u8>>,
}

/// The picture a request names, read and written again as pixels only.
struct Named {
    /// What it is called.
    name: String,
    /// What it is said to be to the model.
    what: &'static str,
    /// What it is for, if the request does not say.
    target: Option<Target>,
    png: Vec<u8>,
}

fn reference_of(
    projects: &Path,
    found: &daudio_core::enclosure::Enclosure,
    like: &Like,
    target: Option<&Target>,
) -> Result<Named, Failure> {
    match like {
        Like::File { file, from_tool } => {
            let shown = file.display();
            let real = std::fs::canonicalize(file)
                .map_err(|error| format!("{shown} cannot be read: {error}"))?;
            if *from_tool {
                // Where the file really is, with every link followed.
                let root = std::fs::canonicalize(projects)
                    .map_err(|error| format!("{}: {error}", projects.display()))?;
                if !real.starts_with(&root) {
                    return Err(format!(
                        "{shown} is not in the projects repository, and a tool sends only a \
                         picture that is: nothing was sent. A picture elsewhere is named by \
                         the user themselves, on the command line: `daudio enclosure art \
                         generate PANEL --like FILE`"
                    )
                    .into());
                }
            }
            if !real.is_file() {
                return Err(format!("{shown} is not a file").into());
            }
            let size = std::fs::metadata(&real)
                .map_err(|error| format!("{shown} cannot be read: {error}"))?
                .len();
            if size > enclosure::LARGEST as u64 {
                return Err(format!("{shown} is over 20 MB: too much to send").into());
            }
            let bytes =
                std::fs::read(&real).map_err(|error| format!("{shown} cannot be read: {error}"))?;
            let (png, _) = enclosure::reference_png(&bytes)
                .map_err(|problem| format!("{shown}: {problem}; nothing was sent"))?;
            let name: String = file
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default()
                .chars()
                .filter(|c| !c.is_control())
                .take(120)
                .collect();
            Ok(Named {
                name,
                what: "a picture the person asking chose",
                target: None,
                png,
            })
        }
        Like::Candidate(id) => {
            let candidate = found.candidate(id)?;
            let [side] = candidate.sides.as_slice() else {
                return Err(format!(
                    "the candidate {id} is one picture cut over several panels, and only its \
                     sides are kept: a picture like it cannot be asked for. A candidate made \
                     for one panel can be the one to be like"
                )
                .into());
            };
            let bytes = found.images.get(&side.file).ok_or_else(|| {
                format!("the picture of the candidate {id} is not among the project's")
            })?;
            let (png, _) = enclosure::reference_png(bytes)?;
            Ok(Named {
                name: format!("the candidate {id}"),
                what: "an earlier picture made for this same face",
                target: Some(Target::Panel(side.panel.clone())),
                png,
            })
        }
        Like::Artwork { from_tool } => {
            let Some(Target::Panel(panel)) = target else {
                return Err(
                    "the artwork as it is can be the picture to be like for one panel: say \
                     which"
                        .into(),
                );
            };
            if *from_tool {
                use daudio_core::enclosure::art::Drawn;
                // What a model made here came from no file of the user's.
                let made_here = |file: &str| {
                    found
                        .candidates
                        .iter()
                        .flat_map(|one| &one.sides)
                        .any(|side| side.file == file)
                };
                let brought = found
                    .artwork
                    .marks
                    .iter()
                    .filter(|mark| &mark.panel == panel)
                    .find(|mark| match &mark.mark {
                        Drawn::Image { file, .. } => !made_here(file),
                        Drawn::Graphic { source, .. } | Drawn::Painting { source, .. } => {
                            source != DRAWN_HERE
                        }
                        _ => false,
                    });
                if let Some(mark) = brought {
                    return Err(format!(
                        "the {panel}'s artwork holds `{}`, which was brought in from a file, \
                         and a tool does not send that on to a provider: nothing was sent. \
                         The user asks for it themselves, on the command line: `daudio \
                         enclosure art generate {panel} --like-artwork`",
                        mark.id
                    )
                    .into());
                }
            }
            Ok(Named {
                name: format!("the {panel}'s artwork as it is"),
                what: "the artwork this face has now",
                target: None,
                png: enclosure::artwork_png(found, panel)?,
            })
        }
    }
}

/// The provider's model as the settings name it.
fn model_of(provider: Provider, settings: &Images) -> Result<&'static Model, String> {
    let named = match provider {
        Provider::OpenAi => settings.openai_model.as_deref(),
        Provider::Bfl => settings.bfl_model.as_deref(),
    };
    model(provider, named).map_err(|problem| format!("in the settings' [images]: {problem}"))
}

/// The settings' provider, if they name one.
fn usual_by(settings: &Images) -> Result<Option<By>, String> {
    settings
        .provider
        .as_deref()
        .map(|name| {
            By::named(name)
                .map_err(|problem| format!("in the settings' [images], `provider`: {problem}"))
        })
        .transpose()
}

/// Works a request out: the prompt, who is asked with which model, and
/// at what size. Nothing is sent, and a provider with no key is said
/// here to be absent.
pub(crate) async fn planned(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    request: &Request,
) -> Result<Planned, Failure> {
    let settings = crate::settings::load()?.images;
    let keys = Keys::from_env();
    // Who can be asked is settled before anything else: with no key,
    // that is the answer whatever else was said.
    let by = match request.by {
        Some(by) => Some(by),
        None => usual_by(&settings)?,
    };
    let available = keys.available();
    let (providers, absent) = match by {
        _ if available.is_empty() => return Err(ImageError::NoKey(SET_UP.to_owned()).into()),
        None => (vec![available[0]], Vec::new()),
        Some(By::One(provider)) => match keys.absent(provider) {
            Some(absent) => return Err(absent.into()),
            None => (vec![provider], Vec::new()),
        },
        Some(By::Both) => (
            available.clone(),
            Provider::ALL
                .into_iter()
                .filter_map(|provider| keys.absent(provider))
                .map(|absent| absent.to_string())
                .collect(),
        ),
    };
    if !(1..=MOST_AT_ONCE).contains(&request.count) {
        return Err(format!(
            "from 1 to {MOST_AT_ONCE} pictures are asked of a provider at once, a limit of ours"
        )
        .into());
    }
    let ppi = request
        .ppi
        .unwrap_or(daudio_core::enclosure::art::PRINT_PPI);
    if !(PPI[0]..=PPI[1]).contains(&ppi) {
        return Err(format!(
            "a picture is asked for at {} to {} pixels to an inch",
            PPI[0], PPI[1]
        )
        .into());
    }
    let (project, found, _, _) = crate::enclosure::shown(projects, chosen, &[]).await?;
    let like = request
        .like
        .as_ref()
        .map(|like| reference_of(projects, &found, like, request.target.as_ref()))
        .transpose()?;
    let target = match (&request.target, &like) {
        (Some(target), _) => target.clone(),
        (
            None,
            Some(Named {
                target: Some(target),
                ..
            }),
        ) => target.clone(),
        (None, _) => return Err("say the panel the picture is for, or the panels it wraps".into()),
    };
    let brief = found.brief_words();
    let words = match (&like, &request.prompt) {
        // Close to the picture that goes with it: the words say what to
        // keep of it, and what was said may differ.
        (Some(Named { what, .. }), prompt) if !request.exact => {
            daudio_core::enclosure::ask::like_words(what, prompt.as_deref(), brief.as_deref())
        }
        (_, Some(prompt)) => prompt.trim().to_owned(),
        (_, None) => brief.unwrap_or_default(),
    };
    let mut asked = found.asked(&target, &words)?;
    if request.exact {
        if request.prompt.is_none() {
            return Err("--exact sends the prompt as it is: give one with --prompt".into());
        }
        asked.prompt = words;
    }
    if let Some(problem) = prompt_problem(&asked.prompt) {
        return Err(problem.into());
    }
    let room = MOST.saturating_sub(found.candidates.len());
    let wanted = providers.len() * request.count as usize;
    if wanted > room {
        return Err(format!(
            "`{project}` keeps {} candidates and at most {MOST}, a limit of ours: there is \
             room for {room} more and {wanted} are asked for. Discard some first (`daudio \
             enclosure art discard`). Nothing was sent",
            found.candidates.len()
        )
        .into());
    }
    let (reference, reference_png) = match like {
        None => (None, None),
        Some(Named { name, png, .. }) => (
            Some((
                name,
                Reference {
                    kind: "png",
                    base64: base64::engine::general_purpose::STANDARD.encode(&png),
                },
            )),
            Some(png),
        ),
    };
    let mut parts = Vec::new();
    for provider in providers {
        let model = model_of(provider, &settings)?;
        let usual = match provider {
            Provider::OpenAi => OPENAI,
            Provider::Bfl => bfl_base(settings.bfl_region.as_deref(), model)
                .map_err(|problem| format!("in the settings' [images]: {problem}"))?,
        };
        parts.push(Part {
            model,
            base: base(provider, usual)?,
            sized: sized(model, asked.size, ppi, reference.is_some()),
        });
    }
    Ok(Planned {
        project,
        asked,
        count: request.count,
        parts,
        absent,
        reference,
        reference_png,
    })
}

/// What a request would send, and where: said before it is sent, and
/// in place of sending it when only that is asked.
pub(crate) fn planned_text(planned: &Planned) -> String {
    let mut text = String::new();
    for part in &planned.parts {
        text.push_str(&format!(
            "{}: {} of {} by {} pixels, {:.0} to an inch on {}\n",
            part.model.name,
            match planned.count {
                1 => "1 picture".to_owned(),
                count => format!("{count} pictures"),
            },
            part.sized.pixels[0],
            part.sized.pixels[1],
            part.sized.ppi,
            match planned.asked.panels.as_slice() {
                [one] => format!("the {one}"),
                _ => "the box unfolded".to_owned(),
            }
        ));
        for note in &part.sized.notes {
            text.push_str(&format!("  {note}\n"));
        }
        if let Some((name, _)) = &planned.reference {
            text.push_str(&format!(
                "  {name} goes with the prompt as the picture to be like, its pixels written \
                 again as a PNG and nothing else of its file: {}\n",
                match part.model.provider {
                    Provider::OpenAi =>
                        "by OpenAI's image edits (`/v1/images/edits`, in `images`)".to_owned(),
                    Provider::Bfl => format!(
                        "in `images` of the same request to Black Forest Labs (`/v1/{}`), \
                         which then edits from it",
                        part.model.name
                    ),
                }
            ));
        }
        text.push_str(&format!(
            "  {}\n",
            told(
                part.model.provider,
                part.model,
                &part.base,
                planned.reference.as_ref().map(|(name, _)| name.as_str())
            )
        ));
    }
    for absent in &planned.absent {
        text.push_str(&format!("{absent}\n"));
    }
    text.push_str("the prompt:\n----\n");
    text.push_str(&planned.asked.prompt);
    text.push_str("\n----\n");
    text
}

/// What came of a request.
#[derive(Debug, Clone, Default)]
pub(crate) struct Generated {
    /// The candidates kept, by their names.
    pub kept: Vec<String>,
    /// What each change said, and what there is to say besides: a
    /// provider that failed while another answered.
    pub said: Vec<String>,
    pub notes: Vec<String>,
}

/// Sends a request that was worked out, and keeps each picture that
/// comes back as a candidate. A provider's failure is its own words;
/// where every provider failed nothing of the project is changed.
pub(crate) async fn generated(projects: &Path, planned: &Planned) -> Result<Generated, Failure> {
    let keys = Keys::from_env();
    let reference = planned.reference.as_ref();
    let ask = |part: &'_ Part| {
        let wanted = Wanted {
            model: part.model,
            base: part.base.clone(),
            prompt: &planned.asked.prompt,
            pixels: part.sized.pixels,
            count: planned.count,
            reference: reference.map(|(_, reference)| reference),
        };
        let keys = &keys;
        async move { make(keys, &wanted).await }
    };
    // Both providers at once, where both are asked.
    let answers = match planned.parts.as_slice() {
        [one, two] => {
            let (first, second) = tokio::join!(ask(one), ask(two));
            vec![first, second]
        }
        parts => {
            let mut answers = Vec::new();
            for part in parts {
                answers.push(ask(part).await);
            }
            answers
        }
    };
    let mut out = Generated {
        notes: planned.absent.clone(),
        ..Generated::default()
    };
    let mut failures = Vec::new();
    let mut made = Vec::new();
    for (part, answer) in planned.parts.iter().zip(answers) {
        match answer {
            Ok(answer) => {
                out.notes.extend(answer.notes);
                made.extend(answer.pictures.into_iter().map(|bytes| (part, bytes)));
            }
            Err(error) => failures.push(error),
        }
    }
    if made.is_empty() {
        // Nobody made a picture: the first failure is the error, and
        // the project is as it was.
        return Err(match failures.len() {
            0 => "no picture came back".into(),
            _ => failures.remove(0).into(),
        });
    }
    out.notes
        .extend(failures.iter().map(|error| format!("{error}")));
    let (store, project, circuit) =
        crate::circuit::on_disk(projects, Some(&planned.project)).await?;
    let catalogue = daudio_server::parts::all_of(store.repository())?;
    let directory = store.directory(&project);
    let moment = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
    for (part, bytes) in made {
        let provider = part.model.provider;
        let kept = (|| -> Result<Vec<String>, Failure> {
            let found = enclosure::kept(&directory)?;
            let sides = enclosure::candidate_sides(
                &directory,
                &found,
                &planned.asked.panels,
                &bytes,
                &format!("made by {}", provider.name()),
            )?;
            Ok(enclosure::edit(
                &directory,
                &circuit,
                &catalogue,
                &[EnclosureOp::ArtCandidate {
                    sides,
                    by: provider.name().to_owned(),
                    model: part.model.name.to_owned(),
                    prompt: planned.asked.prompt.clone(),
                    made: moment.clone(),
                    like: planned.reference.as_ref().map(|(name, _)| name.clone()),
                }],
            )?)
        })();
        match kept {
            Ok(said) => {
                let found = enclosure::kept(&directory)?;
                let id = found.candidates.last().map(|last| last.id.clone());
                // How close it came to what it was to be like.
                if let (Some(id), Some((name, _)), Some(png)) =
                    (&id, &planned.reference, &planned.reference_png)
                    && let Ok(close) = enclosure::close(&bytes, png)
                {
                    out.notes
                        .push(format!("{id} against {name}: {}", close.said()));
                }
                out.kept.extend(id);
                out.said.extend(said);
            }
            // A picture that came and cannot be kept was paid for: it
            // is said, and the others are still kept.
            Err(error) => out.notes.push(format!(
                "a picture {} made could not be kept: {error}",
                provider.said()
            )),
        }
    }
    if out.kept.is_empty() {
        return Err(out.notes.join("; ").into());
    }
    Ok(out)
}

/// The providers and their models, with which can be asked now: for
/// `daudio enclosure art models` and the doctor.
pub(crate) fn models_text() -> Result<String, Failure> {
    let settings = crate::settings::load()?.images;
    let keys = Keys::from_env();
    let mut text = String::new();
    for provider in Provider::ALL {
        let usual = model_of(provider, &settings)?;
        text.push_str(&format!(
            "{} ({}): {}\n",
            provider.name(),
            provider.said(),
            if keys.absent(provider).is_none() {
                format!("its key is in {}", provider.variable())
            } else {
                format!("no key in {}: it is not asked", provider.variable())
            }
        ));
        for model in MODELS.iter().filter(|model| model.provider == provider) {
            let limits = model.limits;
            text.push_str(&format!(
                "  {}{}: {}; {} to {} pixels in all, a side of {} to {}{}, at most {} to 1\n",
                model.name,
                if model.name == usual.name {
                    " (the one asked)"
                } else {
                    ""
                },
                model.about,
                limits.least,
                limits.most,
                limits.side[0],
                limits.side[1],
                if limits.step > 1 {
                    format!(" in multiples of {}", limits.step)
                } else {
                    String::new()
                },
                limits.widest
            ));
        }
    }
    text.push_str(&format!(
        "who is asked while --by says nothing: {}\n",
        match usual_by(&settings)? {
            Some(By::Both) => "both, as the settings say".to_owned(),
            Some(By::One(provider)) => format!("{}, as the settings say", provider.name()),
            None => match keys.available().first() {
                Some(first) => format!("{}, the first that has a key", first.name()),
                None => "nobody: no provider has a key".to_owned(),
            },
        }
    ));
    text.push_str(&format!(
        "Black Forest Labs is asked at: {} ({})\n",
        settings.bfl_region.as_deref().unwrap_or("global"),
        BFL_REGIONS
            .iter()
            .map(|(name, _)| *name)
            .collect::<Vec<_>>()
            .join(", ")
    ));
    text.push_str(
        "the models and the region are the settings' ([images] in settings.toml); the sizes \
         are each provider's documentation's\n",
    );
    Ok(text)
}

/// The providers that can be asked, for the doctor and the tools: by
/// whether a key is there, never by what it is.
pub(crate) fn available() -> Vec<Provider> {
    Keys::from_env().available()
}
