//! The figures a part's record has, measured from a model: a
//! transistor's current gain, a JFET's saturation current and cut-off
//! voltage, a zener's voltage, an op-amp's gain-bandwidth product, slew
//! rate and how far short of its supplies its output stops.
//!
//! Each is measured in a small circuit of ours by ngspice, and says
//! where: a sheet states its figures at conditions a record does not
//! keep. What they are held against is `daudio_core::modelfigures`.

use std::path::Path;

use daudio_core::ProjectPath;
use daudio_core::analysis::{Analysis, Kind};
use daudio_core::circuit::Circuit;
use daudio_core::modelfigures::Figure;
use daudio_core::models::Library;
use daudio_core::results::eng;
use serde_json::{Value, json};

use crate::models::{circuit, device, operating_point, part, supply};
use crate::sim::analyses;
use crate::sim::report::Report;
use crate::sim::{RunError, Runner};

/// The emitter currents a transistor's gain is measured at, in amperes,
/// with the resistors that set each from 10 V and the ones its base
/// current is read across.
const GAIN_AT: [(f64, &str, &str); 3] = [
    (1e-4, "93k", "100k"),
    (1e-3, "9.3k", "10k"),
    (1e-2, "930", "1k"),
];

/// What a JFET's source stands on while its cut-off is read: 100 MΩ,
/// through which it carries some ten nanoamperes, where sheets read it.
const CUT_OFF_OHMS: f64 = 1e8;

/// What a zener is fed through from 200 V: 5 mA for a low voltage, a
/// little less for a high one.
const ZENER_OHMS: f64 = 39e3;

/// The gain an op-amp's gain-bandwidth product is read at.
const GAIN: f64 = 101.0;

fn resistor(reference: &str, value: &str, a: &str, b: &str) -> Value {
    part(reference, "resistor", value, &[("1", a), ("2", b)])
}

async fn run(
    runner: &Runner,
    library: &Library,
    bench: Value,
    analysis: &Analysis,
    model: &str,
) -> Result<Report, String> {
    let bench = Circuit::from_json(&bench.to_string())
        .map_err(|error| format!("the circuit {model} is measured in: {error}"))?;
    analyses::run_on(
        runner,
        library,
        &crate::sounds::Library::starter_only(),
        bench,
        Path::new(""),
        &ProjectPath::root(),
        analysis,
    )
    .await
    .map_err(|error| match error {
        RunError::Circuit(problems) => format!(
            "{model} cannot be put in the circuit its figures are measured in: {}",
            problems.join("; ")
        ),
        other => format!("{model} did not run in the circuit its figures are measured in: {other}"),
    })
}

fn settings(text: Value) -> Analysis {
    serde_json::from_value(text).expect("an analysis of ours")
}

/// The figures of a model used as a kind of component; none for a kind
/// whose record has no figure a circuit measures.
pub async fn measured(
    runner: &Runner,
    library: &Library,
    model: &str,
    kind: &str,
) -> Result<Vec<Figure>, String> {
    let sign = if matches!(kind, "pnp" | "jfet_p") {
        -1.0
    } else {
        1.0
    };
    let at_rest = Analysis::new("figures", Kind::Op);
    let mut figures = Vec::new();
    match kind {
        // The collector on 5 V, the emitter pulled to -10 V through a
        // resistor that sets its current, the base to the ground through
        // one its current is read across.
        "npn" | "pnp" => {
            let mut components = Vec::new();
            for (n, (_, emitter, base)) in GAIN_AT.iter().enumerate() {
                let (b, e) = (format!("b{n}"), format!("e{n}"));
                components.push(resistor(&format!("R{}", 2 * n + 1), base, &b, "gnd"));
                components.push(resistor(&format!("R{}", 2 * n + 2), emitter, &e, "low"));
                components.push(device(
                    &format!("Q{}", n + 1),
                    kind,
                    model,
                    &[("c", "high"), ("b", &b), ("e", &e)],
                ));
            }
            let bench = circuit(
                components,
                vec![
                    supply("5V", "high", 5.0 * sign),
                    supply("-10V", "low", -10.0 * sign),
                ],
            );
            let report = run(runner, library, bench, &at_rest, model).await?;
            let volts = operating_point(&report);
            for (n, (_, emitter, base)) in GAIN_AT.iter().enumerate() {
                let ohms = |text: &str| {
                    daudio_core::circuit::parse_quantity(text, daudio_core::circuit::Unit::Ohm)
                        .unwrap_or(f64::NAN)
                };
                let (b, e) = (
                    volts(&format!("b{n}")) * sign,
                    volts(&format!("e{n}")) * sign,
                );
                let into_base = -b / ohms(base);
                let from_emitter = (e + 10.0) / ohms(emitter);
                let into_collector = from_emitter - into_base;
                if !(into_base > 0.0 && into_collector > 0.0) {
                    continue;
                }
                figures.push(Figure::new(
                    "gain",
                    into_collector / into_base,
                    format!(
                        "at {} with {} from collector to emitter",
                        eng(into_collector, "A"),
                        eng(5.0 - e, "V")
                    ),
                ));
            }
        }
        // On 15 V: one with its gate at its source, one with 100 MΩ
        // under its source.
        "jfet_n" | "jfet_p" => {
            let bench = circuit(
                vec![
                    resistor("R1", "10", "vcc", "d"),
                    device("J1", kind, model, &[("d", "d"), ("g", "gnd"), ("s", "gnd")]),
                    resistor("R2", &format!("{CUT_OFF_OHMS}"), "s", "gnd"),
                    device("J2", kind, model, &[("d", "vcc"), ("g", "gnd"), ("s", "s")]),
                ],
                vec![supply("15V", "vcc", 15.0 * sign)],
            );
            let report = run(runner, library, bench, &at_rest, model).await?;
            let volts = operating_point(&report);
            let drain = volts("d") * sign;
            let saturation = (15.0 - drain) / 10.0;
            if saturation > 0.0 {
                figures.push(Figure::new(
                    "idss",
                    saturation,
                    format!(
                        "with its gate at its source and {} across it",
                        eng(drain, "V")
                    ),
                ));
            }
            let source = volts("s");
            if source.is_finite() && source * sign > 0.0 {
                figures.push(Figure::new(
                    "vgs_off",
                    -source,
                    format!(
                        "from gate to source where it carries {}, on 15 V",
                        eng(source.abs() / CUT_OFF_OHMS, "A")
                    ),
                ));
            }
        }
        "zener" => {
            let bench = circuit(
                vec![
                    resistor("R1", &format!("{ZENER_OHMS}"), "high", "k"),
                    device("D1", kind, model, &[("a", "gnd"), ("k", "k")]),
                ],
                vec![supply("200V", "high", 200.0)],
            );
            let report = run(runner, library, bench, &at_rest, model).await?;
            let held = operating_point(&report)("k");
            // One that does not break down below 200 V is no zener to
            // read a voltage from.
            if held.is_finite() && held < 190.0 {
                figures.push(Figure::new(
                    "zener_voltage",
                    held,
                    format!("at {}", eng((200.0 - held) / ZENER_OHMS, "A")),
                ));
            }
        }
        "opamp" => {
            figures.extend(swing(runner, library, model).await?);
            figures.extend(bandwidth(runner, library, model).await?);
            figures.extend(slew(runner, library, model).await?);
        }
        _ => {}
    }
    Ok(figures)
}

fn amplifier(reference: &str, model: &str, plus: &str, minus: &str, out: &str) -> Value {
    device(
        reference,
        "opamp",
        model,
        &[
            ("+", plus),
            ("-", minus),
            ("v+", "vp"),
            ("v-", "vn"),
            ("out", out),
        ],
    )
}

fn rails() -> [Value; 2] {
    [supply("V+", "vp", 15.0), supply("V-", "vn", -15.0)]
}

/// Two with a gain of two on +-15 V, given 10 V and -10 V: each output
/// goes as far as it can into 10 kΩ.
async fn swing(runner: &Runner, library: &Library, model: &str) -> Result<Vec<Figure>, String> {
    let mut components = Vec::new();
    for (n, input) in ["up", "down"].iter().enumerate() {
        let (minus, out) = (format!("m{n}"), format!("o{n}"));
        components.push(resistor(&format!("R{}", 3 * n + 1), "100k", &out, &minus));
        components.push(resistor(&format!("R{}", 3 * n + 2), "100k", &minus, "gnd"));
        components.push(resistor(&format!("R{}", 3 * n + 3), "10k", &out, "gnd"));
        components.push(amplifier(
            &format!("U{}", n + 1),
            model,
            input,
            &minus,
            &out,
        ));
    }
    let mut ports = rails().to_vec();
    ports.push(supply("up", "up", 10.0));
    ports.push(supply("down", "down", -10.0));
    let report = run(
        runner,
        library,
        circuit(components, ports),
        &Analysis::new("figures", Kind::Op),
        model,
    )
    .await?;
    let volts = operating_point(&report);
    let mut figures = Vec::new();
    for (short, towards) in [
        (15.0 - volts("o0"), "positive"),
        (volts("o1") + 15.0, "negative"),
    ] {
        // One that reaches its supply, or goes the other way, has no
        // figure here: a macromodel with no output stage in it.
        if short.is_finite() && (0.0..15.0).contains(&short) {
            figures.push(Figure::new(
                "swing",
                short,
                format!("towards the {towards} one, into 10 kΩ on +-15 V"),
            ));
        }
    }
    Ok(figures)
}

fn ports(output: &str) -> Vec<Value> {
    let mut ports = rails().to_vec();
    ports.push(json!({
        "name": "in", "kind": "input", "net": "in",
        "source": { "kind": "ideal" },
    }));
    ports.push(json!({
        "name": "out", "kind": "output", "net": output,
        "load": { "kind": "resistive", "resistance": "10k" },
    }));
    ports
}

/// With a gain of 101, where its response is 3 dB down, times that
/// gain.
async fn bandwidth(runner: &Runner, library: &Library, model: &str) -> Result<Vec<Figure>, String> {
    let bench = circuit(
        vec![
            resistor("R1", "100k", "out", "minus"),
            resistor("R2", "1k", "minus", "gnd"),
            amplifier("U1", model, "in", "minus", "out"),
        ],
        ports("out"),
    );
    let analysis = settings(json!({
        "name": "figures", "kind": "ac", "start": "10", "stop": "100M", "points": 40,
    }));
    let report = run(runner, library, bench, &analysis, model).await?;
    let Some(table) = report.table("response") else {
        return Ok(Vec::new());
    };
    let (Some(frequency), Some(gain)) = (table.column("frequency"), table.column("gain")) else {
        return Ok(Vec::new());
    };
    let Some(&flat) = gain.first() else {
        return Ok(Vec::new());
    };
    // It has to amplify as it was wired to before a corner means
    // anything.
    if (flat - 20.0 * GAIN.log10()).abs() > 1.0 {
        return Ok(Vec::new());
    }
    let Some(at) = gain.iter().position(|&db| db <= flat - 3.0) else {
        return Ok(Vec::new());
    };
    if at == 0 {
        return Ok(Vec::new());
    }
    // Between two points the gain falls straight over the frequency's
    // logarithm.
    let (above, below) = (gain[at - 1], gain[at]);
    let share = (above - (flat - 3.0)) / (above - below);
    let corner = frequency[at - 1] * (frequency[at] / frequency[at - 1]).powf(share);
    Ok(vec![Figure::new(
        "gbw",
        corner * 10f64.powf(flat / 20.0),
        format!(
            "from a gain of {GAIN:.0}, which is 3 dB down at {}",
            eng(corner, "Hz")
        ),
    )])
}

/// A follower given a step from -5 V to 5 V: how fast its output goes
/// from a tenth to nine tenths of the way.
async fn slew(runner: &Runner, library: &Library, model: &str) -> Result<Vec<Figure>, String> {
    let bench = circuit(
        vec![amplifier("U1", model, "in", "out", "out")],
        ports("out"),
    );
    let analysis = settings(json!({
        "name": "figures", "kind": "tran", "time": "200u", "rate": "50M",
        "signal": { "kind": "step", "from": "-5", "to": "5", "at": "20u", "rise": "10n" },
    }));
    let report = run(runner, library, bench, &analysis, model).await?;
    let Some(table) = report.table("waveforms") else {
        return Ok(Vec::new());
    };
    let Some(time) = table.column("time") else {
        return Ok(Vec::new());
    };
    // The output is the trace after the input's.
    let Some(out) = table
        .columns
        .iter()
        .filter(|column| column.name != "time")
        .nth(1)
        .map(|column| column.values.as_slice())
    else {
        return Ok(Vec::new());
    };
    let crossing = |level: f64| {
        let at = out.iter().position(|&volts| volts >= level)?;
        if at == 0 {
            return None;
        }
        let (before, after) = (out[at - 1], out[at]);
        let share = (level - before) / (after - before);
        Some(time[at - 1] + share * (time[at] - time[at - 1]))
    };
    let (Some(tenth), Some(nine)) = (crossing(-4.0), crossing(4.0)) else {
        return Ok(Vec::new());
    };
    if nine <= tenth {
        return Ok(Vec::new());
    }
    Ok(vec![Figure::new(
        "slew",
        8.0 / (nine - tenth) / 1e6,
        format!(
            "as a follower, from a tenth to nine tenths of a 10 V step in {}",
            eng(nine - tenth, "s")
        ),
    )])
}

/// How far the grid is moved either way for the transconductance, in
/// volts, and the plate for the plate resistance, as a share of its
/// voltage.
const GRID_STEP: f64 = 0.1;
const PLATE_STEP: f64 = 0.02;

/// The share of the point's plate voltage a pentode's plate is pulled
/// down to, to see whether its screen then takes more.
const PLATE_LOW: f64 = 0.1;

/// A transistor's gain at one emitter current, as [`measured`] has it
/// at three: the collector on 5 V, the emitter pulled to -10 V through
/// the resistor that sets the current, the base to the ground through
/// one its current is read across.
async fn gain_at(
    runner: &Runner,
    library: &Library,
    model: &str,
    kind: &str,
    amperes: f64,
) -> Result<Option<Figure>, String> {
    let sign = if kind == "pnp" { -1.0 } else { 1.0 };
    let (emitter, base) = (9.3 / amperes, 10.0 / amperes);
    // As a schematic writes a resistance.
    let written = |ohms: f64| format!("{ohms}");
    let bench = circuit(
        vec![
            resistor("R1", &written(base), "b0", "gnd"),
            resistor("R2", &written(emitter), "e0", "low"),
            device(
                "Q1",
                kind,
                model,
                &[("c", "high"), ("b", "b0"), ("e", "e0")],
            ),
        ],
        vec![
            supply("5V", "high", 5.0 * sign),
            supply("-10V", "low", -10.0 * sign),
        ],
    );
    let report = run(
        runner,
        library,
        bench,
        &Analysis::new("figures", Kind::Op),
        model,
    )
    .await?;
    let volts = operating_point(&report);
    let (b, e) = (volts("b0") * sign, volts("e0") * sign);
    let into_base = -b / base;
    let into_collector = (e + 10.0) / emitter - into_base;
    Ok((into_base > 0.0 && into_collector > 0.0).then(|| {
        Figure::new(
            "gain",
            into_collector / into_base,
            format!(
                "at {} with {} from collector to emitter, the current its record states its \
                 gain at",
                eng(into_collector, "A"),
                eng(5.0 - e, "V")
            ),
        )
    }))
}

/// The figures of a model held beside one part: those of [`measured`]
/// and, for a tube, the ones its sheet states at an operating point,
/// measured at the point the part's record states. A tube's record
/// that states no point is an error that says what to give.
pub async fn measured_beside(
    runner: &Runner,
    library: &Library,
    model: &str,
    kind: &str,
    beside: &daudio_core::parts::Part,
) -> Result<Vec<Figure>, String> {
    let mut figures = measured(runner, library, model, kind).await?;
    // A transistor whose record states the current its gain is stated
    // at, away from the three it is measured at anyway: there too.
    if matches!(kind, "npn" | "pnp")
        && let Some(at) = beside.ranges().and_then(|ranges| ranges.gain_at)
        && GAIN_AT
            .iter()
            .all(|(amperes, _, _)| !(amperes / 1.5..amperes * 1.5).contains(&at))
    {
        figures.extend(gain_at(runner, library, model, kind, at).await?);
    }
    if matches!(kind, "triode" | "pentode") {
        figures.extend(tube(runner, library, model, kind, beside).await?);
    }
    Ok(figures)
}

/// A tube at its sheet's point, on ideal supplies: its currents there,
/// its transconductance from a tenth of a volt either way on the grid,
/// its plate resistance from a fiftieth either way on the plate, its
/// grid current with the grid at the cathode, and a pentode's screen
/// current with the plate at a tenth.
async fn tube(
    runner: &Runner,
    library: &Library,
    model: &str,
    kind: &str,
    beside: &daudio_core::parts::Part,
) -> Result<Vec<Figure>, String> {
    let point = daudio_core::modelfigures::point(&daudio_core::parts::Part {
        kind: kind.to_owned(),
        ..beside.clone()
    })?;
    let pentode = kind == "pentode";
    let step = point.plate * PLATE_STEP;
    // Plate and grid of each tube on the bench.
    let mut tubes = vec![
        (point.plate, point.grid),
        (point.plate, point.grid + GRID_STEP),
        (point.plate, point.grid - GRID_STEP),
        (point.plate + step, point.grid),
        (point.plate - step, point.grid),
        (point.plate, 0.0),
    ];
    if pentode {
        tubes.push((point.plate * PLATE_LOW, point.grid));
    }
    let (mut components, mut supplies) = (Vec::new(), Vec::new());
    for (n, (plate, grid)) in tubes.iter().enumerate() {
        let (p, g, s) = (format!("p{n}"), format!("g{n}"), format!("s{n}"));
        supplies.push(supply(&format!("PA{n}"), &p, *plate));
        // A grid at the cathode is there through a resistance its
        // current is read across: a supply of nothing is no supply.
        if *grid == 0.0 {
            components.push(resistor(&format!("R{n}"), "1k", &g, "gnd"));
        } else {
            supplies.push(supply(&format!("GR{n}"), &g, *grid));
        }
        let mut pins = vec![("p", p.as_str()), ("k", "gnd")];
        if pentode {
            supplies.push(supply(
                &format!("SC{n}"),
                &s,
                point.screen.unwrap_or(point.plate),
            ));
            pins.push(("g2", s.as_str()));
            pins.push(("g1", g.as_str()));
        } else {
            pins.push(("g", g.as_str()));
        }
        components.push(device(&format!("X{}", n + 1), kind, model, &pins));
    }
    let report = run(
        runner,
        library,
        circuit(components, supplies),
        &Analysis::new("figures", Kind::Op),
        model,
    )
    .await?;
    let given = |name: &str| {
        report
            .table("supplies")
            .and_then(|table| table.value(name, "current"))
            .unwrap_or(f64::NAN)
    };
    let plate = |n: usize| given(&format!("PA{n}"));
    let at = match point.screen {
        Some(screen) => format!(
            "at {} on its plate, {} on its screen and {}",
            eng(point.plate, "V"),
            eng(screen, "V"),
            point.grid_said()
        ),
        None => format!(
            "at {} on its plate and {}",
            eng(point.plate, "V"),
            point.grid_said()
        ),
    };
    let mut figures = Vec::new();
    let standing = plate(0);
    if !(standing.is_finite() && standing > 0.0) {
        return Err(format!(
            "{model} carries no plate current {at}, the point the record of {} states",
            beside.id
        ));
    }
    figures.push(Figure::new("plate_current", standing, at.clone()));
    if pentode {
        figures.push(Figure::new("screen_current", given("SC0"), at.clone()));
    }
    let slope = (plate(1) - plate(2)) / (2.0 * GRID_STEP);
    let along = (plate(3) - plate(4)) / (2.0 * step);
    if slope.is_finite() && slope > 0.0 {
        figures.push(Figure::new(
            "gm",
            slope,
            format!("{at}, from {GRID_STEP} V either way on the grid"),
        ));
    }
    if along.is_finite() && along > 0.0 {
        figures.push(Figure::new(
            "plate_resistance",
            1.0 / along,
            format!("{at}, from {} either way on the plate", eng(step, "V")),
        ));
        if slope.is_finite() && slope > 0.0 && !pentode {
            figures.push(Figure::new(
                "mu",
                slope / along,
                format!("{at}, as the two above together"),
            ));
        }
    }
    // What the grid gives to the ground through its resistor is what
    // it takes from the cathode.
    let grid = -operating_point(&report)("g5") / 1e3;
    if grid.is_finite() {
        figures.push(Figure::new(
            "grid_current",
            grid,
            format!(
                "with its grid at its cathode through 1 kΩ and {} on its plate",
                eng(point.plate, "V")
            ),
        ));
    }
    if pentode {
        let low = given("SC6");
        if low.is_finite() {
            figures.push(Figure::new(
                "screen_current_low",
                low,
                format!(
                    "with {} on its plate, a tenth of the point's; {} at the point",
                    eng(point.plate * PLATE_LOW, "V"),
                    eng(given("SC0"), "A")
                ),
            ));
        }
    }
    Ok(figures)
}
