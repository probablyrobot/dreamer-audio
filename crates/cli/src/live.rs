//! `daudio live`: play a signal through the circuit's live model as it
//! goes, turn its knobs while it sounds, and say how it is doing.
//!
//! The backend holds what is asked and the analysis pane (or, with
//! `--native`, a process of the backend's) plays it, so all of this
//! needs the running window. Nothing here can hear: what is said of the
//! playing is what whoever plays it says.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Subcommand;
use daudio_core::ProjectPath;
use daudio_core::analysis::{Amount, Signal};
use daudio_core::generator::PRESETS;
use daudio_core::live::{Asked, Input, LiveOp, LiveState};
use daudio_core::trial::TrialOp;
use daudio_server::client;
use serde_json::{Value, json};

use crate::circuit;
use crate::projects::{Backend, backend, url_encoded, without_status};

type Failure = Box<dyn std::error::Error>;

/// What live play is, for the command's help and the tools'.
pub(crate) const ABOUT: &str = "Live play puts a signal through the circuit's live model as it \
    sounds, round and round, so that a knob turned is heard at once: nothing is rendered. The \
    live model is compiled from the circuit's netlist and is not ngspice: so far it plays \
    circuits of resistors, capacitors, inductors, potentiometers, switches, diodes, LEDs, \
    zeners, bipolar transistors, JFETs, op-amps, valves and transformers, and refuses one \
    with a MOSFET by naming the part. Each part's values are the netlist's and its \
    model's, which are the chosen part's where one is chosen; what is taken of each part \
    and left out of each kind is listed in `daudio live status`. The model steps once, \
    twice, 4 or 8 times a sample: the more often, the less of what a clipping part makes \
    above half the rate folds back, and the longer a block takes; what is advised for the \
    circuit is used unless `--over` says another. `daudio live check` holds it to ngspice: \
    a small signal's response at five positions of each knob, and a 1 kHz sine's \
    fundamental and harmonics at three levels and with each knob at its ends; it says the \
    largest differences, and whether the circuit meets the limits. The signal is the generator's (a preset's name, or its \
    settings as JSON), a sound of the library (`sound:NAME`) or a clip of the project \
    (`clip:FILE`). A knob is turned as ever, by a trial position: `daudio live set RV1 0.7` \
    is `daudio circuit control RV1 0.7 --try`. The analysis pane makes the sound, so the \
    window must be open, and a page may not make sound until someone has clicked in it; with \
    `--native` a process of the backend's plays it through this computer's sound output \
    instead, with no browser between. `daudio live status` says how long a \
    block takes against how long it lasts, whether what is heard is in time, how many steps the solver of \
    the devices' equations takes, and how many steps it had no answer for. With `--input` \
    what goes in is this computer's sound input as it comes, a guitar in an audio interface: \
    say what voltage its full scale stands for (`--full-scale`), or 1 V is assumed and said \
    to be; `--driver` models a pickup and its cable before the circuit and `--load` what it \
    drives. The status then has the input's and the output's peak levels, a warning when the \
    input clipped, and what the browser says of its delays. `daudio live latency` measures \
    the round trip: it plays a short sweep out of the sound output and times it back in at \
    the input, so the output must reach the input, by a cable or through the air; where it \
    does not come back that is said, and no figure is given. `daudio live record` keeps what \
    goes in and what comes out, and `daudio live keep` writes them as two clips of the \
    project. What goes to a sound output always goes through a limiter that holds it 1 dB \
    under full scale: no command turns it off.";

#[derive(Subcommand)]
pub enum LiveCommand {
    /// Play a signal through the circuit's live model until stopped.
    Start {
        /// What goes in: a generator preset's name (`1 kHz at -10 dBV`),
        /// the generator's settings as JSON, `sound:NAME` or `clip:FILE`.
        /// The first preset if not given.
        signal: Option<String>,
        /// How much of it is gone round, like `2s`.
        #[arg(long, value_name = "TIME")]
        time: Option<String>,
        /// Play it through this computer's sound output by a process of
        /// the backend's, and not in the analysis pane.
        #[arg(long)]
        native: bool,
        /// How many times a sample the model steps: 1, 2, 4, 8 or 16. What
        /// is advised for the circuit if not given.
        #[arg(long, value_name = "TIMES")]
        over: Option<usize>,
        /// Play this computer's sound input through the circuit as it
        /// comes, in a signal's place.
        #[arg(long, conflicts_with_all = ["signal", "time"])]
        input: bool,
        /// The voltage a full-scale sample of the input stands for, like
        /// `1.5V`: the interface's, at its gain. 1 V is assumed without.
        #[arg(long, value_name = "VOLTS", requires = "input")]
        full_scale: Option<String>,
        /// Which channel of the input, from 1.
        #[arg(long, value_name = "N", requires = "input")]
        channel: Option<u32>,
        /// A sound input by a part of its name, for `--native`; the
        /// computer's usual one without.
        #[arg(long, value_name = "NAME", requires = "input")]
        device: Option<String>,
        /// What to model between the input and the circuit, as an
        /// analysis writes a driver:
        /// `{"kind":"pickup","resistance":"8k","inductance":"4H","capacitance":"500p"}`.
        #[arg(long, value_name = "JSON", requires = "input")]
        driver: Option<String>,
        /// What the circuit's output drives, as an analysis writes a
        /// load: `{"kind":"amp","resistance":"1M"}`.
        #[arg(long, value_name = "JSON", requires = "input")]
        load: Option<String>,
    },
    /// Stop it.
    Stop,
    /// Time the round trip of what plays with an input: a short sweep
    /// out of the sound output, and how long until it is back in. The
    /// output must reach the input, by a cable or through the air.
    Latency,
    /// Start keeping what goes in and what comes out, for two minutes
    /// at most.
    Record,
    /// Stop recording and write what was kept as two clips of the
    /// project: NAME-in.wav and NAME-out.wav.
    Keep {
        /// What the clips are called; `live-1`, `live-2`.. without.
        name: Option<String>,
    },
    /// What is asked to be played live, what plays it says of its
    /// blocks, what the model is made of and leaves out. This is what
    /// `daudio live` alone does.
    Status,
    /// Turn a knob or set a switch while it plays: a trial position.
    Set {
        /// The control: `RV1`.
        control: String,
        /// A turn from 0 to 1, or a switch's position.
        position: String,
    },
    /// The native engine itself, for the backend to start: it is told
    /// what to play on its standard input.
    #[command(hide = true)]
    Engine {
        /// `default`, `silent` or `none`; what `DAUDIO_LIVE_DEVICE`
        /// says if not given, and `default` without that.
        #[arg(long)]
        device: Option<String>,
    },
    /// Hold the live model to ngspice: a small signal at five positions
    /// of each knob, and a sine at three levels.
    Check {
        /// Samples a second: any rate from 44100 to 768000,
        /// such as 44100, 48000, 96000 or 192000.
        #[arg(long, value_name = "HZ", default_value_t = 48_000.0)]
        rate: f64,
        /// How many times a sample the model steps: 1, 2, 4, 8 or 16. What
        /// is advised for the circuit if not given.
        #[arg(long, value_name = "TIMES")]
        over: Option<usize>,
        /// Look first for cuts that let the circuit's devices be solved
        /// in smaller groups, each letting one side of a node see the
        /// other a step late, and hold the split model to ngspice: if
        /// it meets the limits the circuit is played split from then
        /// on, and said to be, and a later check is of the split model.
        #[arg(long, conflicts_with = "whole")]
        split: bool,
        /// Forget a split and hold the whole circuit's model, which is
        /// played from then on.
        #[arg(long)]
        whole: bool,
        /// The three peak voltages of the sine a circuit that clips is
        /// held with, with commas between: `5mV,50mV,500mV`. Not given,
        /// they are the largest the circuit's input says its source
        /// gives (the port's `level`), a tenth and a hundredth of it;
        /// and where it says none, a guitar's 10 mV, 100 mV and 1 V,
        /// moved tenfold at a time to where the circuit starts to bend.
        /// The answer says which, and whether stated or assumed.
        #[arg(long, value_name = "VOLTS")]
        levels: Option<String>,
        /// The sine's frequency in hertz: 1000 unless said. Its
        /// harmonics are compared up to 20 kHz.
        #[arg(long, value_name = "HZ")]
        tone: Option<f64>,
        /// How many decibels below the fundamental a harmonic is still
        /// compared: 40 unless said, which is ours.
        #[arg(long, value_name = "DB")]
        floor: Option<f64>,
        /// How long the check, and each run of ngspice in it, may take:
        /// 30min unless said, which is ours. A check runs ngspice once
        /// for each position of each knob and twice for each sine.
        #[arg(long, value_name = "TIME")]
        within: Option<String>,
    },
    /// Play the circuit with its parts' values drawn within their
    /// tolerances, and say how far its gain, its response and its
    /// clipping move. A component varies if the part chosen for it
    /// states a tolerance; the others are left and counted. Nothing is
    /// stored.
    Spread {
        /// How many draws: 8 unless said, 64 at most.
        #[arg(long, value_name = "N")]
        draws: Option<usize>,
        /// The same seed gives the same draws: 1 unless said.
        #[arg(long, value_name = "N")]
        seed: Option<u64>,
        /// Components that are matched, with commas between: they get
        /// the same share of their tolerance. May be given again for
        /// another group.
        #[arg(long, value_name = "REFS")]
        matched: Vec<String>,
        /// The peak of the 1 kHz sine clipping is measured with: 100mV
        /// unless said.
        #[arg(long, value_name = "VOLTS")]
        level: Option<String>,
        /// Run every draw in ngspice too, and say its range beside the
        /// live model's.
        #[arg(long)]
        ngspice: bool,
        /// Draw the values alone: every transistor and JFET keeps the
        /// model it names. Without it, one whose part states a range of
        /// gain, or of saturation current and cut-off voltage, is drawn
        /// within it.
        #[arg(long)]
        values_only: bool,
        /// Samples a second: any rate from 44100 to 768000;
        /// 48000 unless said.
        #[arg(long, value_name = "HZ")]
        rate: Option<f64>,
        /// How many times a sample the model steps: 1, 2, 4, 8 or 16.
        #[arg(long, value_name = "TIMES")]
        over: Option<usize>,
    },
}

/// A spread asked of the backend: its answer.
pub(crate) async fn spread(
    projects: &Path,
    project: Option<&ProjectPath>,
    mut asked: Value,
) -> Result<Value, Failure> {
    let info = window(projects).await?;
    if let Some(project) = project {
        asked["project"] = json!(project);
    }
    client::post(&info, "/api/live/spread", &asked)
        .await
        .map_err(without_status)
}

/// What a spread is asked, from what the command or the tool was given.
pub(crate) fn spread_asked(
    draws: Option<usize>,
    seed: Option<u64>,
    matched: &[String],
    level: Option<&str>,
    ngspice: bool,
    rate: Option<f64>,
    over: Option<usize>,
) -> Result<Value, Failure> {
    let level = match level {
        Some(text) => Some(
            daudio_core::circuit::parse_quantity(text, daudio_core::circuit::Unit::Volt)
                .ok_or_else(|| format!("`{text}` is not a voltage: write it like 100mV"))?,
        ),
        None => None,
    };
    let matched: Vec<Vec<String>> = matched
        .iter()
        .map(|group| {
            group
                .split(',')
                .map(|reference| reference.trim().to_owned())
                .filter(|reference| !reference.is_empty())
                .collect()
        })
        .collect();
    let mut asked = json!({ "matched": matched, "ngspice": ngspice });
    for (name, value) in [
        ("draws", draws.map(|n| json!(n))),
        ("seed", seed.map(|n| json!(n))),
        ("level", level.map(|v| json!(v))),
        ("rate", rate.map(|v| json!(v))),
        ("over", over.map(|n| json!(n))),
    ] {
        if let Some(value) = value {
            asked[name] = value;
        }
    }
    Ok(asked)
}

/// A spread in words: the sentence, the rule, and what was left.
pub(crate) fn spread_said(answer: &Value) -> String {
    let mut text = format!(
        "{}: {}\n",
        answer["project"].as_str().unwrap_or_default(),
        answer["said"].as_str().unwrap_or_default()
    );
    let line = |one: &Value| -> String {
        format!(
            "gain {:.2} dB, shape {:.2} dB, out {:.4} V, distortion {:.2} %",
            one["gain"].as_f64().unwrap_or(f64::NAN),
            one["shape"].as_f64().unwrap_or(f64::NAN),
            one["out"].as_f64().unwrap_or(f64::NAN),
            one["thd"].as_f64().unwrap_or(f64::NAN) * 100.0
        )
    };
    for (n, one) in answer["live"].as_array().into_iter().flatten().enumerate() {
        text.push_str(&format!("  draw {}: {}", n + 1, line(one)));
        if let Some(theirs) = answer["ngspice"][1].get(n) {
            text.push_str(&format!("; in ngspice {}", line(theirs)));
        }
        text.push('\n');
    }
    let varied: Vec<String> = answer["plan"]["varied"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|one| {
            format!(
                "{} {}%",
                one["ref"].as_str().unwrap_or_default(),
                one["tolerance"]
            )
        })
        .collect();
    if !varied.is_empty() {
        text.push_str(&format!("drawn: {}\n", varied.join(", ")));
    }
    for one in answer["plan"]["devices"].as_array().into_iter().flatten() {
        let range = |name: &str, unit: &str| -> Option<String> {
            let (least, most) = (one[name][0].as_f64()?, one[name][1].as_f64()?);
            Some(if unit.is_empty() {
                format!("{least:.0} to {most:.0}")
            } else {
                format!(
                    "{} to {}",
                    daudio_core::results::eng(least, unit),
                    daudio_core::results::eng(most, unit)
                )
            })
        };
        let what = match (range("gain", ""), range("idss", "A"), range("cut_off", "V")) {
            (Some(gain), _, _) => match one["gain_at"].as_f64() {
                Some(at) => format!("a gain of {gain} at {}", daudio_core::results::eng(at, "A")),
                None => format!(
                    "a gain of {gain} at {}, a current that is ours (its part states none)",
                    daudio_core::results::eng(daudio_core::parts::Ranges::GAIN_AT, "A")
                ),
            },
            (None, Some(current), Some(cut_off)) => format!(
                "a saturation current of {current} with a cut-off {cut_off} from its source"
            ),
            _ => continue,
        };
        text.push_str(&format!(
            "drawn: {} {what}, as its part {} states, in cards of its model {}\n",
            one["ref"].as_str().unwrap_or_default(),
            one["part"].as_str().unwrap_or_default(),
            one["model"].as_str().unwrap_or_default(),
        ));
    }
    for one in answer["plan"]["tapers"].as_array().into_iter().flatten() {
        text.push_str(&format!(
            "drawn: {}'s taper, from {:.0} % to {:.0} % of its track under the wiper at half a \
             turn, as its part {} states\n",
            one["ref"].as_str().unwrap_or_default(),
            one["mid"][0].as_f64().unwrap_or(f64::NAN) * 100.0,
            one["mid"][1].as_f64().unwrap_or(f64::NAN) * 100.0,
            one["part"].as_str().unwrap_or_default(),
        ));
    }
    for one in answer["plan"]["fixed"]
        .as_array()
        .into_iter()
        .flatten()
        .chain(answer["plan"]["undrawn"].as_array().into_iter().flatten())
    {
        text.push_str(&format!("left: {}\n", one.as_str().unwrap_or_default()));
    }
    text.push_str(&format!(
        "the rule: {}\n",
        answer["rule"].as_str().unwrap_or_default()
    ));
    text
}

async fn window(projects: &Path) -> Result<daudio_core::ServerInfo, Failure> {
    match backend(projects).await? {
        Backend::Running(info) => Ok(info),
        Backend::None(_) => Err(
            "live play needs the window, which is not running; start it with `daudio up`".into(),
        ),
    }
}

fn query(project: Option<&ProjectPath>) -> String {
    project
        .map(|project| format!("?project={}", url_encoded(&project.to_string())))
        .unwrap_or_default()
}

/// The signal a command's or a tool's words name.
pub(crate) fn signal(text: Option<&str>) -> Result<Signal, Failure> {
    let text = text.map_or(PRESETS[0].0, str::trim);
    if let Some(name) = text.strip_prefix("sound:") {
        return Ok(Signal::Sound {
            name: name.to_owned(),
            full_scale: None,
        });
    }
    if let Some(file) = text.strip_prefix("clip:") {
        return Ok(Signal::Clip {
            file: file.to_owned(),
            full_scale: None,
        });
    }
    let written = if text.starts_with('{') {
        let mut settings: Value = serde_json::from_str(text)
            .map_err(|error| format!("the generator's settings are not JSON: {error}"))?;
        if settings.get("kind").is_none() {
            settings["kind"] = json!("generator");
        }
        settings
    } else {
        let preset = PRESETS
            .iter()
            .find(|(name, ..)| name.eq_ignore_ascii_case(text))
            .ok_or_else(|| {
                format!(
                    "`{text}` is no signal: give `sound:NAME`, `clip:FILE`, the generator's \
                     settings as JSON, or a preset: {}",
                    PRESETS.map(|(name, ..)| name).join(", ")
                )
            })?;
        serde_json::from_str(preset.2)?
    };
    match serde_json::from_value(written)? {
        signal @ Signal::Generator(_) => Ok(signal),
        _ => Err("live play takes the generator, a sound of the library or a clip".into()),
    }
}

/// A sound input from the words of a command or a tool: `driver` and
/// `load` are JSON as an analysis writes them.
pub(crate) fn input(
    full_scale: Option<&str>,
    channel: Option<u32>,
    device: Option<&str>,
    driver: Option<&str>,
    load: Option<&str>,
) -> Result<Input, Failure> {
    let end = |said: Option<&str>, what: &str| match said {
        Some(text) => serde_json::from_str(text)
            .map(Some)
            .map_err(|error| format!("the input's {what} is not one: {error}")),
        None => Ok(None),
    };
    Ok(Input {
        full_scale: full_scale.map(|volts| Amount(volts.to_owned())),
        channel,
        device: device.map(str::to_owned),
        driver: end(driver, "driver")?,
        load: end(load, "load")?,
    })
}

/// What to start from the words of a command or a tool.
pub(crate) fn asked(
    said: Option<&str>,
    time: Option<&str>,
    native: bool,
    over: Option<usize>,
    input: Option<Input>,
) -> Result<Asked, Failure> {
    if input.is_some() && said.is_some() {
        return Err("a signal and the input are both said: one goes in at a time".into());
    }
    let asked = Asked {
        signal: match input {
            Some(_) => None,
            None => Some(signal(said)?),
        },
        input,
        time: time.map(|time| Amount(time.to_owned())),
        engine: native.then(|| "native".to_owned()),
        over,
    };
    match asked.problem() {
        Some(problem) => Err(problem.into()),
        None => Ok(asked),
    }
}

/// Starts or stops; what the backend answers.
pub(crate) async fn change(
    projects: &Path,
    project: Option<&ProjectPath>,
    op: &LiveOp,
) -> Result<Value, Failure> {
    let info = window(projects).await?;
    let mut body = json!(op);
    if let (Some(project), Value::Object(body)) = (project, &mut body) {
        body.insert("project".to_owned(), json!(project));
    }
    client::post_within(&info, "/api/live", &body, MADE_WITHIN)
        .await
        .map_err(without_status)
}

/// How long is waited for something asked of what plays live. A start
/// makes the circuit's model, and making it plays sines through it to
/// advise its stepping and to find full scale: four seconds for the
/// tube amplifier on the computer it was measured on (29 December
/// 2026), and three times that on a slower one, which is more than the
/// ten seconds any other request is given. The model is remembered, so
/// only the first asking takes that long.
const MADE_WITHIN: std::time::Duration = std::time::Duration::from_secs(120);

/// How long is waited for whoever plays to say what came of something
/// asked of it: a pane sends what it recorded, which may be long.
const SAID_WITHIN: std::time::Duration = std::time::Duration::from_secs(30);

/// Asks for something of a playing that goes on, and waits until
/// whoever plays has said what came of it: what the backend answers
/// then, and the sentence.
pub(crate) async fn more(
    projects: &Path,
    project: Option<&ProjectPath>,
    op: &LiveOp,
) -> Result<(Value, String), Failure> {
    let info = window(projects).await?;
    let mut answer = change(projects, project, op).await?;
    let began = std::time::Instant::now();
    loop {
        let state: Option<LiveState> = serde_json::from_value(answer["live"].clone())?;
        let state = state.ok_or("nothing is played live")?;
        let name = answer["project"].as_str().unwrap_or_default().to_owned();
        let said = match op {
            LiveOp::Latency => state
                .heard
                .as_ref()
                .filter(|heard| {
                    heard
                        .trip
                        .as_ref()
                        .is_some_and(|trip| trip.of == state.latency)
                })
                .and_then(daudio_core::live::Heard::round_trip),
            LiveOp::Keep { .. } => state
                .kept
                .as_ref()
                .filter(|kept| kept.of == state.keep)
                .map(|kept| kept.said.clone()),
            LiveOp::Record => Some(format!(
                "recording what goes in and what comes out, for {} s at most; `daudio live \
                 keep` writes it",
                daudio_core::live::RECORDED
            )),
            _ => Some(String::new()),
        };
        if let Some(said) = said {
            return Ok((answer, format!("{name}: {said}\n")));
        }
        if !state.playing {
            return Err("it stopped playing before that was done".into());
        }
        if began.elapsed() > SAID_WITHIN {
            return Err(
                "whoever plays it has not said what came of that: is the analysis pane open, \
                 and clicked in once?"
                    .into(),
            );
        }
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        answer = client::get(&info, &format!("/api/live{}", query(project)))
            .await
            .map_err(without_status)?;
    }
}

/// What is asked and what is said of it, and what the model is made of.
pub(crate) async fn status(
    projects: &Path,
    project: Option<&ProjectPath>,
) -> Result<Value, Failure> {
    let info = window(projects).await?;
    let mut answer = client::get(&info, &format!("/api/live{}", query(project)))
        .await
        .map_err(without_status)?;
    // What the model is made of is asked for only while something is
    // asked: without a signal there is none.
    if answer["live"]["asked"].is_object()
        && let Ok(made) = client::get(&info, &format!("/api/live/made{}", query(project))).await
    {
        answer["made"] = made;
    }
    Ok(answer)
}

/// A state in words.
pub(crate) fn said(answer: &Value) -> String {
    let project = answer["project"].as_str().unwrap_or_default();
    // What ended it, where that was not a stop asked of it.
    let ended = answer["ended"]
        .as_str()
        .map(|why| format!("what played was ended, and not by a stop asked of it: {why}\n"))
        .unwrap_or_default();
    let Ok(Some(state)) = serde_json::from_value::<Option<LiveState>>(answer["live"].clone())
    else {
        return format!("{project}: nothing has been asked to play live\n{ended}");
    };
    let signal = state.asked.as_ref().map(Asked::said).unwrap_or_default();
    let mut text = if state.playing {
        format!("{project}: asked to play {signal} live\n")
    } else {
        format!("{project}: stopped; it was {signal}\n{ended}")
    };
    if state.playing {
        match &state.heard {
            Some(heard) => text.push_str(&format!("{}\n", heard.told())),
            None if state.asked.as_ref().is_some_and(Asked::native) => {
                text.push_str("the backend's process has said nothing of it yet\n");
            }
            None => text.push_str(
                "no pane has said it plays it: the analysis pane must be open, and clicked \
                 in once\n",
            ),
        }
    }
    if let Some(advice) = answer["made"]["advice"].as_str() {
        let over = answer["made"]["over"].as_u64().unwrap_or(1);
        if answer["made"]["advised"].as_u64() == Some(over) {
            text.push_str(&format!("  the model steps as advised: {advice}\n"));
        } else {
            text.push_str(&format!(
                "  the model steps {over} times a sample as asked, and {advice}\n"
            ));
        }
    }
    if let Some(taken) = answer["made"]["taken"].as_array() {
        for one in taken {
            text.push_str(&format!(
                "  {}, {}: {}\n",
                one["ref"].as_str().unwrap_or_default(),
                one["is"].as_str().unwrap_or_default(),
                one["from"].as_str().unwrap_or_default()
            ));
        }
    }
    if answer["made"]["taken"].is_array() {
        text.push_str(
            "  every device is at 27 °C here: what a run at another temperature found \
             (`daudio sim run NAME --temp DEGREES`) is not what is heard\n",
        );
    }
    if let Some(left) = answer["made"]["left_out"].as_array() {
        for one in left {
            text.push_str(&format!(
                "  left out of every {}: {}\n",
                one["kind"].as_str().unwrap_or_default(),
                one["what"].as_str().unwrap_or_default()
            ));
        }
    }
    if let Some(split) = answer["made"]["split"].as_str() {
        text.push_str(&format!("  {split}\n"));
        for one in answer["made"]["cut"].as_array().into_iter().flatten() {
            text.push_str(&format!("  cut {}\n", one.as_str().unwrap_or_default()));
        }
    }
    text
}

/// What a check is asked otherwise than as usual: each is the usual
/// where it is not given.
#[derive(Debug, Clone, Default)]
pub(crate) struct Checked {
    pub over: Option<usize>,
    pub split: Option<bool>,
    pub levels: Option<String>,
    pub tone: Option<f64>,
    pub floor: Option<f64>,
    /// A time, as it is written: `45min`, `2h`, `90s`.
    pub within: Option<String>,
}

/// The time a check may take, as it is written, in seconds.
fn within_of(written: &str) -> Result<f64, Failure> {
    let written = written.trim();
    let (number, unit) = written
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .map_or((written, "s"), |at| written.split_at(at));
    let times = match unit.trim() {
        "s" => 1.0,
        "min" | "m" => 60.0,
        "h" => 3600.0,
        _ => 0.0,
    };
    match number.parse::<f64>() {
        Ok(number) if times > 0.0 && number > 0.0 && number.is_finite() => Ok(number * times),
        _ => Err(format!(
            "`{written}` is not a time a check may take: write it like 90s, 45min or 2h"
        )
        .into()),
    }
}

/// The live model held to ngspice; what the backend answers.
pub(crate) async fn check(
    projects: &Path,
    project: Option<&ProjectPath>,
    rate: f64,
    asked: &Checked,
) -> Result<Value, Failure> {
    let info = window(projects).await?;
    let mut ask = match project {
        Some(_) => format!("{}&rate={rate}", query(project)),
        None => format!("?rate={rate}"),
    };
    if let Some(over) = asked.over {
        ask.push_str(&format!("&over={over}"));
    }
    if let Some(split) = asked.split {
        ask.push_str(&format!("&split={split}"));
    }
    if let Some(levels) = &asked.levels {
        // Voltages and commas, and nothing an address reads otherwise.
        if !levels
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | ',' | ' ' | 'µ'))
        {
            return Err(format!(
                "`{levels}` is not three voltages with commas between, like 5mV,50mV,500mV"
            )
            .into());
        }
        ask.push_str(&format!(
            "&levels={}",
            levels.replace(' ', "").replace('µ', "u")
        ));
    }
    if let Some(tone) = asked.tone {
        ask.push_str(&format!("&tone={tone}"));
    }
    if let Some(floor) = asked.floor {
        ask.push_str(&format!("&floor={floor}"));
    }
    // How long it takes is the circuit's and the computer's: ngspice
    // runs once for each position of each knob and twice for each
    // sine. The usual wait is the backend's, and whoever asks may give
    // it longer.
    let within = match &asked.within {
        Some(written) => within_of(written)?,
        None => daudio_server::live::HELD_WITHIN,
    };
    if asked.within.is_some() {
        ask.push_str(&format!("&within={within}"));
    }
    let waited = std::time::Duration::from_secs_f64(within);
    let began = std::time::Instant::now();
    client::get_within(&info, &format!("/api/live/check{ask}"), waited)
        .await
        .map_err(|error| {
            // An answer that did not come in the time given is said as
            // that, and not as a request that failed.
            if began.elapsed() >= waited {
                format!(
                    "the check did not end within the {within} s it was given, which is a wait \
                     of ours and no figure of the circuit: `--within 2h` gives it longer"
                )
                .into()
            } else {
                without_status(error)
            }
        })
}

/// A check in words: the sentence, and a line for each position.
pub(crate) fn check_said(answer: &Value) -> String {
    let mut text = format!(
        "{}: {}\n",
        answer["project"].as_str().unwrap_or_default(),
        answer["said"].as_str().unwrap_or_default()
    );
    for one in answer["held"].as_array().into_iter().flatten() {
        let control = one["control"].as_str().unwrap_or_default();
        let place = if control.is_empty() {
            "as it stands".to_owned()
        } else {
            format!("{control} at {}", one["position"])
        };
        text.push_str(&format!(
            "  {place}: {:.3} dB to 10 kHz, {:.3} dB to 20 kHz{}\n",
            one["to_10k"].as_f64().unwrap_or(f64::NAN),
            one["to_20k"].as_f64().unwrap_or(f64::NAN),
            if one["meets"] == json!(true) {
                ""
            } else {
                ", over the limit"
            }
        ));
    }
    // A harmonic that is not judged is in brackets: it is under the
    // floor, or ngspice's two answers for it are too far apart.
    let levels = |levels: &Value, judged: &Value| -> String {
        levels
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
            .map(|(at, level)| {
                let level = format!("{:.1}", level.as_f64().unwrap_or(f64::NAN));
                if judged[at] == json!(false) {
                    format!("({level})")
                } else {
                    level
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
    };
    for one in answer["bent"].as_array().into_iter().flatten() {
        let control = one["control"].as_str().unwrap_or_default();
        let place = if control.is_empty() {
            format!("{} V", one["level"])
        } else {
            format!("{} V, {control} at {}", one["level"], one["position"])
        };
        text.push_str(&format!(
            "  {place}: fundamental {:.3} dB, harmonics {:.3} dB{}; distortion {:.3} % and \
             ngspice's {:.3} %; harmonics from the second, dB from the fundamental, those not \
             judged in brackets: {} and ngspice's {}\n",
            one["fundamental"].as_f64().unwrap_or(f64::NAN),
            one["harmonics"].as_f64().unwrap_or(f64::NAN),
            match one["why"].as_str() {
                Some(why) if !why.is_empty() => format!(", {why}"),
                _ => String::new(),
            },
            100.0 * one["thd_live"].as_f64().unwrap_or(f64::NAN),
            100.0 * one["thd_ngspice"].as_f64().unwrap_or(f64::NAN),
            levels(&one["live"], &one["judged"]),
            levels(&one["ngspice"], &one["judged"]),
        ));
    }
    text
}

pub async fn run(
    command: Option<LiveCommand>,
    target: circuit::Target,
    projects: std::io::Result<PathBuf>,
) -> Result<ExitCode, Failure> {
    if let Some(LiveCommand::Engine { device }) = &command {
        let device = device
            .clone()
            .or_else(|| std::env::var("DAUDIO_LIVE_DEVICE").ok())
            .unwrap_or_else(|| "default".to_owned());
        // It reads its input for as long as it lives: on a thread of
        // its own.
        return Ok(tokio::task::spawn_blocking(move || crate::live_engine::run(&device)).await?);
    }
    let projects = projects?;
    let project = target.project();
    let op = match command.unwrap_or(LiveCommand::Status) {
        LiveCommand::Engine { .. } => unreachable!("handled above"),
        LiveCommand::Status => {
            let answer = status(&projects, project).await?;
            if target.json() {
                println!("{answer:#}");
            } else {
                print!("{}", said(&answer));
            }
            return Ok(ExitCode::SUCCESS);
        }
        LiveCommand::Set { control, position } => {
            let op = TrialOp::Set {
                reference: control,
                setting: circuit::setting_of(position),
            };
            let answer = circuit::controls(&projects, project, Some(&op)).await?;
            if target.json() {
                println!("{answer:#}");
            } else {
                print!("{}", circuit::controls_text(&answer));
            }
            return Ok(ExitCode::SUCCESS);
        }
        LiveCommand::Spread {
            draws,
            seed,
            matched,
            level,
            ngspice,
            values_only,
            rate,
            over,
        } => {
            let mut asked =
                spread_asked(draws, seed, &matched, level.as_deref(), ngspice, rate, over)?;
            asked["values_only"] = json!(values_only);
            let answer = spread(&projects, project, asked).await?;
            if target.json() {
                println!("{answer:#}");
            } else {
                print!("{}", spread_said(&answer));
            }
            return Ok(ExitCode::SUCCESS);
        }
        LiveCommand::Check {
            rate,
            over,
            split,
            whole,
            levels,
            tone,
            floor,
            within,
        } => {
            let split = if split {
                Some(true)
            } else if whole {
                Some(false)
            } else {
                None
            };
            let asked = Checked {
                over,
                split,
                levels,
                tone,
                floor,
                within,
            };
            let answer = check(&projects, project, rate, &asked).await?;
            if target.json() {
                println!("{answer:#}");
            } else {
                print!("{}", check_said(&answer));
            }
            return Ok(ExitCode::SUCCESS);
        }
        LiveCommand::Start {
            signal,
            time,
            native,
            over,
            input: listen,
            full_scale,
            channel,
            device,
            driver,
            load,
        } => LiveOp::Start(asked(
            signal.as_deref(),
            time.as_deref(),
            native,
            over,
            if listen {
                Some(input(
                    full_scale.as_deref(),
                    channel,
                    device.as_deref(),
                    driver.as_deref(),
                    load.as_deref(),
                )?)
            } else {
                None
            },
        )?),
        LiveCommand::Stop => LiveOp::Stop,
        command @ (LiveCommand::Latency | LiveCommand::Record | LiveCommand::Keep { .. }) => {
            let op = match command {
                LiveCommand::Latency => LiveOp::Latency,
                LiveCommand::Record => LiveOp::Record,
                LiveCommand::Keep { name } => LiveOp::Keep { name },
                _ => unreachable!("one of the three"),
            };
            let (answer, said) = more(&projects, project, &op).await?;
            if target.json() {
                println!("{answer:#}");
            } else {
                print!("{said}");
            }
            return Ok(ExitCode::SUCCESS);
        }
    };
    let answer = change(&projects, project, &op).await?;
    if target.json() {
        println!("{answer:#}");
    } else {
        print!("{}", said(&answer));
    }
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_signal_is_a_preset_a_sound_a_clip_or_the_generators_settings() {
        assert!(matches!(signal(None).unwrap(), Signal::Generator(_)));
        assert!(matches!(
            signal(Some("1 khz at -10 dbv")).unwrap(),
            Signal::Generator(_)
        ));
        assert!(matches!(
            signal(Some(r#"{"wave": "sine", "frequency": "440Hz"}"#)).unwrap(),
            Signal::Generator(_)
        ));
        assert_eq!(
            signal(Some("sound:test-tone")).unwrap(),
            Signal::Sound {
                name: "test-tone".to_owned(),
                full_scale: None
            }
        );
        assert_eq!(
            signal(Some("clip:riff.wav")).unwrap(),
            Signal::Clip {
                file: "riff.wav".to_owned(),
                full_scale: None
            }
        );
        let refused = signal(Some("loud")).unwrap_err().to_string();
        assert!(refused.starts_with("`loud` is no signal"), "{refused}");
        let other = signal(Some(
            r#"{"kind": "sine", "frequency": "1kHz", "amplitude": "1V"}"#,
        ))
        .unwrap_err()
        .to_string();
        assert_eq!(
            other,
            "live play takes the generator, a sound of the library or a clip"
        );
    }
}
