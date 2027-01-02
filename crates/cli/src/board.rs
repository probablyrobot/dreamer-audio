//! `daudio board`: a project's board, tied to its circuit.
//!
//! The board holds what the circuit does not: each part's footprint and
//! place, the outline, the copper. Which parts there are and what is
//! connected come from the circuit each time, so every command answers
//! with what is left to do before the board is its circuit.

use daudio_core::view::Overlays;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, Subcommand};
use daudio_core::ProjectPath;
use daudio_core::board::scene::{Seen, Sheet};
use daudio_core::board::{self, Board, BoardOp, Footprint, Point, What, left_text, mm};
use daudio_core::scene::{self, Picture};
use daudio_server::boards::{self, Edited, View};
use daudio_server::git::Git;
use daudio_server::{parts, render};
use serde_json::json;

use crate::circuit;
use crate::sim::{self, Which};

type Failure = Box<dyn std::error::Error>;

/// What a board is here, for the command's help and the tools'.
pub(crate) const ABOUT: &str = "A project's board (board.json) holds only what its circuit does \
    not: the outline, each part's footprint, place, side and turn, tracks, vias, zones, holes \
    and text. Which parts there are and what is connected to what come from the circuit, every \
    time: a change to the circuit shows on the board as work left to do (a new part with no \
    footprint, a part the circuit no longer has, copper on a net that is gone, connections not \
    routed), never as a silent difference. A thing on the board is a part by its reference (R1; \
    U1 for U1a and U1b, since a case is placed whole), a port of the circuit (port:in), or a \
    pad for a wire on a net (pad:gnd). A new board gives every part the footprint of its \
    part's package where the catalogue names one, else the one for its kind and what it must \
    stand, a pad for each port's wire and one for the ground. What a part with no rating on \
    record must stand is taken from the circuit's run at rest, which `new` and `fill` make \
    first (a capacitor by 1.25 times the voltage across it, a resistor and a transistor by \
    twice what they dissipate); with `--no-run`, or where the circuit does not run, it gets \
    the usual of its kind (a quarter-watt axial resistor, a film box or a can sized by the \
    value and the supplies' voltage, TO-92), which may be too small. The answer says which \
    were sized by which, and `faults` says a usual one the run asks more of. Which pad a pin is on comes from the kind, \
    the package and the part's `pinout` (EBC, or written out: p=1 g=2 k=3); with no part the \
    commonest order is taken. Lengths are given in millimetres and kept in whole micrometres; \
    X is to the right and Y downwards, seen from the front. A place is where a footprint's \
    middle is. `place_all` sets out everything that is not locked: controls and lamps on the \
    back, where they come through the face of the board's enclosure, pads for wires at the \
    edges, the rest on the front in columns in the order of the stages; it leaves keep-outs \
    free. Things in each other's way, in a keep-out or over the edge are not refused but said \
    in what is left. `route_all` routes what is not connected on the front and the back, by \
    a way that keeps the rule set's clearance, and leaves unrouted what has no way; `route` \
    does one connection, or lays a track along points as said. Tracks get their net's width: \
    the rule set's usual for a signal or a supply, or what `width` says. Both run the circuit \
    at rest first, unless `--no-run` says not to: a track is then as wide as its net's \
    current asks, and nets more than 30 V apart are kept as far apart as that asks, so that \
    the router lays nothing `faults` then says. `faults` holds the \
    board to its rules and says each thing with its place.";

#[derive(Args)]
pub struct Target {
    /// The project [default: the selected one]
    #[arg(long, global = true, value_name = "PATH")]
    project: Option<ProjectPath>,
    /// Print the answer as JSON.
    #[arg(long, global = true)]
    json: bool,
    /// Do not run the circuit at rest for what takes it. `new` and
    /// `fill` then give a part with no rating on record the usual
    /// footprint of its kind, `route` and `route-all` keep only the
    /// rule set's widths and clearance, and `faults` holds no width to
    /// its current and no spacing to a voltage.
    #[arg(long, global = true)]
    no_run: bool,
}

#[derive(Subcommand)]
pub enum BoardCommand {
    /// The board briefly: its size, what is on it with its footprint and
    /// place, and what is left to do. This is what `daudio board` does.
    Show,
    /// Only what is left to do before the board is its circuit. Exits 1
    /// if anything is.
    Left,
    /// Say what is wrong with the board file itself. Exits 1 if anything is.
    Check,
    /// Start the project's board from its circuit: a footprint for every
    /// part, a pad for each port's wire and for the ground.
    New {
        /// A rectangle for its edge, in millimetres: 60x40
        #[arg(long, value_name = "WxH")]
        size: Option<String>,
    },
    /// Give whatever the circuit has gained since its usual footprint.
    Fill,
    /// Say which footprint something has: `footprint Q5 TO-220`,
    /// `footprint port:in WIRE-2`.
    Footprint {
        /// A part (R1), `port:NAME` or `pad:NAME`.
        what: String,
        /// One of `daudio board footprints`.
        footprint: String,
    },
    /// The board's edge: `outline 60x40` for a rectangle, or its
    /// corners in millimetres, `outline 0,0 60,0 60,30 40,40 0,40`.
    /// With nothing, take the outline away.
    Outline {
        #[arg(value_name = "WxH | X,Y...")]
        shape: Vec<String>,
    },
    /// How many copper layers the board has: 2, 4 or 6.
    Layers { layers: u8 },
    /// A pad for a wire on a net: `pad shield gnd`.
    Pad {
        name: String,
        net: String,
        /// [default: WIRE-1]
        #[arg(long)]
        footprint: Option<String>,
    },
    /// Take off the board a pad for a wire, or something the circuit no
    /// longer has.
    Forget {
        /// A part (R1), `port:NAME` or `pad:NAME`.
        what: String,
    },
    /// Say that something of the circuit is not on the board: a part or
    /// a port that is on the chassis or a panel, each pin wired to a
    /// pad of the board on its net (`off V1 --where "the chassis"`), or
    /// a net that is joined by wire and gets no copper (`off
    /// net:heater`). It needs no footprint and no place, and what is
    /// left asks only a pad for each wire. With nothing named: what is
    /// off the board, and which pad each pin's wire goes to.
    Off {
        /// A part (V1), `port:NAME` or `net:NAME`.
        what: Option<String>,
        /// Where it is, in a few words: "the chassis".
        #[arg(long = "where", value_name = "TEXT")]
        place: Option<String>,
        /// The pad a pin's wire goes to, where its net has more than
        /// one: `--to V1a.p=plate`, `--to p=port:out`.
        #[arg(long, value_name = "PIN=PAD")]
        to: Vec<String>,
    },
    /// Say that a part, a port or a net is on the board after all.
    On {
        /// A part (V1), `port:NAME` or `net:NAME`.
        what: String,
    },
    /// Take off the board everything the circuit no longer has, and the
    /// copper on nets it no longer has.
    Prune,
    /// The footprints there are: the ones that come with the app and the
    /// board's own. With words, those whose name or description has them
    /// all; with one's exact name, its pads.
    Footprints { words: Vec<String> },
    /// Add a footprint of the board's own from a KiCad footprint file
    /// (.kicad_mod). Say where it is from and under what licence.
    Import {
        file: PathBuf,
        /// What to call it here [default: the file's own name for it]
        #[arg(long)]
        name: Option<String>,
        /// Where it came from: a library's name, an address.
        #[arg(long)]
        source: String,
        /// The licence its source gives it under, as it states it.
        #[arg(long)]
        licence: String,
    },
    /// Take one of the board's own footprints away, if nothing uses it.
    Unimport { name: String },
    /// Put something at a place, in millimetres: `place R1 12.7,9`. The
    /// place is where its footprint's middle is. On a stripboard,
    /// `place R1 --hole 3,1` puts its first lead in that hole.
    Place {
        /// A part (R1), `port:NAME` or `pad:NAME`.
        what: String,
        #[arg(value_name = "X,Y", allow_hyphen_values = true)]
        at: Option<String>,
        /// On a stripboard: the hole its first lead goes in, across and
        /// down from 1
        #[arg(long, value_name = "ACROSS,DOWN")]
        hole: Option<String>,
        /// front or back [default: where it is]
        #[arg(long)]
        side: Option<String>,
        /// Degrees, counter-clockwise seen from its side [default: as it is]
        #[arg(long)]
        rot: Option<u16>,
    },
    /// Turn something to so many degrees: `turn R1 90`.
    Turn { what: String, rot: u16 },
    /// Put something on the other side of the board, where it is.
    Flip { what: String },
    /// Move things together: `move 2.54,0 R1 R2 port:in`.
    Move {
        #[arg(value_name = "DX,DY", allow_hyphen_values = true)]
        by: String,
        #[arg(required = true)]
        things: Vec<String>,
    },
    /// Put things in one row or one column: `align row R1 R2 R3`. They
    /// go where the first is, unless --at says where.
    Align {
        /// row (the same height) or column
        along: String,
        #[arg(required = true)]
        things: Vec<String>,
        /// The row's Y or the column's X, in millimetres.
        #[arg(long, value_name = "MM", allow_hyphen_values = true)]
        at: Option<String>,
    },
    /// Keep things where they are when everything is placed.
    Lock {
        #[arg(required = true)]
        things: Vec<String>,
    },
    /// Let locked things be placed again.
    Unlock {
        #[arg(required = true)]
        things: Vec<String>,
    },
    /// Take things' places away.
    Unplace {
        #[arg(required = true)]
        things: Vec<String>,
    },
    /// Place everything that is not locked: controls and lamps on the
    /// back where they come through the enclosure's face, pads for wires
    /// at the edges, the rest on the front in columns in the order of the
    /// stages. A start to work from.
    PlaceAll,
    /// The enclosure the board is for, which gives it its outline:
    /// `enclosure 125B`. `enclosure none` for no enclosure. `enclosure
    /// project` is the project's own box, of any shape: the board takes
    /// the largest room under its top that is inside the walls and
    /// clear of what is on the panels, and the box is told where the
    /// board then sits.
    Enclosure { name: String },
    /// The enclosures there are templates for.
    Enclosures,
    /// Copper between two pads of one net, by a way that is looked for:
    /// `route R1.1 Q1.b`. Or a track along points said, in millimetres:
    /// `route --net in --layer front 2,3 10,3 10,8`.
    Route {
        /// Two pads (R1.1, "port in", "pad gnd"), or points as X,Y.
        #[arg(required = true, value_name = "PAD | X,Y")]
        way: Vec<String>,
        /// The net of a track along points.
        #[arg(long)]
        net: Option<String>,
        /// The layer of a track along points: front, back.
        #[arg(long)]
        layer: Option<String>,
        /// The track's width in millimetres [default: the net's]
        #[arg(long, value_name = "MM")]
        width: Option<String>,
    },
    /// Take a net's tracks and vias away: `unroute in`. `unroute --all`
    /// for every net's.
    Unroute {
        net: Option<String>,
        #[arg(long, conflicts_with = "net")]
        all: bool,
    },
    /// A plated hole that joins every layer, on a net: `via gnd 12,9`.
    Via {
        net: String,
        #[arg(value_name = "X,Y")]
        at: String,
        /// The hole's diameter in millimetres [default: the rules']
        #[arg(long, value_name = "MM")]
        drill: Option<String>,
        /// The copper's diameter in millimetres [default: the rules']
        #[arg(long, value_name = "MM")]
        size: Option<String>,
    },
    /// Pour a layer with a net's copper: `zone gnd back` over the whole
    /// board, or inside corners said, `zone gnd back 0,0 30,0 30,20`.
    Zone {
        net: String,
        layer: String,
        #[arg(value_name = "X,Y")]
        corners: Vec<String>,
    },
    /// Take a net's pour away, on one layer or on all.
    Unzone { net: String, layer: Option<String> },
    /// The width a net's tracks are to have, in millimetres: `width 9V
    /// 0.8`, `width class:supply 0.8`. With no width, the usual again.
    Width {
        /// A net, or `class:signal`, `class:supply`, `class:ground`.
        of: String,
        #[arg(value_name = "MM")]
        width: Option<String>,
    },
    /// What a net is at, where the circuit does not say it, so that
    /// copper is spaced for it: `volts ht 450`, `volts heater 6.3 --ac`
    /// (the root mean square of an alternating voltage, taken by its
    /// peak). With no voltage, nothing is said of the net again.
    Volts {
        net: String,
        #[arg(value_name = "VOLTS", allow_hyphen_values = true)]
        volts: Option<String>,
        /// It alternates about the ground's: VOLTS is its root mean square
        #[arg(long)]
        ac: bool,
    },
    /// A table of the spacing a voltage asks, held beside the tool's own
    /// figures where it asks more: `spacing "the name you know it by"
    /// 50=0.6 150=1.6 300=3.2` is up to so many volts, so many
    /// millimetres. The rows are held as you give them; nothing here
    /// knows the standard. `spacing none` takes the table away.
    Spacing {
        name: String,
        #[arg(value_name = "VOLTS=MM")]
        rows: Vec<String>,
    },
    /// The rules the board is held to. With nothing, the rule sets there
    /// are. `rules jlcpcb` holds it to a maker's; `--also star_ground
    /// --also separation` asks for the optional rules, `--also none`
    /// for none.
    Rules {
        set: Option<String>,
        #[arg(long, value_name = "RULE")]
        also: Vec<String>,
    },
    /// Route every connection that is not made, on the front and the
    /// back. What is on the board stays; what has no way is said.
    RouteAll,
    /// A stripboard. `strips 24x12` makes the board one of 24 holes
    /// across and 12 down; `strips none` a printed board again. With
    /// nothing, the list to build from: the cuts, the links, and the
    /// hole of every lead.
    Strips {
        #[arg(value_name = "ACROSSxDOWN")]
        size: Option<String>,
        /// Which way the strips run: across or down [default: across]
        #[arg(long)]
        run: Option<String>,
    },
    /// Cut the strip at a hole: `cut 5,3`, across and down from 1.
    Cut {
        #[arg(value_name = "ACROSS,DOWN")]
        at: String,
    },
    /// Take a cut away.
    Uncut {
        #[arg(value_name = "ACROSS,DOWN")]
        at: String,
    },
    /// A wire on the parts' side from one hole to another: `link 2,3 2,7`.
    Link { from: String, to: String },
    /// Take a link away.
    Unlink { from: String, to: String },
    /// Lay the whole circuit out on stripboard, with the cuts and
    /// links that make it the circuit, on as small a board as is found.
    /// It replaces every place, cut and link.
    StripAll,
    /// Hold the board to its rules: unrouted and shorted against the
    /// circuit, clearance, widths, holes, the edge, courtyards. Each
    /// thing is said with its place. Ends with a failure if there is
    /// any.
    Faults,
    /// An area nothing is to be placed in, by two opposite corners in
    /// millimetres: `keepout heatsink 20,2 38,9 --why "the heatsink"`.
    /// With no corners, take the keep-out of that name away.
    Keepout {
        name: String,
        #[arg(value_name = "X,Y")]
        corners: Vec<String>,
        /// What it is kept free for.
        #[arg(long)]
        why: Option<String>,
        /// No pour comes into it either: for one kept for voltage, or
        /// for hardware that touches the board.
        #[arg(long, conflicts_with = "pour")]
        no_pour: bool,
        /// A pour may lie in it again.
        #[arg(long)]
        pour: bool,
    },
    /// The net a part's own metal is on: its body, the screws in its
    /// mounting holes, its lugs: `metal RV1 gnd`. With no net, the
    /// chassis's, at the ground's, which is what it is taken to be on
    /// where nothing says. Copper is spaced from it for the voltage
    /// between them.
    Metal { what: String, net: Option<String> },
    /// A hole for a screw or a standoff, by its place and its diameter
    /// in millimetres: `hole 3.5,3.5 3.2 --clear 2`. It is drilled with
    /// the maker's other holes, nothing is placed over it, and no copper
    /// comes nearer than what is kept clear. With no diameter, take the
    /// hole there away.
    Hole {
        #[arg(value_name = "X,Y")]
        at: String,
        #[arg(value_name = "DIAMETER")]
        drill: Option<String>,
        /// Its wall is plated. [default: not]
        #[arg(long, conflicts_with = "bare")]
        plated: bool,
        /// Its wall is not plated, where it was.
        #[arg(long)]
        bare: bool,
        /// How far about its edge no copper is to come, for a screw's
        /// head, a washer or a standoff. [default: what the rules ask]
        #[arg(long, value_name = "MM")]
        clear: Option<String>,
    },
    /// Words printed on a side, by the middle of where they go:
    /// `text 30,4 "REV A" --size 1.5`. With no words, take the ones
    /// there away.
    Text {
        #[arg(value_name = "X,Y")]
        at: String,
        words: Option<String>,
        /// [default: front]
        #[arg(long)]
        side: Option<String>,
        /// The height of a capital. [default: 1]
        #[arg(long, value_name = "MM")]
        size: Option<String>,
        /// Turned by so many degrees, counter-clockwise.
        #[arg(long)]
        rot: Option<u16>,
    },
    /// Write what a maker needs into a directory: Gerber for each layer,
    /// the drill files, where each part goes, the bill of materials with
    /// footprints, a KiCad board file, and the enclosure's drilling
    /// template as a PDF at full size. Run `faults` first.
    ///
    /// Where the board has a pour, the circuit is run at rest first, as
    /// `faults` runs it: the pour is held back from other nets' copper,
    /// from the edge, from screws and from the parts' own metal by what
    /// the voltage between them asks, and the answer says how far.
    Export {
        #[arg(value_name = "DIRECTORY")]
        directory: PathBuf,
        /// Do not run the circuit: a pour is then held back by the
        /// rules' clearance and by the voltages the board says.
        #[arg(long)]
        no_run: bool,
    },
    /// Write a picture of the board, as the pane draws it. With no file
    /// it prints the SVG.
    Render {
        #[arg(long, value_name = "FILE")]
        svg: Option<PathBuf>,
        #[arg(long, value_name = "FILE")]
        png: Option<PathBuf>,
        #[arg(long, value_name = "FILE")]
        pdf: Option<PathBuf>,
        /// Seen from the back: mirrored, as the board is when turned over.
        #[arg(long)]
        back: bool,
        /// Only this layer's copper: front, back, inner1. Give it again
        /// for another. Without it, every layer's.
        #[arg(long, value_name = "NAME")]
        layer: Vec<String>,
        /// The pane's colours instead of dark on white.
        #[arg(long)]
        dark: bool,
        /// Leave out the title block (project, revision, date).
        #[arg(long)]
        no_title: bool,
        /// Lay this over it: `voltages` (each net's at rest, beside a
        /// pad of it), `heat` (each part's watts, the share of its
        /// rating and its temperature beside it, as `daudio heat` finds
        /// them, with the scale's legend) or `classes` (supplies and the
        /// ground in their colours, signals in the ink). May be given
        /// more than once. Voltages and heat run the circuit.
        #[arg(long, value_name = "NAME")]
        overlay: Vec<String>,
        /// Pixels to a millimetre in a PNG.
        #[arg(long, value_name = "PIXELS", default_value_t = 20.0)]
        scale: f64,
    },
}

/// How a picture of a board is wanted.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Wanted<'a> {
    pub back: bool,
    /// Only these layers' copper; every layer's when there is none.
    pub layers: &'a [String],
    pub dark: bool,
    pub title: bool,
    /// What is laid over it; voltages and heat run the circuit.
    pub overlays: Overlays,
}

/// The picture of a project's board: the project and the picture. It is
/// made here from the files; a running backend only says which project
/// is selected.
pub(crate) async fn pictured(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    wanted: Wanted<'_>,
) -> Result<(ProjectPath, Picture), Failure> {
    let (store, project, circuit) = circuit::on_disk(projects, chosen).await?;
    let catalogue = parts::all_of(store.repository())?;
    let view = boards::view(&store.directory(&project), &catalogue)?;
    let names = view.board.layer_names();
    if let Some(unknown) = wanted.layers.iter().find(|layer| !names.contains(layer)) {
        return Err(format!(
            "`{project}`'s board has no layer `{unknown}`; its layers are {}",
            names.join(", ")
        )
        .into());
    }
    let block = wanted.title.then(|| {
        let mut block = render::title_block(&Git::new(), &store, &project, &circuit, None);
        block.lines.insert(
            1,
            (
                "board".to_owned(),
                if wanted.back {
                    "from the back".to_owned()
                } else {
                    "from the front".to_owned()
                },
            ),
        );
        block
    });
    let sheet = Sheet {
        seen: Seen {
            back: wanted.back,
            layers: (!wanted.layers.is_empty()).then_some(wanted.layers),
        },
        palette: if wanted.dark {
            scene::DARK
        } else {
            scene::PAPER
        },
        title: block.as_ref(),
    };
    // Voltages and where it is warm come from a run, as `daudio heat`
    // makes it.
    let mut over = Vec::new();
    let mut marks = None;
    if wanted.overlays.needs_a_run() {
        let ran = crate::heat::ran(projects, Some(&project), false, &[]).await?;
        if wanted.overlays.voltages {
            over = board::scene::readings(&view.board, &circuit, &catalogue, &ran.rest, sheet.seen);
        }
        if wanted.overlays.heat {
            over.extend(board::scene::heat(
                &view.board,
                &circuit,
                &catalogue,
                &ran.marks,
                sheet.seen,
            ));
            marks = Some(ran.marks);
        }
    }
    let picture = board::scene::picture_with(
        &view.board,
        &circuit,
        &catalogue,
        &sheet,
        &over,
        marks.as_ref(),
        wanted.overlays.classes,
    );
    Ok((project, picture))
}

/// A length in millimetres as a command gives it: `60`, `2.54`, `60mm`.
fn length(text: &str) -> Result<i32, Failure> {
    let number = text.trim().trim_end_matches("mm").trim();
    match number.parse::<f64>() {
        Ok(value) if value.is_finite() && value.abs() <= 2000.0 => Ok(mm(value)),
        _ => Err(format!("`{text}` is not a length in millimetres, like 60 or 2.54").into()),
    }
}

/// `60x40` as across and down.
fn size(text: &str) -> Result<Point, Failure> {
    let Some((width, height)) = text.split_once(['x', 'X']) else {
        return Err(
            format!("`{text}` is not a size: across and down in millimetres, 60x40").into(),
        );
    };
    let (width, height) = (length(width)?, length(height)?);
    if width <= 0 || height <= 0 {
        return Err(format!("`{text}` is not a size: both sides are more than nothing").into());
    }
    Ok([width, height])
}

/// `12.7,9` as across and down.
fn point(text: &str) -> Result<Point, Failure> {
    let Some((x, y)) = text.split_once(',') else {
        return Err(
            format!("`{text}` is not a place: across and down in millimetres, 12.7,9").into(),
        );
    };
    Ok([length(x)?, length(y)?])
}

/// The enclosures there are, a line each.
pub(crate) fn enclosures_text() -> String {
    let mut text = String::new();
    for known in board::enclosures() {
        text.push_str(&known.line());
        text.push('\n');
    }
    text.push_str(
        "The board is held by its controls, which are on its back and come through the box's \
         face. Sizes are the usual ones of these boxes; hold yours against them before \
         drilling.\n",
    );
    text
}

/// The rule sets there are, a line each, and the optional rules.
pub(crate) fn rules_text() -> String {
    let mut text = String::new();
    for set in board::rule_sets() {
        text.push_str(&set.line());
        text.push('\n');
    }
    text.push_str(
        "Optional rules: star_ground (each stage's ground has its own way back to the pad of \
         the ground's wire, and the ground is not poured), separation (a supply's track keeps \
         1 mm from a signal's). Route all keeps both where they are asked for before it runs; \
         under a star it leaves each stage's way back to the ground's pad for the hand. The \
         makers' figures are their pages' on the day said: hold a board against the maker's \
         page before ordering.\n",
    );
    text
}

/// What breaks the board's rules, and why the run at rest was not used
/// if it was not.
pub(crate) async fn faults(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    run: bool,
) -> Result<(ProjectPath, Vec<board::Fault>, Option<String>), Failure> {
    let (store, project, circuit) = circuit::on_disk(projects, chosen).await?;
    let catalogue = parts::all_of(store.repository())?;
    let Some((_, board)) = boards::read(&store.directory(&project))? else {
        return Err(
            "the project has no board yet: `daudio board new` starts one from its \
                    circuit"
                .into(),
        );
    };
    let mut point = at_rest(projects, &project, run).await;
    let unswung = match &mut point {
        Ok(rest) => swung(projects, &project, &store.directory(&project), rest).await,
        Err(_) => None,
    };
    let found = board.faults(&circuit, &catalogue, point.as_ref().ok());
    // Whose figures the spacing for voltage is by, and which voltages
    // were taken, where any of it is.
    let spaced = board.spacing_note(&circuit, point.as_ref().ok());
    let said_of_some = !board.rules.volts.is_empty();
    let mut notes: Vec<String> = point
        .err()
        .map(|why| {
            format!(
                "the circuit was not run at rest ({why}): widths are not held to their \
                 currents, nor spacing to the voltage between nets{}",
                if said_of_some {
                    " but for the nets the board says the voltage of"
                } else {
                    ""
                }
            )
        })
        .into_iter()
        .collect();
    notes.extend(unswung.as_deref().map(without_a_swing));
    notes.extend(spaced);
    // A footprint that is held to no maker's sheet breaks no rule, and
    // is said.
    notes.extend(board.unverified());
    let note = (!notes.is_empty()).then(|| notes.join("\nnote: "));
    Ok((project, found, note))
}

/// Writes what a maker needs of a project's board into a directory,
/// which is made if it is not there. The files written, with what each
/// is.
pub(crate) async fn export(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    directory: &Path,
    run: bool,
) -> Result<(ProjectPath, Vec<(String, String)>, Vec<String>), Failure> {
    let (store, project, circuit) = circuit::on_disk(projects, chosen).await?;
    let catalogue = parts::all_of(store.repository())?;
    let Some((_, board)) = boards::read(&store.directory(&project))? else {
        return Err(
            "the project has no board yet: `daudio board new` starts one from its circuit".into(),
        );
    };
    // A pour is held back by voltage, which the run at rest gives: only
    // a board that has one asks for the run.
    let mut rest = None;
    let mut unrun = None;
    if !board.zones.is_empty() {
        match at_rest(projects, &project, run).await {
            Ok(mut point) => {
                swung(projects, &project, &store.directory(&project), &mut point).await;
                rest = Some(point);
            }
            Err(why) => unrun = Some(why),
        }
    }
    let rest = rest.as_ref();
    let name = project.name().unwrap_or("board").to_owned();
    // What is not written, and why: a file of holes where there are
    // none, a name that found no clear room.
    let mut said = board.fabrication_said_at(&circuit, &catalogue, rest);
    if let Some(why) = unrun {
        said.push(format!(
            "the circuit was not run at rest ({why}), so a pour is held back by voltage only \
             where the board says a net's"
        ));
    }
    let mut files: Vec<(String, String, Vec<u8>)> = Vec::new();
    for file in board.fabrication_at(&circuit, &catalogue, rest)? {
        files.push((
            format!("{name}{}", file.ending),
            file.about,
            file.text.into_bytes(),
        ));
    }
    let (_, list) = crate::bom::shown(projects, Some(&project), false).await?;
    files.push((
        format!("{name}-bom.csv"),
        "the bill of materials, with the footprint of each part".to_owned(),
        list.csv_with_footprints(&board.footprint_of()).into_bytes(),
    ));
    files.push((
        format!("{name}.kicad_pcb"),
        "the board for KiCad, to finish it there".to_owned(),
        board.kicad_at(&circuit, &catalogue, rest)?.into_bytes(),
    ));
    // The template only where there is a box to drill.
    if board.enclosure.is_some() {
        // The project's own enclosure where it has one, and what place
        // all gives this circuit in the box where it has none.
        let boxed = daudio_server::enclosure::kept(&store.directory(&project)).ok();
        let template = board.drilling(&circuit, &catalogue, boxed.as_ref())?;
        let sheet = Picture {
            svg: template.svg,
            size: [
                f64::from(board::SHEET[0]) / 1000.0,
                f64::from(board::SHEET[1]) / 1000.0,
            ],
        };
        files.push((
            format!("{name}-drilling.pdf"),
            "the enclosure's drilling template, to print at 100 %".to_owned(),
            render::pdf_full_size(&sheet)?,
        ));
    }
    std::fs::create_dir_all(directory)
        .map_err(|error| format!("{} cannot be made: {error}", directory.display()))?;
    let mut wrote = Vec::new();
    for (file, about, bytes) in files {
        let path = directory.join(&file);
        std::fs::write(&path, bytes)
            .map_err(|error| format!("{} cannot be written: {error}", path.display()))?;
        wrote.push((path.display().to_string(), about));
    }
    Ok((project, wrote, said))
}

/// What was written and what was not, as a command and a tool say it.
pub(crate) fn exported_text(
    project: &ProjectPath,
    wrote: &[(String, String)],
    said: &[String],
) -> String {
    let mut text = format!("{project}: wrote {} files\n", wrote.len());
    for (file, about) in wrote {
        text.push_str(&format!("  {file}: {about}\n"));
    }
    for line in said {
        text.push_str(&format!("  {line}\n"));
    }
    text.push_str(
        "these are what the board is now: hold it to its rules with `daudio board faults` before \
         sending them anywhere\n",
    );
    text
}

/// A hole as the command gives it: across and down, from 1.
fn hole_of(text: &str) -> Result<[u16; 2], Failure> {
    text.split_once(',')
        .and_then(|(across, down)| Some([across.trim().parse().ok()?, down.trim().parse().ok()?]))
        .ok_or_else(|| {
            format!("`{text}` is not a hole: across and down, counted from 1, as 5,3").into()
        })
}

/// The list a stripboard is built from: its cuts, its links and the
/// hole of every lead.
pub(crate) async fn strips_said(
    projects: &Path,
    chosen: Option<&ProjectPath>,
) -> Result<(ProjectPath, String), Failure> {
    let (store, project, circuit) = circuit::on_disk(projects, chosen).await?;
    let catalogue = parts::all_of(store.repository())?;
    let Some((_, board)) = boards::read(&store.directory(&project))? else {
        return Err(
            "the project has no board yet: `daudio board new` starts one from its circuit".into(),
        );
    };
    match board.strips_text(&circuit, &catalogue) {
        Some(text) => Ok((project, text)),
        None => Err(
            "the board is not a stripboard: `daudio board strips 24x12` makes it one, \
             and `daudio board strip-all` lays the circuit out on one"
                .into(),
        ),
    }
}

/// Faults as a command and a tool say them.
pub(crate) fn faults_said(
    project: &ProjectPath,
    found: &[board::Fault],
    note: Option<&str>,
) -> String {
    let mut text = format!("{project}:\n{}", board::faults_text(found));
    if let Some(note) = note {
        text.push_str(&format!("note: {note}\n"));
    }
    text
}

/// The corners of an outline as the command gives them.
pub(crate) fn outline(shape: &[String]) -> Result<Vec<Point>, Failure> {
    match shape {
        [] => Ok(Vec::new()),
        [one] if !one.contains(',') => {
            let [width, height] = size(one)?;
            Ok(vec![[0, 0], [width, 0], [width, height], [0, height]])
        }
        corners => corners
            .iter()
            .map(|corner| {
                let Some((x, y)) = corner.split_once(',') else {
                    return Err(format!(
                        "`{corner}` is not a corner: across and down in millimetres, 60,40"
                    )
                    .into());
                };
                Ok([length(x)?, length(y)?])
            })
            .collect(),
    }
}

/// A footprint of the board's own from a KiCad file, read here.
pub(crate) fn imported(
    file: &Path,
    name: Option<&str>,
    source: &str,
    licence: &str,
) -> Result<Footprint, Failure> {
    let clean = |text: &str| -> String { text.chars().filter(|c| !c.is_control()).collect() };
    let (source, licence) = (clean(source.trim()), clean(licence.trim()));
    if licence.is_empty() || source.is_empty() {
        return Err(
            "say where the footprint is from and its licence, as its source states them: \
             --source and --licence"
                .into(),
        );
    }
    let size = std::fs::metadata(file)
        .map_err(|error| format!("{}: {error}", file.display()))?
        .len();
    if size > 2_000_000 {
        return Err(format!(
            "{} is larger than 2 MB: that is not one footprint",
            file.display()
        )
        .into());
    }
    let text =
        std::fs::read_to_string(file).map_err(|error| format!("{}: {error}", file.display()))?;
    let mut footprint =
        board::from_kicad(&text).map_err(|error| format!("{}: {error}", file.display()))?;
    if let Some(name) = name {
        footprint.name = name.to_owned();
    }
    footprint.source = source;
    footprint.licence = licence;
    Ok(footprint)
}

/// The project's board and what is worked out of it.
pub(crate) async fn shown(
    projects: &Path,
    chosen: Option<&ProjectPath>,
) -> Result<(ProjectPath, View), Failure> {
    let (store, project, _) = circuit::on_disk(projects, chosen).await?;
    let catalogue = parts::all_of(store.repository())?;
    let view = boards::view(&store.directory(&project), &catalogue)?;
    Ok((project, view))
}

/// The project's circuit at rest, for what sizes a part and what looks
/// for a track's way, as `faults` runs it; why not, where it cannot be
/// run or was asked not to be.
async fn at_rest(
    projects: &Path,
    project: &ProjectPath,
    run: bool,
) -> Result<daudio_core::results::OperatingPoint, String> {
    if !run {
        return Err("it was asked not to be".to_owned());
    }
    match sim::analysed(projects, Some(project), Which::Named("op".to_owned())).await {
        Ok(report) => report
            .at_rest()
            .ok_or_else(|| "the analysis `op` did not give the circuit at rest".to_owned()),
        Err(error) => Err(error.to_string()),
    }
}

/// Lays over a run at rest how far each net goes from it under the
/// signal the project keeps for its heat, where it keeps one: copper is
/// spaced for that. Why not, where that run could not be made; with no
/// signal kept there is nothing to run, and the check says so itself.
async fn swung(
    projects: &Path,
    project: &ProjectPath,
    directory: &Path,
    rest: &mut daudio_core::results::OperatingPoint,
) -> Option<String> {
    let analysis = match daudio_server::heat::kept(directory) {
        Ok(kept) => daudio_server::heat::analysis(&kept)?,
        Err(error) => return Some(error.to_string()),
    };
    match sim::analysed(projects, Some(project), Which::Settings(Box::new(analysis))).await {
        Ok(report) => {
            rest.swing = daudio_server::heat::swings(&report);
            None
        }
        Err(error) => Some(error.to_string()),
    }
}

/// What is said where the run under signal could not be made.
fn without_a_swing(why: &str) -> String {
    format!(
        "the circuit was not run under the signal kept for its heat ({why}): spacing is held \
         to where each net rests and to what the board says, not to how far a net swings"
    )
}

/// Starts the project's board. The circuit is run at rest first, unless
/// asked not to be, so that a part with no rating on record is sized by
/// what it must stand.
pub(crate) async fn start(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    size: Option<Point>,
    run: bool,
) -> Result<(ProjectPath, Edited), Failure> {
    let (store, project, _) = circuit::on_disk(projects, chosen).await?;
    let catalogue = parts::all_of(store.repository())?;
    let directory = store.directory(&project);
    if boards::read(&directory)?.is_some() {
        return Err(boards::BoardError::Exists.into());
    }
    let mut rest = at_rest(projects, &project, run).await;
    let unswung = match &mut rest {
        Ok(rest) => swung(projects, &project, &directory, rest).await,
        Err(_) => None,
    };
    let mut made = boards::start_at(&directory, &catalogue, size, rest.as_ref().ok())?;
    if let Err(why) = &rest {
        made.changes.push(boards::without_a_run(why));
    }
    if let Some(why) = &unswung {
        made.changes.push(without_a_swing(why));
    }
    Ok((project, made))
}

/// Changes the project's board, all or none. Where an operation sizes a
/// part or looks for a track's way, the circuit is run at rest first,
/// unless asked not to be: the check holds both to that run.
pub(crate) async fn edit(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    ops: &[BoardOp],
    run: bool,
) -> Result<(ProjectPath, Edited), Failure> {
    let (store, project, _) = circuit::on_disk(projects, chosen).await?;
    let catalogue = parts::all_of(store.repository())?;
    let directory = store.directory(&project);
    if !Board::takes_the_run(ops) || boards::read(&directory)?.is_none() {
        let made = boards::edit(&directory, &catalogue, ops)?;
        return Ok((project, made));
    }
    let mut rest = at_rest(projects, &project, run).await;
    let unswung = match &mut rest {
        Ok(rest) => swung(projects, &project, &directory, rest).await,
        Err(_) => None,
    };
    let mut made = boards::edit_at(&directory, &catalogue, ops, rest.as_ref().ok())?;
    if let Some(why) = &unswung {
        made.changes.push(without_a_swing(why));
    }
    if let Err(why) = &rest {
        made.changes.push(boards::without_a_run(why));
    }
    Ok((project, made))
}

/// What a change did, and what is left.
/// What an `off` or an `on` names: `V1`, `port:HT`, `net:heater`.
fn off_what(text: &str) -> (Option<String>, Option<String>, Option<String>) {
    let text = text.trim();
    if let Some(port) = text.strip_prefix("port:") {
        (None, Some(port.to_owned()), None)
    } else if let Some(net) = text.strip_prefix("net:") {
        (None, None, Some(net.to_owned()))
    } else {
        (Some(text.to_owned()), None, None)
    }
}

pub(crate) fn edited_text(project: &ProjectPath, made: &Edited) -> String {
    let mut text = format!("{project}:\n");
    if made.changes.is_empty() {
        text.push_str("  nothing changed\n");
    }
    for change in &made.changes {
        text.push_str(&format!("  {change}\n"));
    }
    text.push_str(&left_text(&made.view.left));
    text
}

/// The footprints there are for a project's board, or the ones that
/// come with the app where there is no board to ask.
pub(crate) fn footprints_text(own: &[Footprint], words: &[String]) -> Result<String, Failure> {
    let all: Vec<(&Footprint, bool)> = own
        .iter()
        .map(|footprint| (footprint, true))
        .chain(board::shipped().iter().map(|footprint| (footprint, false)))
        .collect();
    // One by its exact name: all of it.
    if let [name] = words
        && let Some((footprint, _)) = all
            .iter()
            .find(|(footprint, _)| footprint.name.eq_ignore_ascii_case(name))
    {
        let mut text = format!("{}\n", footprint.line());
        for pad in &footprint.pads {
            text.push_str(&format!(
                "  pad {}: {} {} by {} at {}, {}{}\n",
                pad.name,
                pad.shape,
                board::said(pad.size[0]).trim_end_matches(" mm"),
                board::said(pad.size[1]),
                board::said(pad.at[0]).trim_end_matches(" mm"),
                board::said(pad.at[1]),
                if pad.drill > 0 {
                    format!(", a hole of {}", board::said(pad.drill))
                } else {
                    ", on the surface".to_owned()
                }
            ));
        }
        for hole in &footprint.holes {
            text.push_str(&format!(
                "  a hole of {} with no copper at {}, {}\n",
                board::said(hole[2]),
                board::said(hole[0]).trim_end_matches(" mm"),
                board::said(hole[1])
            ));
        }
        if let Some(panel) = footprint.panel {
            text.push_str(&format!(
                "  comes through a panel at {}, {}, in a hole of {}{}\n",
                board::said(panel[0]).trim_end_matches(" mm"),
                board::said(panel[1]),
                board::said(panel[2]),
                if footprint.through_board() {
                    ", through the board, behind which it is"
                } else {
                    ""
                }
            ));
        }
        if !footprint.source.is_empty() || !footprint.licence.is_empty() {
            text.push_str(&format!(
                "  from {}, {}\n",
                footprint.source, footprint.licence
            ));
        } else if let Some(held) = board::sheet_of(&footprint.name) {
            text.push_str(&format!(
                "  held to {}'s sheet for {}, read {}: {}\n  {}\n",
                held.whose, held.part, held.day, held.page, held.said
            ));
        } else if let Some(why) = board::unverified(&footprint.name) {
            text.push_str(&format!("  ours and not verified: {why}\n"));
        } else {
            text.push_str("  ours: pads for wires are no part's, and are held to no sheet\n");
        }
        return Ok(text);
    }
    let wanted: Vec<String> = words.iter().map(|word| word.to_lowercase()).collect();
    let found: Vec<String> = all
        .iter()
        .filter(|(footprint, _)| {
            let text = format!("{} {}", footprint.name, footprint.about).to_lowercase();
            wanted.iter().all(|word| text.contains(word))
        })
        .map(|(footprint, own)| {
            format!(
                "{}{}\n",
                footprint.line(),
                if *own { " (the board's own)" } else { "" }
            )
        })
        .collect();
    if found.is_empty() {
        return Err(format!("no footprint has `{}`", words.join(" ")).into());
    }
    Ok(found.concat())
}

pub async fn run(
    command: Option<BoardCommand>,
    target: Target,
    projects: std::io::Result<PathBuf>,
) -> Result<ExitCode, Failure> {
    let projects = projects?;
    let chosen = target.project.as_ref();
    let op = match command.unwrap_or(BoardCommand::Show) {
        BoardCommand::Show => {
            let (project, view) = shown(&projects, chosen).await?;
            if target.json {
                let mut answer = serde_json::to_value(&view)?;
                answer["project"] = json!(project);
                println!("{answer:#}");
            } else {
                print!("{project}:\n{}{}", view.summary, left_text(&view.left));
            }
            return Ok(ExitCode::SUCCESS);
        }
        BoardCommand::Left => {
            let (project, view) = shown(&projects, chosen).await?;
            if target.json {
                println!("{:#}", json!({ "project": project, "left": view.left }));
            } else {
                print!("{project}:\n{}", left_text(&view.left));
            }
            return Ok(if view.left.is_empty() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            });
        }
        BoardCommand::Check => {
            let (project, view) = shown(&projects, chosen).await?;
            if target.json {
                println!(
                    "{:#}",
                    json!({ "project": project, "problems": view.problems })
                );
            } else if view.problems.is_empty() {
                println!("{project}: the board file is sound");
            } else {
                println!("{project}:");
                for problem in &view.problems {
                    println!("  {problem}");
                }
            }
            return Ok(if view.problems.is_empty() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            });
        }
        BoardCommand::New { size: given } => {
            let size = given.as_deref().map(size).transpose()?;
            let (project, made) = start(&projects, chosen, size, !target.no_run).await?;
            if target.json {
                let mut answer = serde_json::to_value(&made)?;
                answer["project"] = json!(project);
                println!("{answer:#}");
            } else {
                print!("{}", edited_text(&project, &made));
            }
            return Ok(ExitCode::SUCCESS);
        }
        BoardCommand::Footprints { words } => {
            // The board's own too, where the project has a board.
            let own = match shown(&projects, chosen).await {
                Ok((_, view)) => view.board.footprints,
                Err(_) => Vec::new(),
            };
            if target.json {
                println!("{:#}", json!({ "own": own, "shipped": board::shipped() }));
            } else {
                print!("{}", footprints_text(&own, &words)?);
            }
            return Ok(ExitCode::SUCCESS);
        }
        BoardCommand::Fill => BoardOp::Fill {},
        BoardCommand::Footprint { what, footprint } => BoardOp::Footprint {
            what: What::parse(&what),
            footprint,
        },
        BoardCommand::Outline { shape } => BoardOp::Outline {
            points: outline(&shape)?,
        },
        BoardCommand::Layers { layers } => BoardOp::Layers { layers },
        BoardCommand::Pad {
            name,
            net,
            footprint,
        } => BoardOp::Pad {
            name,
            net,
            footprint,
        },
        BoardCommand::Forget { what } => BoardOp::Forget {
            what: What::parse(&what),
        },
        BoardCommand::Off {
            what: None,
            place,
            to,
        } => {
            if place.is_some() || !to.is_empty() {
                return Err("say what is off the board: a part (V1), port:NAME or net:NAME".into());
            }
            let (project, view) = shown(&projects, chosen).await?;
            if target.json {
                println!(
                    "{:#}",
                    json!({ "project": project, "off": view.board.off, "wires": view.wires })
                );
            } else if view.off.is_empty() {
                println!("{project}: nothing is said to be off the board");
            } else {
                print!("{project}:\n{}", view.off);
            }
            return Ok(ExitCode::SUCCESS);
        }
        BoardCommand::Off {
            what: Some(what),
            place,
            to,
        } => {
            let (reference, port, net) = off_what(&what);
            let mut pads = std::collections::BTreeMap::new();
            for pair in to {
                let (pin, pad) = pair
                    .split_once('=')
                    .ok_or_else(|| format!("`{pair}` is not PIN=PAD: --to V1a.p=plate"))?;
                pads.insert(pin.trim().to_owned(), pad.trim().to_owned());
            }
            BoardOp::Off {
                reference,
                port,
                net,
                place,
                to: pads,
            }
        }
        BoardCommand::On { what } => {
            let (reference, port, net) = off_what(&what);
            BoardOp::On {
                reference,
                port,
                net,
            }
        }
        BoardCommand::Prune => BoardOp::Prune {},
        BoardCommand::Import {
            file,
            name,
            source,
            licence,
        } => BoardOp::Import {
            footprint: imported(&file, name.as_deref(), &source, &licence)?,
        },
        BoardCommand::Unimport { name } => BoardOp::Unimport { name },
        BoardCommand::Place {
            what,
            at,
            hole,
            side,
            rot,
        } => BoardOp::Place {
            what: What::parse(&what),
            at: at.as_deref().map(point).transpose()?,
            hole: hole.as_deref().map(hole_of).transpose()?,
            side,
            rot,
        },
        BoardCommand::Turn { what, rot } => BoardOp::Turn {
            what: What::parse(&what),
            rot,
        },
        BoardCommand::Flip { what } => BoardOp::Flip {
            what: What::parse(&what),
        },
        BoardCommand::Move { by, things } => BoardOp::Move {
            things,
            by: point(&by)?,
        },
        BoardCommand::Align { along, things, at } => BoardOp::Align {
            things,
            along,
            at: at.as_deref().map(length).transpose()?,
        },
        BoardCommand::Lock { things } => BoardOp::Lock {
            things,
            locked: None,
        },
        BoardCommand::Unlock { things } => BoardOp::Lock {
            things,
            locked: Some(false),
        },
        BoardCommand::Unplace { things } => BoardOp::Unplace { things },
        BoardCommand::PlaceAll => BoardOp::PlaceAll {},
        BoardCommand::Enclosure { name } => BoardOp::Enclosure {
            name: (!name.eq_ignore_ascii_case("none")).then_some(name),
        },
        BoardCommand::Enclosures => {
            if target.json {
                println!("{:#}", json!({ "enclosures": board::enclosures() }));
            } else {
                print!("{}", enclosures_text());
            }
            return Ok(ExitCode::SUCCESS);
        }
        BoardCommand::Route {
            way,
            net,
            layer,
            width,
        } => {
            let width = width.as_deref().map(length).transpose()?;
            if net.is_some() || layer.is_some() || way.iter().all(|word| point(word).is_ok()) {
                BoardOp::Route {
                    from: None,
                    to: None,
                    net,
                    layer,
                    points: Some(
                        way.iter()
                            .map(|word| point(word))
                            .collect::<Result<_, _>>()?,
                    ),
                    width,
                }
            } else {
                let [from, to] = way.as_slice() else {
                    return Err("a route is from one pad to another: `route R1.1 Q1.b`".into());
                };
                BoardOp::Route {
                    from: Some(from.clone()),
                    to: Some(to.clone()),
                    net: None,
                    layer: None,
                    points: None,
                    width,
                }
            }
        }
        BoardCommand::Unroute { net, all } => {
            if net.is_none() && !all {
                return Err("say the net, or --all for every net's tracks and vias".into());
            }
            BoardOp::Unroute { net }
        }
        BoardCommand::Via {
            net,
            at,
            drill,
            size,
        } => BoardOp::Via {
            net,
            at: point(&at)?,
            drill: drill.as_deref().map(length).transpose()?,
            size: size.as_deref().map(length).transpose()?,
        },
        BoardCommand::Zone {
            net,
            layer,
            corners,
        } => BoardOp::Zone {
            net,
            layer,
            outline: if corners.is_empty() {
                None
            } else {
                Some(
                    corners
                        .iter()
                        .map(|corner| point(corner))
                        .collect::<Result<_, _>>()?,
                )
            },
        },
        BoardCommand::Unzone { net, layer } => BoardOp::Unzone { net, layer },
        BoardCommand::Width { of, width } => {
            let width = width.as_deref().map(length).transpose()?;
            match of.strip_prefix("class:") {
                Some(class) => BoardOp::Width {
                    net: None,
                    class: Some(class.to_owned()),
                    width,
                },
                None => BoardOp::Width {
                    net: Some(of),
                    class: None,
                    width,
                },
            }
        }
        BoardCommand::Volts { net, volts, ac } => BoardOp::Volts {
            net,
            ac: volts.as_ref().map(|_| ac),
            volts,
        },
        BoardCommand::Spacing { name, rows } => {
            if name == "none" && rows.is_empty() {
                BoardOp::Spacing {
                    name: None,
                    rows: None,
                }
            } else {
                let mut read = Vec::new();
                for row in &rows {
                    let found = row.split_once('=').and_then(|(volts, distance)| {
                        Some([volts.trim().parse::<i32>().ok()?, length(distance).ok()?])
                    });
                    read.push(found.ok_or_else(|| {
                        format!(
                            "`{row}` is not a row: up to so many volts, so many millimetres, \
                             as `150=1.6`"
                        )
                    })?);
                }
                BoardOp::Spacing {
                    name: Some(name),
                    rows: Some(read),
                }
            }
        }
        BoardCommand::Rules { set, also } => {
            if set.is_none() && also.is_empty() {
                if target.json {
                    println!(
                        "{:#}",
                        json!({ "sets": board::rule_sets(), "optional": board::OPTIONAL_RULES })
                    );
                } else {
                    print!("{}", rules_text());
                }
                return Ok(ExitCode::SUCCESS);
            }
            BoardOp::Rules {
                set,
                also: match also.as_slice() {
                    [] => None,
                    [none] if none == "none" => Some(Vec::new()),
                    _ => Some(also),
                },
            }
        }
        BoardCommand::RouteAll => BoardOp::RouteAll {},
        BoardCommand::Export { directory, no_run } => {
            let (project, wrote, said) = export(&projects, chosen, &directory, !no_run).await?;
            if target.json {
                let files: Vec<_> = wrote
                    .iter()
                    .map(|(file, about)| json!({ "file": file, "about": about }))
                    .collect();
                println!(
                    "{:#}",
                    json!({ "project": project, "files": files, "said": said })
                );
            } else {
                print!("{}", exported_text(&project, &wrote, &said));
            }
            return Ok(ExitCode::SUCCESS);
        }
        BoardCommand::Strips {
            size: None,
            run: None,
        } => {
            let (project, text) = strips_said(&projects, chosen).await?;
            if target.json {
                println!("{:#}", json!({ "project": project, "list": text }));
            } else {
                print!("{project}:\n{text}");
            }
            return Ok(ExitCode::SUCCESS);
        }
        BoardCommand::Strips { size, run } => match size.as_deref() {
            Some("none") if run.is_none() => BoardOp::Strips {
                across: None,
                down: None,
                run: None,
            },
            Some(size) => {
                let holes = size
                    .split_once(['x', 'X'])
                    .and_then(|(across, down)| Some((across.parse().ok()?, down.parse().ok()?)));
                let Some((across, down)) = holes else {
                    return Err(format!(
                        "`{size}` is not a size in holes: across and down, 24x12, or `none`"
                    )
                    .into());
                };
                BoardOp::Strips {
                    across: Some(across),
                    down: Some(down),
                    run,
                }
            }
            None => return Err("say the size with the way the strips run: 24x12".into()),
        },
        BoardCommand::Cut { at } => BoardOp::Cut {
            at: hole_of(&at)?,
            mend: None,
        },
        BoardCommand::Uncut { at } => BoardOp::Cut {
            at: hole_of(&at)?,
            mend: Some(true),
        },
        BoardCommand::Link { from, to } => BoardOp::Link {
            from: hole_of(&from)?,
            to: hole_of(&to)?,
            remove: None,
        },
        BoardCommand::Unlink { from, to } => BoardOp::Link {
            from: hole_of(&from)?,
            to: hole_of(&to)?,
            remove: Some(true),
        },
        BoardCommand::StripAll => BoardOp::StripAll {},
        BoardCommand::Faults => {
            let (project, found, note) = faults(&projects, chosen, !target.no_run).await?;
            if target.json {
                println!(
                    "{:#}",
                    json!({ "project": project, "faults": found, "note": note })
                );
            } else {
                print!("{}", faults_said(&project, &found, note.as_deref()));
            }
            return Ok(if found.is_empty() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            });
        }
        BoardCommand::Metal { what, net } => BoardOp::Metal {
            what: What::parse(&what),
            net,
        },
        BoardCommand::Keepout {
            name,
            corners,
            why,
            no_pour,
            pour,
        } => BoardOp::Keepout {
            no_pour: match (no_pour, pour) {
                (true, _) => Some(true),
                (_, true) => Some(false),
                _ => None,
            },
            name,
            area: match corners.as_slice() {
                [] => None,
                [a, b] => {
                    let (a, b) = (point(a)?, point(b)?);
                    Some([a[0], a[1], b[0], b[1]])
                }
                _ => return Err("an area is two opposite corners: 20,2 38,9".into()),
            },
            why,
        },
        BoardCommand::Hole {
            at,
            drill,
            plated,
            bare,
            clear,
        } => BoardOp::Hole {
            at: point(&at)?,
            drill: drill.as_deref().map(length).transpose()?,
            plated: if plated {
                Some(true)
            } else if bare {
                Some(false)
            } else {
                None
            },
            clear: clear.as_deref().map(length).transpose()?,
        },
        BoardCommand::Text {
            at,
            words,
            side,
            size,
            rot,
        } => BoardOp::Text {
            at: point(&at)?,
            text: words,
            side,
            size: size.as_deref().map(length).transpose()?,
            rot,
        },
        BoardCommand::Render {
            svg,
            png,
            pdf,
            back,
            layer,
            dark,
            no_title,
            overlay,
            scale,
        } => {
            if !(1.0..=200.0).contains(&scale) {
                return Err("--scale is pixels to a millimetre, from 1 to 200".into());
            }
            let wanted = Wanted {
                back,
                layers: &layer,
                dark,
                title: !no_title,
                overlays: Overlays::named("board", &overlay)?,
            };
            let (project, picture) = pictured(&projects, chosen, wanted).await?;
            let mut wrote = Vec::new();
            let mut write = |file: &PathBuf, bytes: &[u8]| -> Result<(), Failure> {
                std::fs::write(file, bytes)
                    .map_err(|error| format!("{} cannot be written: {error}", file.display()))?;
                wrote.push(file.display().to_string());
                Ok(())
            };
            if let Some(file) = &svg {
                write(file, picture.svg.as_bytes())?;
            }
            if let Some(file) = &png {
                write(file, &render::png(&picture, scale, render::LONGEST)?.bytes)?;
            }
            if let Some(file) = &pdf {
                write(file, &render::pdf(&picture)?)?;
            }
            if wrote.is_empty() {
                print!("{}", picture.svg);
            } else if target.json {
                println!("{:#}", json!({ "project": project, "files": wrote }));
            } else {
                for file in &wrote {
                    println!("{project}: wrote {file}");
                }
            }
            return Ok(ExitCode::SUCCESS);
        }
    };
    let (project, made) = edit(&projects, chosen, &[op], !target.no_run).await?;
    if target.json {
        let mut answer = serde_json::to_value(&made)?;
        answer["project"] = json!(project);
        println!("{answer:#}");
    } else {
        print!("{}", edited_text(&project, &made));
    }
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_corners_are_read_in_millimetres() {
        let words = |text: &str| -> Vec<String> { text.split(' ').map(str::to_owned).collect() };
        assert_eq!(
            outline(&words("60x40")).unwrap(),
            [[0, 0], [60_000, 0], [60_000, 40_000], [0, 40_000]]
        );
        assert_eq!(
            outline(&words("0,0 25.4,0 25.4mm,12.7")).unwrap(),
            [[0, 0], [25_400, 0], [25_400, 12_700]]
        );
        assert_eq!(outline(&[]).unwrap(), Vec::<Point>::new());
        for (given, said) in [
            ("60", "`60` is not a size"),
            ("60x", "is not a length in millimetres"),
            ("0x40", "both sides are more than nothing"),
            ("0,0 60 60,40", "`60` is not a corner"),
            ("0,0 60,far 60,40", "`far` is not a length"),
        ] {
            let refused = outline(&words(given)).unwrap_err().to_string();
            assert!(refused.contains(said), "{given}: {refused}");
        }
    }

    #[test]
    fn footprints_are_listed_found_by_words_and_shown_by_name() {
        let all = footprints_text(&[], &[]).unwrap();
        assert!(all.lines().count() >= 50);
        assert!(
            all.contains(
                "DIP-8: 8 pads, 9.72 by 10.66 mm; a dual in-line package, or its socket\n"
            ),
            "{all}"
        );
        let tubes = footprints_text(&[], &["tube".to_owned(), "socket".to_owned()]).unwrap();
        assert_eq!(tubes.lines().count(), 2, "{tubes}");
        let one = footprints_text(&[], &["to-92".to_owned()]).unwrap();
        assert!(one.starts_with("TO-92: 3 pads, "), "{one}");
        assert!(
            one.contains("  pad 2: round 1.6 by 1.6 mm at 0, 0 mm, a hole of 0.9 mm\n"),
            "{one}"
        );
        // The sheet it is held to, or that it has none.
        assert!(
            one.contains(
                "  held to onsemi's sheet for TO-92 (TO-226), case 29-11, with its leads bent, \
                 read 2026-12-29: https://www.onsemi.com/pdf/datasheet/2n3903-d.pdf\n"
            ),
            "{one}"
        );
        let none = footprints_text(&[], &["do-7".to_owned()]).unwrap();
        assert!(none.contains("  ours and not verified: "), "{none}");
        let wire = footprints_text(&[], &["wire-1".to_owned()]).unwrap();
        assert!(
            wire.contains("  ours: pads for wires are no part's"),
            "{wire}"
        );
        // A part behind the board: its holes in the board, and where it
        // comes through a panel.
        let behind = footprints_text(&[], &["pot-16-30".to_owned()]).unwrap();
        assert!(
            behind.contains(
                "  a hole of 7.5 mm with no copper at 0, -10.9 mm\n  \
                 a hole of 3 mm with no copper at 7.5, -10.9 mm\n  \
                 comes through a panel at 0, -10.9 mm, in a hole of 7.5 mm, through the board, \
                 behind which it is\n"
            ),
            "{behind}"
        );
        assert_eq!(
            footprints_text(&[], &["flux".to_owned()])
                .unwrap_err()
                .to_string(),
            "no footprint has `flux`"
        );
    }
}
