//! `daudio enclosure`: the box a project's circuit lives in, what comes
//! through its panels, what is left to do and wrong with it, and the
//! drawings it is made from.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, Subcommand};
use daudio_core::ProjectPath;
use daudio_core::board::mm;
use daudio_core::enclosure::shade::Look;
use daudio_core::enclosure::{Check, Enclosure, EnclosureOp};
use daudio_core::scene::Picture;
use daudio_core::view::Overlays;
use daudio_server::enclosure;
use daudio_server::parts;
use daudio_server::render;
use serde_json::json;

use crate::circuit;

type Failure = Box<dyn std::error::Error>;

/// What an enclosure is and how it is read, for the command's help and
/// the tools'.
pub(crate) const ABOUT: &str = "An enclosure is the box the circuit lives in, kept in the \
    project's enclosure.json. It is a standard die-cast box by name (1590A, 1590B, 125B, \
    1590BB) or one of your own size: `folded` (a tray folded from one sheet, open underneath: \
    an amplifier's chassis), `extrusion` (closed round, with a front and a back panel) or \
    `cabinet` (six boards). Its size is across, from back to front, and high. Its panels are \
    top, bottom, front, back, left and right, each seen from outside (the top with its back \
    edge up, the sides with the top's edge up), and a place on one is from its top left corner \
    as seen. A pedal's face is its top and its jacks' end its back. What comes through a panel \
    is a thing of the circuit (a potentiometer or a switch by its reference, an input or \
    output or supply by its port's name, a tube, an LED) or a thing of its own with a kind: \
    control, switch, jack, socket, footswitch, lamp, tube_noval, tube_octal, mains, fuse, bond \
    (an earth stud), mount, vent, hole, cutout, transformer (four bolts on the mounting \
    centres its size gives, from its maker's drawing). Each kind has a usual hole and a usual size \
    behind the panel, which are not any maker's: measure the part in hand before drilling, and \
    say `drill`, `body` and `behind` where it differs. Place-all puts everything of the \
    circuit that is not yet placed where such a build usually has it, and moves nothing. The \
    material is a part of the catalogue of kind `material` (`daudio parts search --kind \
    material`): its `density` gives the weight, `cost_per_kg` with `cost_currency` the \
    material's cost where its record states them, and `conducts` whether the box screens. \
    What is checked: everything of the circuit is through a panel; nothing is too near an \
    edge, in another's way behind the panels or in the board's; the board fits inside the \
    walls with its parts above the floor; a box that does not conduct screens nothing, and an \
    input in one hums; a metal box is joined to ground; and a circuit with a supply over 60 V \
    is taken to be fed from the mains (say otherwise with `mains`), which wants an inlet, a \
    fuse and, in metal, an earth stud. The box and what is on its panels are lines of the bill \
    of materials. Lengths are millimetres in the command and micrometres in a change written \
    as JSON.";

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
pub enum EnclosureCommand {
    /// Print the box, what is on its panels, and what is left to do and
    /// wrong. This is what `daudio enclosure` alone does.
    #[command(after_help = ABOUT)]
    Show {
        /// A change to try without keeping it, as `enclosure_edit` takes
        /// them: '{"op": "material", "id": "PLYWOOD-BIRCH"}'. May be
        /// given more than once.
        #[arg(long = "try", value_name = "JSON")]
        tries: Vec<String>,
    },
    /// Choose a standard die-cast box: 1590A, 1590B, 125B, 1590BB,
    /// 1590XX, 1590DD.
    Box { name: String },
    /// What is known of the standard boxes, or of one, and where from:
    /// each figure is read from its maker's drawing, which is named with
    /// the day it was read; what the drawing does not state is listed as
    /// not known. Needs no project and no backend.
    Boxes { name: Option<String> },
    /// What is known of each kind of thing that goes through a panel, or
    /// of one, and where from: the hole, its screws, what it takes
    /// behind the panel and outside it, the maker's sheet a figure was
    /// read from with the day, which figures are ours, and what the
    /// sheet does not state. Needs no project and no backend.
    Kinds { name: Option<String> },
    /// The knobs there are for a control and the shafts a control can
    /// have: each knob's size and hole, which shafts it goes on, the
    /// maker's catalogue its figures were read from with the day, and
    /// which figures are ours. Needs no project and no backend.
    Hardware,
    /// Size a box of one's own.
    Shape {
        /// folded, extrusion or cabinet
        kind: String,
        /// Across, from back to front, and high, in millimetres:
        /// 430x200x60
        #[arg(value_name = "WxDxH")]
        size: String,
        /// How thick its sheet, wall or boards are, in millimetres.
        #[arg(long, value_name = "MM")]
        thickness: f64,
    },
    /// What it is made of: a material of the catalogue, and its finish
    /// (bare, painted, powder, anodised, varnished). With neither, none.
    Material {
        #[arg(value_name = "ID")]
        id: Option<String>,
        #[arg(long)]
        finish: Option<String>,
    },
    /// Whether it is fed from the mains: yes, no, or auto for what the
    /// circuit's supplies say.
    Mains {
        #[arg(value_parser = ["yes", "no", "auto"])]
        powered: String,
    },
    /// Where the board sits under the top: its corner from the top's
    /// left and back edges. With --none, not said.
    Board {
        #[arg(value_name = "X,Y", required_unless_present = "none")]
        at: Option<String>,
        /// How far under the top's inside its near face is [default: 11]
        #[arg(long, value_name = "MM")]
        under: Option<f64>,
        /// How far its tallest part stands from it [default: 12]
        #[arg(long, value_name = "MM")]
        tall: Option<f64>,
        #[arg(long, conflicts_with_all = ["at", "under", "tall"])]
        none: bool,
    },
    /// Put something through a panel, or move what is there.
    Place {
        /// A control, port, tube or LED of the circuit, or a name of
        /// its own with --kind.
        what: String,
        /// top, bottom, front, back, left or right
        panel: String,
        /// Its middle, from the panel's left and top as it is seen from
        /// outside, in millimetres.
        #[arg(value_name = "X,Y")]
        at: String,
        #[arg(long)]
        kind: Option<String>,
        /// The hole's diameter, where it is not its kind's.
        #[arg(long, value_name = "MM")]
        drill: Option<f64>,
        /// A cut-out's width and height, or the area a vent's holes are
        /// spread over: 60x30
        #[arg(long, value_name = "WxH")]
        size: Option<String>,
        /// How far apart a vent's holes are.
        #[arg(long, value_name = "MM")]
        pitch: Option<f64>,
        /// How wide it is behind the panel.
        #[arg(long, value_name = "MM")]
        body: Option<f64>,
        /// How far it reaches in behind the panel.
        #[arg(long, value_name = "MM")]
        behind: Option<f64>,
    },
    /// Place everything of the circuit that is not placed yet.
    PlaceAll,
    /// Put the board and everything place-all places back where place-all puts them for the
    /// box as it is now, leaving the rest: for an enclosure made for other figures of its box.
    Refit,
    /// Take something off its panel.
    Remove { what: String },
    /// How a thing looks where it stands out of its panel (the knob of a
    /// control, the lever of a switch, the lens of a lamp), or without
    /// WHAT the box itself: `none` is the usual again.
    ///
    /// What the box is made of is `material`. The colours and the gloss
    /// are for the look of the shaded picture and the chassis pane;
    /// nothing is weighed, priced or checked by them.
    Finish {
        /// What is placed: RV1, lamp, footswitch. Without it, the box.
        what: Option<String>,
        /// As #rrggbb
        #[arg(long, value_name = "COLOUR")]
        colour: Option<String>,
        /// What the piece is made of: plastic, metal
        #[arg(long, value_name = "NAME")]
        made_of: Option<String>,
        /// How much it shines: matte, satin, gloss
        #[arg(long, value_name = "NAME")]
        gloss: Option<String>,
    },
    /// The knob on a control's shaft, one of `daudio enclosure
    /// hardware`: `none` is the plain one again.
    ///
    /// A knob that does not go on the control's shaft is refused, with
    /// why. What it takes of the panel as it is turned is checked like
    /// any other thing: a knob in its neighbour's way is said by `show`.
    /// It is drawn in the shaded picture and the STL and STEP files, and
    /// is a line of the bill of materials.
    Knob {
        /// The control: RV1
        what: String,
        /// The knob: davies-1900, chicken-head, none
        knob: Option<String>,
        /// The control's shaft: round-6, flat-6, knurled-6, round-6.35
        #[arg(long, value_name = "NAME")]
        shaft: Option<String>,
        /// The knob's colour, as #rrggbb: the same as `finish` gives it
        #[arg(long, value_name = "COLOUR")]
        colour: Option<String>,
    },
    /// Write words on a panel: the middle of their baseline.
    Legend {
        panel: String,
        #[arg(value_name = "X,Y")]
        at: String,
        text: String,
        /// How tall the letters are [default: 3]
        #[arg(long, value_name = "MM")]
        height: Option<f64>,
    },
    /// Take words off a panel.
    Unlegend { panel: String, text: String },
    /// The artwork printed on the box: words, scales round the
    /// controls, lines, shapes and graphics, each mark with a name of
    /// its own. Without a command, what there is.
    Art {
        #[command(subcommand)]
        command: Option<ArtCommand>,
    },
    /// Write the drawings the box is made from into a directory: each
    /// panel's drilling template as a PDF at full size, the legends and
    /// the artwork, for a box cut from sheet or board its flat pattern
    /// as SVG and DXF, and the box as solids (STL and STEP).
    Export {
        #[arg(value_name = "DIRECTORY")]
        directory: PathBuf,
        /// How the artwork is put on the box: uv (a white layer under
        /// the colour), waterslide, waterslide-mirrored, etch or screen
        /// (a film for each ink).
        #[arg(long, value_name = "PROCESS", default_value = "uv")]
        art: String,
    },
    /// Turn the enclosure in the pane: show it as a shaded solid, seen
    /// the way you say. With nothing said, the three-quarter look. The
    /// pane goes to the enclosure if it is showing something else.
    View {
        /// Where it is seen from: three-quarter, top, bottom, front,
        /// back, left, right, or degrees round the box and up over it,
        /// as `-35,35`.
        #[arg(long, value_name = "LOOK", allow_hyphen_values = true)]
        orbit: Option<String>,
        /// Lift the lid off this far.
        #[arg(long, value_name = "MM")]
        apart: Option<f64>,
        /// Lift the lid off 30 mm.
        #[arg(long)]
        explode: bool,
        /// Cut it open: what is further along x (across), y (from the
        /// back) or z (down from the face) is left out, as `x=30`.
        #[arg(long, value_name = "AXIS=MM")]
        section: Option<String>,
        /// See through its walls.
        #[arg(long)]
        ghost: bool,
    },
    /// Draw the enclosure as the pane shows it, to a file: its panels
    /// side by side, each as it is seen from outside, or the box itself.
    /// With no file, the SVG is printed.
    Render {
        #[arg(long, value_name = "FILE")]
        svg: Option<PathBuf>,
        #[arg(long, value_name = "FILE")]
        png: Option<PathBuf>,
        #[arg(long, value_name = "FILE")]
        pdf: Option<PathBuf>,
        /// The box from in front and above, and not its panels laid flat.
        #[arg(long)]
        solid: bool,
        /// The box as a shaded model with what is on it, into the PNG:
        /// its walls as thick as they are and its holes through them.
        #[arg(long)]
        shaded: bool,
        /// Where a shaded model is seen from: three-quarter, top, bottom,
        /// front, back, left, right, or degrees round the box and up over
        /// it, as `-35,35`.
        #[arg(long, value_name = "LOOK", allow_hyphen_values = true)]
        orbit: Option<String>,
        /// A shaded model with its lid lifted off this far.
        #[arg(long, value_name = "MM")]
        apart: Option<f64>,
        /// A shaded model cut open: what is further along x (across), y
        /// (from the back) or z (down from the face) is left out, as
        /// `x=30`.
        #[arg(long, value_name = "AXIS=MM")]
        section: Option<String>,
        /// A shaded model's walls seen through.
        #[arg(long)]
        ghost: bool,
        /// A shaded picture's size in pixels.
        #[arg(long, value_name = "WxH", default_value = "1200x900")]
        pixels: String,
        /// How far the box is turned, in degrees: at 0 its front faces
        /// you, at 90 its left side.
        #[arg(
            long,
            value_name = "DEGREES",
            default_value_t = 30,
            allow_negative_numbers = true
        )]
        turn: i32,
        /// Lay this over it: `heat` (how warm the outside and the air
        /// inside get, each part's heat and what takes it away, as
        /// `daudio heat` finds it, with the scale's legend). This runs
        /// the circuit.
        #[arg(long, value_name = "NAME")]
        overlay: Vec<String>,
        /// The canvas's colours instead of dark on white.
        #[arg(long)]
        dark: bool,
        /// Leave out the title block (project, revision, date).
        #[arg(long)]
        no_title: bool,
        /// Pixels to a millimetre in a PNG.
        #[arg(long, value_name = "PIXELS", default_value_t = 8.0)]
        scale: f64,
    },
}

/// How a picture of an enclosure is wanted.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Wanted {
    pub solid: bool,
    pub turn: i32,
    pub dark: bool,
    pub title: bool,
    pub overlays: Overlays,
}

/// The picture of a project's enclosure: the project and the picture.
pub(crate) async fn pictured(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    wanted: Wanted,
) -> Result<(ProjectPath, Picture), Failure> {
    use daudio_core::enclosure::scene::{Seen, Sheet, heat, picture};
    if !(-3600..=3600).contains(&wanted.turn) {
        return Err("a turn is degrees, a whole number".into());
    }
    let (store, project, circuit) = circuit::on_disk(projects, chosen).await?;
    let catalogue = parts::all_of(store.repository())?;
    let found = enclosure::kept(&store.directory(&project))?;
    if found
        .shape
        .as_ref()
        .and_then(|shape| shape.size())
        .is_none()
    {
        return Err(format!(
            "`{project}` has no box of a known size yet: `daudio enclosure box 125B` gives it one"
        )
        .into());
    }
    let seen = Seen {
        solid: wanted.solid,
        turn: wanted.turn,
    };
    let block = wanted.title.then(|| {
        let mut block = render::title_block(
            &daudio_server::git::Git::new(),
            &store,
            &project,
            &circuit,
            None,
        );
        block.lines.insert(
            1,
            (
                "enclosure".to_owned(),
                if wanted.solid {
                    format!("the box, turned {} degrees", wanted.turn.rem_euclid(360))
                } else {
                    "its panels, each seen from outside".to_owned()
                },
            ),
        );
        block
    });
    let mut over = Vec::new();
    if wanted.overlays.heat {
        let ran = crate::heat::ran(projects, Some(&project), false, &[]).await?;
        if let Some(thermal) = &ran.thermal {
            let board = enclosure::board(&store.directory(&project));
            over = heat(&found, board.as_ref(), thermal, &ran.marks, seen);
            // A file has only itself: the legend goes under the marks.
            let laid: Vec<&daudio_core::scene::Item> = over.iter().collect();
            if let Some(first) = laid.first() {
                let (_, legend) =
                    daudio_core::mark::in_view(&ran.marks, "box", first.bounds, &laid, 3.0);
                over.push(legend);
            }
        }
    }
    // The board where it sits, unless the heat has drawn it already.
    if !over.iter().any(|item| item.key == "heat:board") {
        let board = enclosure::board(&store.directory(&project));
        over.extend(daudio_core::enclosure::scene::board_under(
            &found,
            board.as_ref(),
            seen,
        ));
    }
    let sheet = Sheet {
        seen,
        palette: if wanted.dark {
            daudio_core::scene::DARK
        } else {
            daudio_core::scene::PAPER
        },
        title: block.as_ref(),
    };
    Ok((
        project,
        picture(&found, &circuit, &catalogue, &sheet, &over),
    ))
}

/// A change to the artwork. Lengths are millimetres; a place on a panel
/// is from its top left corner as it is seen from outside.
#[derive(Debug, Subcommand)]
pub enum ArtCommand {
    /// Words: the foot of their line, at its middle unless `--align`.
    Text {
        id: String,
        panel: String,
        #[arg(value_name = "X,Y", allow_hyphen_values = true)]
        at: String,
        text: String,
        /// How tall the letters are [default: 3]
        #[arg(long, value_name = "MM")]
        height: Option<f64>,
        /// left, middle or right [default: middle]
        #[arg(long)]
        align: Option<String>,
        /// Turned clockwise, in degrees.
        #[arg(long, value_name = "DEGREES", allow_hyphen_values = true)]
        turn: Option<i32>,
        /// The lettering: sans, the computer's own, or deco, ours and
        /// drawn as strokes [default: sans]
        #[arg(long)]
        font: Option<String>,
        #[arg(long, value_name = "COLOUR")]
        colour: Option<String>,
    },
    /// A pattern over a whole panel, under everything else on it:
    /// stripes, waves, chevrons, diamonds, dots or noise.
    Pattern {
        id: String,
        panel: String,
        pattern: String,
        /// How far its lines or dots are apart [default: 5]
        #[arg(long, value_name = "MM")]
        pitch: Option<f64>,
        /// How wide they are [default: 0.5]
        #[arg(long, value_name = "MM")]
        weight: Option<f64>,
        /// Turned clockwise, in degrees.
        #[arg(long, value_name = "DEGREES", allow_hyphen_values = true)]
        turn: Option<i32>,
        /// Makes what is drawn by chance the same every time: where
        /// each wave begins, where noise falls.
        #[arg(long)]
        seed: Option<u32>,
        /// Keep this far from everything on the panel and every other
        /// mark; without it the pattern runs under them.
        #[arg(long, value_name = "MM")]
        clear: Option<f64>,
        #[arg(long, value_name = "COLOUR")]
        colour: Option<String>,
    },
    /// A whole panel going from one colour to another, down the panel
    /// or turned; under everything else on it.
    Gradient {
        id: String,
        panel: String,
        #[arg(value_name = "FROM")]
        colour: String,
        to: String,
        #[arg(long, value_name = "DEGREES", allow_hyphen_values = true)]
        turn: Option<i32>,
    },
    /// A colour by a name, to say afterwards wherever a colour is
    /// asked. Given again, everything that was the old colour is the
    /// new; `none` forgets the name. With nothing, the palette.
    Palette {
        name: Option<String>,
        #[arg(value_name = "#RRGGBB")]
        colour: Option<String>,
    },
    /// Which marks lie over which: a mark to the front, to the back, up
    /// or down.
    Order { id: String, to: String },
    /// Keep the artwork as it is under a name.
    Keep { name: String },
    /// Make a kept artwork the box's.
    Take { name: String },
    /// Forget a kept artwork.
    Drop { name: String },
    /// How one kept artwork differs from another, or from the box's
    /// own, and what the check says of each.
    Compare { one: String, other: Option<String> },
    /// What of the artwork each way of putting it on a box can make.
    Suits,
    /// A painting over a whole panel, under everything else on it: an
    /// SVG somebody drew, its shapes with their own colours and its
    /// groups with an `id` as parts to work on. Given again under the
    /// same name, it is replaced whole.
    Painting {
        id: String,
        panel: String,
        #[arg(value_name = "FILE.svg")]
        file: PathBuf,
    },
    /// One painting over several panels at once, the box unfolded about
    /// its top: paintings called ID-PANEL.
    Wrap {
        id: String,
        #[arg(value_name = "FILE.svg")]
        file: PathBuf,
        /// The panels it wraps [default: top,front,back,left,right]
        #[arg(long, value_name = "PANELS", value_delimiter = ',')]
        over: Vec<String>,
    },
    /// Work on one part of a painting: move it, change its colours,
    /// draw it again from a file, put it in front of or behind the
    /// other parts, or take it out. With nothing said, the painting's
    /// parts.
    Part {
        id: String,
        part: Option<String>,
        /// So far across and down on the panel.
        #[arg(long = "move", value_name = "DX,DY", allow_hyphen_values = true)]
        by: Option<String>,
        /// A colour it has and the one it gets, or `all` for whatever
        /// it has: --recolour '#ff0000=#c01030'. May be given more than
        /// once.
        #[arg(long, value_name = "FROM=TO")]
        recolour: Vec<String>,
        /// The part drawn again: every shape of this file, on the
        /// painting's own sheet.
        #[arg(long, value_name = "FILE.svg")]
        redraw: Option<PathBuf>,
        /// front or back, among the painting's parts.
        #[arg(long)]
        to: Option<String>,
        #[arg(long)]
        remove: bool,
    },
    /// A picture of pixels (a PNG or a JPEG) as a layer: over the whole
    /// panel, or with --at and --size its middle and how large. It is
    /// kept in the project's art/.
    Image {
        id: String,
        panel: String,
        file: PathBuf,
        #[arg(
            long,
            value_name = "X,Y",
            allow_hyphen_values = true,
            requires = "size"
        )]
        at: Option<String>,
        #[arg(long, value_name = "WxH", requires = "at")]
        size: Option<String>,
    },
    /// Ask an image model for pictures for a panel, or with --wrap for
    /// the whole box unfolded, and keep them as candidates: on no panel
    /// until one is chosen. Asks only a provider whose key is in the
    /// environment, and says first what goes where.
    #[command(after_help = crate::generate::ABOUT)]
    Generate {
        /// The panel the picture is for.
        #[arg(required_unless_present_any = ["wrap", "more"], conflicts_with = "wrap")]
        panel: Option<String>,
        /// One picture for the box unfolded about its top, cut into a
        /// picture for each of these panels [default:
        /// top,front,back,left,right, those the box has]
        #[arg(long, value_name = "PANELS", value_delimiter = ',', num_args = 0..)]
        wrap: Option<Vec<String>>,
        /// What the picture is of, in place of the kept brief's words.
        #[arg(long)]
        prompt: Option<String>,
        /// Send the prompt as it is, with nothing of the box round it.
        #[arg(long, requires = "prompt")]
        exact: bool,
        /// Who is asked: openai, bfl or both [default: the settings',
        /// else the first that has a key]
        #[arg(long, value_parser = crate::generate::By::named)]
        by: Option<crate::generate::By>,
        /// How many pictures of each provider, from 1 to 4.
        #[arg(long, short = 'n', default_value_t = 1)]
        count: u32,
        /// Pixels to an inch of what it is for, from 50 to 600
        /// [default: 300, what a print is taken to want]
        #[arg(long, value_name = "PIXELS")]
        ppi: Option<f64>,
        /// A picture to send with the prompt, which what is made is to
        /// be recognisably close to; --prompt then says what may differ.
        /// Its pixels go, written again as a PNG, and nothing else of
        /// the file.
        #[arg(long, value_name = "FILE")]
        like: Option<PathBuf>,
        /// More like a candidate: that candidate's picture goes with
        /// the prompt, for its panel, and what is made is to keep its
        /// composition and colours; --prompt says what may differ.
        #[arg(long, value_name = "ID", conflicts_with_all = ["like", "like_artwork", "wrap", "exact"])]
        more: Option<String>,
        /// Like the panel's artwork as it is: a drawing of it goes with
        /// the prompt.
        #[arg(long, conflicts_with_all = ["like", "wrap"])]
        like_artwork: bool,
        /// Say what would be sent where, and send nothing.
        #[arg(long)]
        dry: bool,
    },
    /// The image models that can be asked, their sizes, and which
    /// provider has a key.
    Models,
    /// The candidates: each with who made it, when, how fine it is on
    /// its panel, and whether it is the one on the box.
    Candidates,
    /// Look at one candidate as it would be on the box, into a PNG: its
    /// panel with what is on the panel drawn over, or with --shaded the
    /// box as it would stand.
    Candidate {
        id: String,
        #[arg(long, value_name = "FILE")]
        png: PathBuf,
        /// Which panel of one that wraps [default: its first]
        #[arg(long)]
        panel: Option<String>,
        #[arg(long)]
        shaded: bool,
    },
    /// Make a candidate the picture of its panel, in place of the one
    /// chosen before; with --back, take the chosen one off again.
    Choose {
        id: String,
        #[arg(long)]
        back: bool,
    },
    /// Forget candidates. One that is on the box stays on it.
    Discard {
        #[arg(required = true)]
        ids: Vec<String>,
    },
    /// What was asked for, kept with the design: the words, the
    /// subject, the mood, and the family of colour that is to take most
    /// of what is seen. `none` forgets one; with nothing, the brief.
    Brief {
        #[arg(long)]
        said: Option<String>,
        #[arg(long)]
        subject: Option<String>,
        #[arg(long)]
        mood: Option<String>,
        #[arg(long, value_name = "FAMILY")]
        dominant: Option<String>,
    },
    /// Draw the artwork and measure it: how much of what is seen each
    /// family of colour takes, whether the brief's dominant one does
    /// take most, and which words cannot be read on a painting.
    Measure,
    /// The families of colour, and the rule a colour is of one by.
    Families,
    /// A panel as its designer looks at it, into a PNG: the artwork at
    /// full size with what is on the panel drawn over it.
    Look {
        panel: String,
        #[arg(long, value_name = "FILE")]
        png: PathBuf,
    },
    /// Ticks round a control from one end of its travel to the other,
    /// called `scale-WHAT` unless `--id`.
    Scale {
        what: String,
        #[arg(long)]
        id: Option<String>,
        /// Where the ticks begin, from the control's middle [default: 8.5]
        #[arg(long, value_name = "MM")]
        radius: Option<f64>,
        /// How many ticks, both ends counted [default: 11]
        #[arg(long)]
        ticks: Option<u32>,
        /// What is written at the low end, and at the high end.
        #[arg(long)]
        from: Option<String>,
        #[arg(long)]
        to: Option<String>,
        #[arg(long, value_name = "COLOUR")]
        colour: Option<String>,
    },
    /// A line from one place to another.
    Line {
        id: String,
        panel: String,
        #[arg(value_name = "X,Y", allow_hyphen_values = true)]
        from: String,
        #[arg(value_name = "X,Y", allow_hyphen_values = true)]
        to: String,
        /// How wide [default: 0.3]
        #[arg(long, value_name = "MM")]
        width: Option<f64>,
        #[arg(long, value_name = "COLOUR")]
        colour: Option<String>,
    },
    /// A rectangle by its middle and its size: filled, or with `--width`
    /// an outline.
    Rect {
        id: String,
        panel: String,
        #[arg(value_name = "X,Y", allow_hyphen_values = true)]
        at: String,
        #[arg(value_name = "WxH")]
        size: String,
        #[arg(long, value_name = "MM")]
        width: Option<f64>,
        #[arg(long, value_name = "COLOUR")]
        colour: Option<String>,
    },
    /// A circle: filled, or with `--width` an outline.
    Circle {
        id: String,
        panel: String,
        #[arg(value_name = "X,Y", allow_hyphen_values = true)]
        at: String,
        #[arg(value_name = "RADIUS")]
        radius: f64,
        #[arg(long, value_name = "MM")]
        width: Option<f64>,
        #[arg(long, value_name = "COLOUR")]
        colour: Option<String>,
    },
    /// The shapes of an SVG file, in one colour: only its paths are
    /// taken, and nothing in the file is followed. With only a width,
    /// as tall as the file's proportions make it.
    Graphic {
        id: String,
        panel: String,
        #[arg(value_name = "X,Y", allow_hyphen_values = true)]
        at: String,
        #[arg(value_name = "W[xH]")]
        size: String,
        #[arg(value_name = "FILE.svg")]
        file: PathBuf,
        #[arg(long, value_name = "COLOUR")]
        colour: Option<String>,
        /// It is a picture that may be cut: see `art cut`.
        #[arg(long)]
        may_be_cut: bool,
    },
    /// Say of marks that each is a picture that may be cut: one meant
    /// to run off its panel or to lie partly under a knob, a nut or a
    /// washer. It is cut at the panel's edge wherever it is drawn, and
    /// the check says what of it is cut off or hidden in place of
    /// calling that a fault; nothing of it left to see is still one.
    /// Only a graphic, or a rectangle or a circle that is filled. With
    /// --not it is to be whole again.
    Cut {
        #[arg(required = true)]
        ids: Vec<String>,
        #[arg(long)]
        not: bool,
    },
    /// Move marks by so much, across and down.
    Move {
        #[arg(value_name = "DX,DY", allow_hyphen_values = true)]
        by: String,
        #[arg(required = true)]
        ids: Vec<String>,
    },
    /// Line marks up: by their left, centre or right, or their top,
    /// middle or bottom.
    Align {
        edge: String,
        #[arg(required = true)]
        ids: Vec<String>,
    },
    /// The colour of the box under the artwork, and the ink of a mark
    /// that says none; `none` is the usual one again.
    Colours {
        #[arg(long = "box", value_name = "COLOUR")]
        colour: Option<String>,
        #[arg(long, value_name = "COLOUR")]
        ink: Option<String>,
    },
    /// A first design: a scale round each control with its name over
    /// it, and with `--title` that written where there is room.
    First {
        #[arg(long)]
        title: Option<String>,
        /// The lettering of the names and the title: sans or deco.
        #[arg(long)]
        font: Option<String>,
    },
    /// Take marks off.
    Remove {
        #[arg(required = true)]
        ids: Vec<String>,
    },
}

/// A graphic mark from an SVG file: the change that puts it on a panel,
/// and what of the file was not taken.
pub(crate) fn graphic(
    id: &str,
    panel: &str,
    at: [i32; 2],
    size: &str,
    file: &Path,
    colour: Option<String>,
) -> Result<(EnclosureOp, Vec<String>), Failure> {
    use daudio_core::enclosure::art::{Drawn, import_svg};
    let text = std::fs::read_to_string(file)
        .map_err(|error| format!("{} cannot be read: {error}", file.display()))?;
    let read = import_svg(&text).map_err(|problem| format!("{}: {problem}", file.display()))?;
    let size = match lengths::<2>(size, "") {
        Ok(size) => size,
        Err(_) => {
            let [wide] = lengths::<1>(size, "a size, 30x12, or a width, 30")?;
            let high = f64::from(wide) * f64::from(read.view[3]) / f64::from(read.view[2]);
            [wide, high.round() as i32]
        }
    };
    let source = file
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok((
        EnclosureOp::Art {
            id: id.to_owned(),
            panel: panel.to_owned(),
            colour,
            mark: Drawn::Graphic {
                at,
                size,
                view: read.view,
                paths: read.paths,
                source,
            },
        },
        read.left,
    ))
}

/// A painting read from an SVG's text: its sheet, its shapes, and what
/// of the text was not taken.
pub(crate) fn painted(
    text: &str,
    from: &str,
) -> Result<daudio_core::enclosure::paint::Painted, Failure> {
    daudio_core::enclosure::paint::read(text).map_err(|problem| format!("{from}: {problem}").into())
}

/// A file's text and the name it is said by.
pub(crate) fn drawing(file: &Path) -> Result<(String, String), Failure> {
    let text = std::fs::read_to_string(file)
        .map_err(|error| format!("{} cannot be read: {error}", file.display()))?;
    let source = file
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok((text, source))
}

/// The change that puts a painting on a panel, or wraps it over
/// several, and what of its drawing was not taken.
pub(crate) fn painting(
    id: &str,
    panel: Option<&str>,
    over: &[String],
    text: &str,
    source: &str,
) -> Result<(EnclosureOp, Vec<String>), Failure> {
    use daudio_core::enclosure::art::Drawn;
    let read = painted(text, source)?;
    let op = match panel {
        Some(panel) => EnclosureOp::Art {
            id: id.to_owned(),
            panel: panel.to_owned(),
            colour: None,
            mark: Drawn::Painting {
                view: read.view,
                window: None,
                turn: None,
                shapes: read.shapes,
                source: source.to_owned(),
            },
        },
        None => EnclosureOp::ArtWrap {
            id: id.to_owned(),
            over: if over.is_empty() {
                ["top", "front", "back", "left", "right"]
                    .map(str::to_owned)
                    .to_vec()
            } else {
                over.to_vec()
            },
            view: read.view,
            shapes: read.shapes,
            source: source.to_owned(),
        },
    };
    Ok((op, read.left))
}

/// Keeps a picture with the project and gives the change that places
/// it.
pub(crate) async fn image(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    id: &str,
    panel: &str,
    file: &Path,
    place: Option<([i32; 2], [i32; 2])>,
) -> Result<EnclosureOp, Failure> {
    use daudio_core::enclosure::art::Drawn;
    let bytes = std::fs::read(file)
        .map_err(|error| format!("{} cannot be read: {error}", file.display()))?;
    let (store, project, _) = circuit::on_disk(projects, chosen).await?;
    let source = file
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut mark = enclosure::keep_picture(&store.directory(&project), &bytes, &source)?;
    if let (Drawn::Image { at, size, .. }, Some((middle, large))) = (&mut mark, place) {
        *at = Some(middle);
        *size = Some(large);
    }
    Ok(EnclosureOp::Art {
        id: id.to_owned(),
        panel: panel.to_owned(),
        colour: None,
        mark,
    })
}

/// A panel as its designer looks at it, as a PNG at ten pixels to a
/// millimetre.
pub(crate) async fn looked(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    panel: &str,
) -> Result<(ProjectPath, render::Png), Failure> {
    let (project, found, _, _) = shown(projects, chosen, &[]).await?;
    let sheet = found.art_look(panel).ok_or_else(|| {
        format!("`{project}` has no box with a {panel} to look at: `daudio enclosure box` first")
    })?;
    let picture = Picture {
        svg: sheet.svg,
        size: [
            f64::from(sheet.size[0]) / 1000.0,
            f64::from(sheet.size[1]) / 1000.0,
        ],
    };
    Ok((project, render::png_of_sheet(&picture, 10.0, 1600)?))
}

/// A candidate as it would be on the box, as a PNG: its panel as its
/// designer looks at it, or the box shaded. What it is a picture of, in
/// words, comes with it.
pub(crate) async fn candidate_looked(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    id: &str,
    panel: Option<&str>,
    shaded: bool,
) -> Result<(ProjectPath, String, render::Png), Failure> {
    let (store, project, _) = circuit::on_disk(projects, chosen).await?;
    let directory = store.directory(&project);
    let found = enclosure::kept(&directory)?;
    let candidate = found.candidate(id)?;
    let about = format!("the candidate {id}, by {}", candidate.maker());
    if shaded {
        let picture =
            enclosure::candidate_look(&directory, &found, id, [900, 900], [0xff, 0xff, 0xff])?;
        return Ok((
            project,
            format!("{about}, on the box as it would stand"),
            picture,
        ));
    }
    let panel = match panel {
        Some(panel) => candidate
            .sides
            .iter()
            .find(|side| side.panel == panel)
            .map(|side| side.panel.clone())
            .ok_or_else(|| format!("the candidate {id} is for {}", candidate.of()))?,
        None => candidate
            .sides
            .first()
            .map(|side| side.panel.clone())
            .unwrap_or_default(),
    };
    let sheet = found
        .chosen_with(id)?
        .art_look(&panel)
        .ok_or_else(|| format!("`{project}` has no {panel} to look at"))?;
    let picture = Picture {
        svg: sheet.svg,
        size: [
            f64::from(sheet.size[0]) / 1000.0,
            f64::from(sheet.size[1]) / 1000.0,
        ],
    };
    Ok((
        project,
        format!("{about}, on the {panel} with what is on the panel over it"),
        render::png_of_sheet(&picture, 10.0, 1600)?,
    ))
}

/// The brief as it is said.
pub(crate) fn brief_text(found: &Enclosure) -> String {
    match &found.artwork.brief {
        None => "no brief is kept: `daudio enclosure art brief --said \"...\" --dominant red` \
                 keeps what was asked for\n"
            .to_owned(),
        Some(brief) => {
            let mut text = String::from("the brief:\n");
            for (name, kept) in [
                ("said", &brief.said),
                ("subject", &brief.subject),
                ("mood", &brief.mood),
                ("dominant", &brief.dominant),
            ] {
                if let Some(kept) = kept {
                    text.push_str(&format!("  {name}: {kept}\n"));
                }
            }
            text
        }
    }
}

/// A painting's parts as they are said.
pub(crate) fn parts_text(found: &Enclosure, id: &str) -> Result<String, String> {
    let parts = found.parts_of(id);
    if parts.is_empty() {
        return Err(format!("there is no painting `{id}`"));
    }
    let mut text = format!("the painting `{id}`, from the back:\n");
    for (name, count) in parts {
        text.push_str(&format!(
            "  {}: {count} {}\n",
            if name == "-" {
                "shapes of no part".to_owned()
            } else {
                name
            },
            if count == 1 { "shape" } else { "shapes" }
        ));
    }
    Ok(text)
}

/// The families of colour and their rule, as they are said.
pub(crate) fn families_text() -> String {
    format!(
        "{}\na colour is black under a fifth of full light; white or grey where it has under a \
         sixth of full colour, white over four fifths of full light; else it is of its hue: red \
         the 30 degrees round 0, orange to 45, yellow to 70, green to 165, cyan to 200, blue to \
         260, purple to 300, pink to 345. The rule is ours.\n",
        daudio_core::enclosure::paint::FAMILIES.join(", ")
    )
}

/// The artwork as a command and a tool say it.
pub(crate) fn art_text(project: &ProjectPath, found: &Enclosure) -> String {
    let mut text = format!("{project}: ");
    if found.artwork.is_empty() {
        text.push_str("no artwork yet; `daudio enclosure art first` makes a first design\n");
        return text;
    }
    text.push_str(&art_head(found));
    text
}

/// The palette's line, or nothing.
fn palette_text(found: &Enclosure) -> String {
    if found.artwork.palette.is_empty() {
        return String::new();
    }
    format!(
        "the palette: {}\n",
        found
            .artwork
            .palette
            .iter()
            .map(|(name, colour)| format!("{name} {colour}"))
            .collect::<Vec<_>>()
            .join(", ")
    )
}

/// What each way of putting the artwork on a box makes of it.
pub(crate) fn suits_text(found: &Enclosure) -> String {
    use daudio_core::enclosure::art::{PROCESSES, least};
    let mm = |length: i32| f64::from(length) / 1000.0;
    let mut text = String::new();
    for (name, process, _) in PROCESSES {
        let [line, tall] = least(process);
        let fine = found.art_fine(process);
        text.push_str(&format!(
            "{name} (taken to hold a line of {} mm and letters of {} mm): {}\n",
            mm(line),
            mm(tall),
            if fine.is_empty() {
                "all of it"
            } else {
                "all but"
            }
        ));
        for line in fine {
            text.push_str(&format!("  {line}\n"));
        }
    }
    text.push_str("the figures are round ones of ours, to ask a shop about: no shop's\n");
    text
}

/// How two artworks differ, and what the check says of each.
pub(crate) fn compared_text(
    found: &Enclosure,
    one: &str,
    other: Option<&str>,
) -> Result<String, String> {
    let differs = found.art_differs(Some(one), other)?;
    let called =
        |name: Option<&str>| name.map_or_else(|| "the box's".to_owned(), |n| format!("`{n}`"));
    let mut text = format!("`{one}` and {}: ", called(other));
    if differs.is_empty() {
        text.push_str("the same\n");
    } else {
        text.push_str(&format!("{} differences\n", differs.len()));
        for line in differs {
            text.push_str(&format!("  {line}\n"));
        }
    }
    for name in [Some(one), other] {
        let of = match name {
            Some(name) => found.with_variant(name)?,
            None => found.clone(),
        };
        let (mut faults, mut notes) = (Vec::new(), Vec::new());
        of.art_check(&mut faults, &mut notes);
        text.push_str(&format!(
            "{}: {} marks, the box {}, {}\n",
            called(name),
            of.artwork.marks.len(),
            of.colour(),
            if faults.is_empty() {
                "nothing wrong".to_owned()
            } else {
                format!("{} wrong", faults.len())
            }
        ));
        for fault in faults {
            text.push_str(&format!("  {fault}\n"));
        }
    }
    Ok(text)
}

/// The artwork's colours, what is kept beside it, and its marks from
/// the back.
fn art_head(found: &Enclosure) -> String {
    let mut text = String::new();
    text.push_str(&format!(
        "the box is {}, the ink {}\n",
        found.colour(),
        found
            .artwork
            .ink
            .as_deref()
            .unwrap_or(daudio_core::enclosure::art::INK)
    ));
    if found.artwork.brief.is_some() {
        text.push_str(&brief_text(found));
    }
    text.push_str(&palette_text(found));
    if !found.variants.is_empty() {
        text.push_str(&format!(
            "kept beside it: {}\n",
            found
                .variants
                .keys()
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    text.push_str("its marks, from the back:\n");
    let mm = |length: i32| f64::from(length) / 1000.0;
    for mark in &found.artwork.marks {
        use daudio_core::enclosure::art::Drawn;
        let what = match &mark.mark {
            Drawn::Text {
                at,
                text,
                height,
                font,
                ..
            } => format!(
                "`{text}`, {} letters {} mm, at {}, {}",
                font.as_deref().unwrap_or("sans"),
                mm(*height),
                mm(at[0]),
                mm(at[1])
            ),
            Drawn::Pattern {
                pattern,
                pitch,
                weight,
                turn,
                seed,
                clear,
            } => format!(
                "{pattern}, {} mm apart and {} mm wide{}{}{}",
                mm(*pitch),
                mm(*weight),
                turn.map_or_else(String::new, |turn| format!(", turned {turn}°")),
                seed.map_or_else(String::new, |seed| format!(", seed {seed}")),
                match clear {
                    Some(clear) => format!(", {} mm clear of the rest", mm(*clear)),
                    None => ", under the rest".to_owned(),
                }
            ),
            Drawn::Gradient { to, turn } => format!(
                "to {to}{}",
                turn.map_or_else(String::new, |turn| format!(", turned {turn}°"))
            ),
            Drawn::Painting { shapes, source, .. } => format!(
                "{} shapes from {source}, in parts: {}",
                shapes.len(),
                found
                    .parts_of(&mark.id)
                    .iter()
                    .map(|(name, count)| format!("{name} ({count})"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Drawn::Image {
                pixels,
                at,
                size,
                source,
                ..
            } => format!(
                "{} by {} pixels from {source}, {}, {:.0} pixels to an inch",
                pixels[0],
                pixels[1],
                match (at, size) {
                    (Some(at), Some(size)) => format!(
                        "{} by {} mm at {}, {}",
                        mm(size[0]),
                        mm(size[1]),
                        mm(at[0]),
                        mm(at[1])
                    ),
                    _ => "over the whole panel".to_owned(),
                },
                found.ppi(mark).unwrap_or(0.0)
            ),
            Drawn::Scale {
                what,
                radius,
                ticks,
                from,
                to,
            } => format!(
                "round {what}, {ticks} ticks from {} mm{}",
                mm(*radius),
                match (from, to) {
                    (Some(from), Some(to)) => format!(", `{from}` to `{to}`"),
                    _ => String::new(),
                }
            ),
            Drawn::Line { from, to, width } => format!(
                "from {}, {} to {}, {}, {} mm wide",
                mm(from[0]),
                mm(from[1]),
                mm(to[0]),
                mm(to[1]),
                mm(*width)
            ),
            Drawn::Rect { at, size, .. } => format!(
                "{} by {} mm at {}, {}",
                mm(size[0]),
                mm(size[1]),
                mm(at[0]),
                mm(at[1])
            ),
            Drawn::Circle { at, radius, .. } => {
                format!("{} mm round {}, {}", mm(*radius), mm(at[0]), mm(at[1]))
            }
            Drawn::Graphic {
                at,
                size,
                source,
                paths,
                ..
            } => format!(
                "{} by {} mm at {}, {}, {} shapes from {source}",
                mm(size[0]),
                mm(size[1]),
                mm(at[0]),
                mm(at[1]),
                paths.len()
            ),
        };
        text.push_str(&format!(
            "  {} ({} on the {}{}{}): {what}\n",
            mark.id,
            mark.mark.kind(),
            mark.panel,
            mark.colour
                .as_deref()
                .map_or_else(String::new, |colour| format!(", {colour}")),
            if mark.is_cut() { ", may be cut" } else { "" }
        ));
    }
    text
}

/// Lengths in millimetres with an `x` or a comma between them.
fn lengths<const N: usize>(text: &str, what: &str) -> Result<[i32; N], Failure> {
    let read: Vec<i32> = text
        .split(['x', 'X', ','])
        .filter_map(|piece| piece.trim().parse::<f64>().ok())
        .filter(|length| length.is_finite() && length.abs() <= 10_000.0)
        .map(mm)
        .collect();
    read.try_into()
        .map_err(|_| format!("`{text}` is not {what}, in millimetres").into())
}

/// The project's enclosure with what is left and wrong. `tries` are
/// changes made for this answer only.
pub(crate) async fn shown(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    tries: &[EnclosureOp],
) -> Result<(ProjectPath, Enclosure, Check, Vec<String>), Failure> {
    let (store, project, circuit) = circuit::on_disk(projects, chosen).await?;
    let catalogue = parts::all_of(store.repository())?;
    let directory = store.directory(&project);
    let board = enclosure::board(&directory);
    let (found, tried) = enclosure::changed(
        &enclosure::kept(&directory)?,
        &circuit,
        board.as_ref(),
        &catalogue,
        tries,
    )?;
    let check = enclosure::checked(&found, &circuit, board.as_ref(), &catalogue);
    Ok((project, found, check, tried))
}

/// Changes the project's enclosure, all or none. What each change did.
pub(crate) async fn edit(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    ops: &[EnclosureOp],
) -> Result<(ProjectPath, Vec<String>), Failure> {
    let (store, project, circuit) = circuit::on_disk(projects, chosen).await?;
    let catalogue = parts::all_of(store.repository())?;
    let said = enclosure::edit(&store.directory(&project), &circuit, &catalogue, ops)?;
    Ok((project, said))
}

/// The enclosure as a command and a tool say it.
pub(crate) fn shown_text(
    project: &ProjectPath,
    found: &Enclosure,
    check: &Check,
    tried: &[String],
) -> String {
    let mut text = format!("{project}:\n");
    if !tried.is_empty() {
        text.push_str(&format!("tried, not kept: {}\n", tried.join("; ")));
    }
    text.push_str(&found.text(check));
    text
}

/// Writes the drawings into `directory`, which is made if it is not
/// there. What was written: each file with what it is.
pub(crate) async fn export(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    directory: &Path,
    art: &str,
) -> Result<(ProjectPath, Vec<(String, String)>), Failure> {
    let process = daudio_core::enclosure::art::process_named(art)?;
    let (project, found, _, _) = shown(projects, chosen, &[]).await?;
    if found.shape.is_none() {
        return Err("the project has no box yet: `daudio enclosure box 125B` chooses one".into());
    }
    let name = project.name().unwrap_or("enclosure").to_owned();
    let millimetres = |size: [i32; 2]| [f64::from(size[0]) / 1000.0, f64::from(size[1]) / 1000.0];
    let mut files: Vec<(String, String, Vec<u8>)> = Vec::new();
    for sheet in found.sheets() {
        let picture = Picture {
            svg: sheet.svg,
            size: millimetres(sheet.size),
        };
        files.push((
            format!("{name}-panel-{}.pdf", sheet.name),
            format!("the {}'s drilling template, to print at 100 %", sheet.name),
            render::pdf_full_size(&picture)?,
        ));
    }
    for sheet in found.legend_art() {
        files.push((
            format!("{name}-legend-{}.svg", sheet.name),
            format!("the words on the {}, at full size", sheet.name),
            sheet.svg.into_bytes(),
        ));
    }
    for panel in found.art_panels() {
        use daudio_core::enclosure::art::{PROCESSES, Process};
        let about = PROCESSES
            .iter()
            .find(|(known, _, _)| *known == art)
            .map_or("", |(_, _, about)| about);
        if let Some(sheet) = found.art_sheet(panel, process) {
            let fine = found.art_fine(process);
            files.push((
                format!("{name}-art-{panel}-{art}.svg"),
                format!(
                    "the {panel}'s artwork at full size, {about}{}",
                    if fine.is_empty() {
                        String::new()
                    } else {
                        format!("; to know for {art}: {}", fine.join("; "))
                    }
                ),
                sheet.svg.clone().into_bytes(),
            ));
            // The same sheet as a PDF, for a printer that takes no SVG.
            let picture = Picture {
                svg: sheet.svg,
                size: millimetres(sheet.size),
            };
            files.push((
                format!("{name}-art-{panel}-{art}.pdf"),
                "the same as a PDF at full size, without its layers' names".to_owned(),
                render::pdf_full_size(&picture)?,
            ));
        }
        // And as it will look, to print on paper and hold to the box.
        if let Some(sheet) = found.art_sheet(panel, Process::Waterslide) {
            let picture = Picture {
                svg: sheet.svg,
                size: millimetres(sheet.size),
            };
            files.push((
                format!("{name}-art-{panel}-proof.pdf"),
                format!(
                    "the {panel}'s artwork as it will look with the holes drawn, to print at \
                     100 % and hold to the box"
                ),
                render::pdf_full_size(&picture)?,
            ));
        }
    }
    if let Some(flat) = found.flat() {
        files.push((
            format!("{name}-flat.svg"),
            flat.about.clone(),
            flat.svg.into_bytes(),
        ));
        files.push((
            format!("{name}-flat.dxf"),
            "the same in millimetres, cuts on the layer CUT and bends on BEND".to_owned(),
            flat.dxf.into_bytes(),
        ));
    }
    // The box itself, for a program that draws in three dimensions or a
    // machine that cuts.
    let board = match circuit::on_disk(projects, chosen).await {
        Ok((store, project, _)) => enclosure::board(&store.directory(&project)),
        Err(_) => None,
    };
    if let Some(model) = found.model(board.as_ref(), 0) {
        let mut shells = Vec::new();
        for solid in model
            .solids
            .iter()
            .filter(|solid| matches!(solid.name.as_str(), "body" | "lid"))
        {
            files.push((
                format!("{name}-{}.stl", solid.name),
                format!(
                    "the {} as a solid, in millimetres, with every hole through it",
                    solid.name
                ),
                solid.stl(&format!("{name} {}", solid.name)).into_bytes(),
            ));
            shells.push(solid);
        }
        // What is on it, as it is drawn: the knobs chosen, the nuts, the
        // levers.
        let fitted = daudio_core::enclosure::solid::fitted(&model);
        if !fitted.is_empty() {
            let all: Vec<&daudio_core::enclosure::solid::Solid> = fitted.iter().collect();
            files.push((
                format!("{name}-hardware.stl"),
                "what is on the box as solids, each closed: the knobs chosen, the nuts, the \
                 levers, the lenses; shapes of ours, for the look"
                    .to_owned(),
                daudio_core::enclosure::solid::together("hardware", &all)
                    .stl(&format!("{name} hardware"))
                    .into_bytes(),
            ));
        }
        shells.extend(fitted.iter());
        files.push((
            format!("{name}.step"),
            "the same as STEP (AP214), as flat faces, with what is on the box".to_owned(),
            daudio_core::enclosure::solid::step(&name, &shells).into_bytes(),
        ));
    }
    if files.is_empty() {
        return Err(
            "there is nothing to draw yet: nothing is on a panel (`daudio enclosure place-all`)"
                .into(),
        );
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
    Ok((project, wrote))
}

/// A look from what a command or a tool says of it.
pub(crate) fn look_of(
    orbit: Option<&str>,
    apart: Option<f64>,
    section: Option<&str>,
    ghost: bool,
) -> Result<Look, Failure> {
    let look = Look {
        orbit: orbit
            .map(Look::orbit_of)
            .transpose()?
            .unwrap_or(Look::default().orbit),
        apart: apart.map_or(0, mm),
        section: section.map(Look::section_of).transpose()?,
        ghost,
    };
    match look.problem() {
        Some(problem) => Err(problem.into()),
        None => Ok(look),
    }
}

/// Has the pane show a project's enclosure as a shaded solid, looked
/// at one way: what the backend answers.
pub(crate) async fn view(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    look: &Look,
) -> Result<serde_json::Value, Failure> {
    use crate::projects::{Backend, backend, without_status};
    match backend(projects).await? {
        Backend::Running(info) => {
            let mut body = json!(look);
            if let Some(project) = chosen {
                body["project"] = json!(project);
            }
            Ok(
                daudio_server::client::post(&info, "/api/enclosure/look", &body)
                    .await
                    .map_err(without_status)?,
            )
        }
        Backend::None(_) => Err(
            "the pane is the running backend's, and none is running: start it with `daudio \
             up`; `daudio enclosure render --shaded` draws the same to a file without one"
                .into(),
        ),
    }
}

pub(crate) fn view_text(answer: &serde_json::Value) -> String {
    format!(
        "{}: the pane shows the enclosure as a solid, {}",
        answer["project"].as_str().unwrap_or_default(),
        answer["said"].as_str().unwrap_or_default()
    )
}

/// A project's enclosure as a shaded model, looked at one way.
pub(crate) async fn shaded_picture(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    look: &Look,
    size: [u32; 2],
    dark: bool,
) -> Result<(ProjectPath, render::Png), Failure> {
    let (store, project, _) = circuit::on_disk(projects, chosen).await?;
    let directory = store.directory(&project);
    let found = enclosure::kept(&directory)?;
    let board = enclosure::board(&directory);
    let model = found.model(board.as_ref(), look.apart).ok_or_else(|| {
        format!(
            "`{project}` has no box of a known size yet: `daudio enclosure box 125B` gives it one"
        )
    })?;
    let ground = if dark {
        [0x16, 0x18, 0x1b]
    } else {
        [0xff, 0xff, 0xff]
    };
    let picture = render::shaded(&model, look, size, found.finish.as_deref(), ground)?;
    Ok((project, picture))
}

/// What was written, as a command and a tool say it.
pub(crate) fn exported_text(project: &ProjectPath, wrote: &[(String, String)]) -> String {
    let mut text = format!("{project}: wrote {} files\n", wrote.len());
    for (file, about) in wrote {
        text.push_str(&format!("  {file}: {about}\n"));
    }
    text.push_str(
        "the hole sizes are the usual ones for such parts: measure the parts in hand before \
         drilling, and hold a ruler to a printed template's line\n",
    );
    text
}

pub async fn run(
    command: Option<EnclosureCommand>,
    target: Target,
    projects: std::io::Result<PathBuf>,
) -> Result<ExitCode, Failure> {
    let projects = projects?;
    let chosen = target.project.as_ref();
    let length = |length: Option<f64>| length.map(mm);
    let op = match command.unwrap_or(EnclosureCommand::Show { tries: Vec::new() }) {
        EnclosureCommand::Show { tries } => {
            let tries: Vec<EnclosureOp> = tries
                .iter()
                .map(|text| {
                    serde_json::from_str(text)
                        .map_err(|error| format!("`{text}` is not a change to try: {error}"))
                })
                .collect::<Result<_, _>>()?;
            let (project, found, check, tried) = shown(&projects, chosen, &tries).await?;
            if target.json {
                println!(
                    "{:#}",
                    json!({ "project": project, "enclosure": found, "check": check,
                        "tried": tried })
                );
            } else {
                print!("{}", shown_text(&project, &found, &check, &tried));
            }
            // Something wrong is an answer, and also a failure to a
            // script that asks.
            return Ok(if check.faults.is_empty() {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            });
        }
        EnclosureCommand::View {
            orbit,
            apart,
            explode,
            section,
            ghost,
        } => {
            let apart = apart.or(explode.then_some(30.0));
            let look = look_of(orbit.as_deref(), apart, section.as_deref(), ghost)?;
            let answer = view(&projects, chosen, &look).await?;
            if target.json {
                println!("{answer:#}");
            } else {
                println!("{}", view_text(&answer));
            }
            return Ok(ExitCode::SUCCESS);
        }
        EnclosureCommand::Kinds { name } => {
            print!(
                "{}",
                daudio_core::enclosure::kinds_text(name.as_deref()).map_err(Failure::from)?
            );
            return Ok(ExitCode::SUCCESS);
        }
        EnclosureCommand::Hardware => {
            print!("{}", daudio_core::enclosure::hardware::text());
            return Ok(ExitCode::SUCCESS);
        }
        EnclosureCommand::Boxes { name } => {
            print!("{}", boxes_text(name.as_deref())?);
            return Ok(ExitCode::SUCCESS);
        }
        EnclosureCommand::Render {
            svg,
            png,
            pdf,
            solid,
            shaded,
            orbit,
            apart,
            section,
            ghost,
            pixels,
            turn,
            overlay,
            dark,
            no_title,
            scale,
        } => {
            if shaded {
                let look = look_of(orbit.as_deref(), apart, section.as_deref(), ghost)?;
                let Some(file) = &png else {
                    return Err("a shaded model is a PNG: say where with --png FILE".into());
                };
                let size = pixels
                    .split_once('x')
                    .and_then(|(w, h)| Some([w.parse().ok()?, h.parse().ok()?]))
                    .ok_or("--pixels is a width and a height, as 1200x900")?;
                let (project, picture) =
                    shaded_picture(&projects, chosen, &look, size, dark).await?;
                std::fs::write(file, &picture.bytes)
                    .map_err(|error| format!("{} cannot be written: {error}", file.display()))?;
                if target.json {
                    println!(
                        "{:#}",
                        json!({ "project": project, "files": [file.display().to_string()], "look": look })
                    );
                } else {
                    println!("{project}: wrote {}, {}", file.display(), look.said());
                }
                return Ok(ExitCode::SUCCESS);
            }
            if !(1.0..=200.0).contains(&scale) {
                return Err("--scale is pixels to a millimetre, from 1 to 200".into());
            }
            let wanted = Wanted {
                solid,
                turn,
                dark,
                title: !no_title,
                overlays: Overlays::named("enclosure", &overlay)?,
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
        EnclosureCommand::Art { command: None } => {
            let (project, found, _, _) = shown(&projects, chosen, &[]).await?;
            if target.json {
                println!(
                    "{:#}",
                    json!({ "project": project, "artwork": found.artwork, "colour": found.colour() })
                );
            } else {
                print!("{}", art_text(&project, &found));
            }
            return Ok(ExitCode::SUCCESS);
        }
        EnclosureCommand::Art {
            command: Some(command),
        } => {
            use daudio_core::enclosure::art::Drawn;
            let place = |text: &str| lengths::<2>(text, "a place across and down: 30,20");
            let mut left = Vec::new();
            // What is said of a mark with the laying of it.
            let mut after: Option<EnclosureOp> = None;
            let art =
                |id: String, panel: String, colour: Option<String>, mark: Drawn| EnclosureOp::Art {
                    id,
                    panel,
                    colour,
                    mark,
                };
            // What only says something of the artwork, and changes
            // nothing.
            let told = match &command {
                ArtCommand::Palette { name: None, .. } => {
                    let (project, found, _, _) = shown(&projects, chosen, &[]).await?;
                    let palette = palette_text(&found);
                    Some((
                        json!({ "project": project, "palette": found.artwork.palette }),
                        if palette.is_empty() {
                            format!(
                                "{project}: no colour has a name yet; `daudio enclosure art \
                                 palette teal #0f4c4c` gives one\n"
                            )
                        } else {
                            format!("{project}: {palette}")
                        },
                    ))
                }
                ArtCommand::Compare { one, other } => {
                    let (project, found, _, _) = shown(&projects, chosen, &[]).await?;
                    let text = compared_text(&found, one, other.as_deref())?;
                    Some((
                        json!({
                            "project": project,
                            "differs": found.art_differs(Some(one), other.as_deref())?,
                        }),
                        format!("{project}: {text}"),
                    ))
                }
                ArtCommand::Brief {
                    said: None,
                    subject: None,
                    mood: None,
                    dominant: None,
                } => {
                    let (project, found, _, _) = shown(&projects, chosen, &[]).await?;
                    Some((
                        json!({ "project": project, "brief": found.artwork.brief }),
                        format!("{project}: {}", brief_text(&found)),
                    ))
                }
                ArtCommand::Part { id, part: None, .. } => {
                    let (project, found, _, _) = shown(&projects, chosen, &[]).await?;
                    Some((
                        json!({ "project": project, "parts": found.parts_of(id) }),
                        format!("{project}: {}", parts_text(&found, id)?),
                    ))
                }
                ArtCommand::Measure => {
                    let (project, found, _, _) = shown(&projects, chosen, &[]).await?;
                    let seen = enclosure::seen(&found);
                    Some((
                        json!({
                            "project": project,
                            "seen": seen.all,
                            "panels": seen.panels,
                            "wrong": seen.faults,
                            "notes": seen.notes,
                        }),
                        format!("{project}: {}", seen.text()),
                    ))
                }
                ArtCommand::Families => Some((
                    json!({ "families": daudio_core::enclosure::paint::FAMILIES }),
                    families_text(),
                )),
                ArtCommand::Look { panel, png } => {
                    let (project, picture) = looked(&projects, chosen, panel).await?;
                    std::fs::write(png, &picture.bytes)
                        .map_err(|error| format!("{} cannot be written: {error}", png.display()))?;
                    Some((
                        json!({ "project": project, "files": [png.display().to_string()] }),
                        format!(
                            "{project}: wrote {}, the {panel} as it is looked at, {} by {} \
                             pixels\n",
                            png.display(),
                            picture.width,
                            picture.height
                        ),
                    ))
                }
                ArtCommand::Generate {
                    panel,
                    wrap,
                    prompt,
                    exact,
                    by,
                    count,
                    ppi,
                    like,
                    more,
                    like_artwork,
                    dry,
                } => {
                    use crate::generate::Like;
                    use daudio_core::enclosure::ask::Target;
                    let request = crate::generate::Request {
                        target: match (panel, wrap) {
                            (_, Some(over)) => Some(Target::Wrap(over.clone())),
                            (Some(panel), None) => Some(Target::Panel(panel.clone())),
                            // More like a candidate: for what that one is for.
                            (None, None) => None,
                        },
                        prompt: prompt.clone(),
                        exact: *exact,
                        by: *by,
                        count: *count,
                        ppi: *ppi,
                        like: match (like, more, like_artwork) {
                            (Some(file), _, _) => Some(Like::File(file.clone())),
                            (None, Some(id), _) => Some(Like::Candidate(id.clone())),
                            (None, None, true) => Some(Like::Artwork { from_tool: false }),
                            (None, None, false) => None,
                        },
                    };
                    let planned = crate::generate::planned(&projects, chosen, &request).await?;
                    let project = planned.project.clone();
                    let plan = crate::generate::planned_text(&planned);
                    if *dry {
                        Some((
                            json!({
                                "project": project,
                                "sent": false,
                                "prompt": planned.asked.prompt,
                                "asked": planned.parts.iter().map(|part| json!({
                                    "by": part.model.provider,
                                    "model": part.model.name,
                                    "pixels": part.sized.pixels,
                                    "ppi": part.sized.ppi,
                                    "notes": part.sized.notes,
                                })).collect::<Vec<_>>(),
                                "absent": planned.absent,
                                "like": planned.reference.as_ref().map(|(name, _)| name),
                            }),
                            format!("{project}: nothing was sent. What would be:\n{plan}"),
                        ))
                    } else {
                        // Said before anything goes anywhere.
                        eprint!("{project}: asking now.\n{plan}");
                        let made = crate::generate::generated(&projects, &planned).await?;
                        let mut text = format!("{project}: {}\n", made.said.join("; "));
                        for note in &made.notes {
                            text.push_str(&format!("note: {note}\n"));
                        }
                        text.push_str(&format!(
                            "look at {}: `daudio enclosure art candidate ID --png FILE`, or \
                             the chassis pane; `daudio enclosure art choose ID` lays one on \
                             the box\n",
                            if made.kept.len() == 1 { "it" } else { "them" }
                        ));
                        Some((
                            json!({
                                "project": project,
                                "sent": true,
                                "candidates": made.kept,
                                "result": made.said,
                                "notes": made.notes,
                                "prompt": planned.asked.prompt,
                            }),
                            text,
                        ))
                    }
                }
                ArtCommand::Models => Some((
                    json!({
                        "models": daudio_core::imagegen::MODELS.iter().map(|model| json!({
                            "by": model.provider,
                            "model": model.name,
                            "about": model.about,
                        })).collect::<Vec<_>>(),
                        "with_a_key": crate::generate::available(),
                    }),
                    crate::generate::models_text()?,
                )),
                ArtCommand::Candidates => {
                    let (project, found, _, _) = shown(&projects, chosen, &[]).await?;
                    let listed: Vec<_> = found
                        .candidates
                        .iter()
                        .map(
                            |known| json!({ "candidate": known, "chosen": found.is_chosen(known) }),
                        )
                        .collect();
                    Some((
                        json!({ "project": project, "candidates": listed }),
                        format!("{project}:\n{}", found.candidates_text()),
                    ))
                }
                ArtCommand::Candidate {
                    id,
                    png,
                    panel,
                    shaded,
                } => {
                    let (project, about, picture) =
                        candidate_looked(&projects, chosen, id, panel.as_deref(), *shaded).await?;
                    std::fs::write(png, &picture.bytes)
                        .map_err(|error| format!("{} cannot be written: {error}", png.display()))?;
                    Some((
                        json!({ "project": project, "files": [png.display().to_string()] }),
                        format!(
                            "{project}: wrote {}, {about}, {} by {} pixels\n",
                            png.display(),
                            picture.width,
                            picture.height
                        ),
                    ))
                }
                ArtCommand::Suits => {
                    let (project, found, _, _) = shown(&projects, chosen, &[]).await?;
                    let each: Vec<_> = daudio_core::enclosure::art::PROCESSES
                        .iter()
                        .map(|(name, process, _)| {
                            json!({ "process": name, "not": found.art_fine(*process) })
                        })
                        .collect();
                    Some((
                        json!({ "project": project, "processes": each }),
                        format!("{project}:\n{}", suits_text(&found)),
                    ))
                }
                _ => None,
            };
            if let Some((value, text)) = told {
                if target.json {
                    println!("{value:#}");
                } else {
                    print!("{text}");
                }
                return Ok(ExitCode::SUCCESS);
            }
            let op = match command {
                ArtCommand::Text {
                    id,
                    panel,
                    at,
                    text,
                    height,
                    align,
                    turn,
                    font,
                    colour,
                } => art(
                    id,
                    panel,
                    colour,
                    Drawn::Text {
                        at: place(&at)?,
                        text,
                        height: mm(height.unwrap_or(3.0)),
                        align,
                        turn,
                        font,
                    },
                ),
                ArtCommand::Pattern {
                    id,
                    panel,
                    pattern,
                    pitch,
                    weight,
                    turn,
                    seed,
                    clear,
                    colour,
                } => art(
                    id,
                    panel,
                    colour,
                    Drawn::Pattern {
                        pattern,
                        pitch: mm(pitch.unwrap_or(5.0)),
                        weight: mm(weight.unwrap_or(0.5)),
                        turn,
                        seed,
                        clear: clear.map(mm),
                    },
                ),
                ArtCommand::Gradient {
                    id,
                    panel,
                    colour,
                    to,
                    turn,
                } => art(id, panel, Some(colour), Drawn::Gradient { to, turn }),
                ArtCommand::Palette { name, colour } => EnclosureOp::ArtPalette {
                    name: name.unwrap_or_default(),
                    colour: colour.ok_or(
                        "say the colour the name stands for, as #rrggbb, or `none` to forget it",
                    )?,
                },
                ArtCommand::Order { id, to } => EnclosureOp::ArtOrder { id, to },
                ArtCommand::Keep { name } => EnclosureOp::ArtKeep { name },
                ArtCommand::Take { name } => EnclosureOp::ArtTake { name },
                ArtCommand::Drop { name } => EnclosureOp::ArtDrop { name },
                ArtCommand::Painting { id, panel, file } => {
                    let (text, source) = drawing(&file)?;
                    let (op, not_taken) = painting(&id, Some(&panel), &[], &text, &source)?;
                    left = not_taken;
                    op
                }
                ArtCommand::Wrap { id, file, over } => {
                    let (text, source) = drawing(&file)?;
                    let (op, not_taken) = painting(&id, None, &over, &text, &source)?;
                    left = not_taken;
                    op
                }
                ArtCommand::Part {
                    id,
                    part,
                    by,
                    recolour,
                    redraw,
                    to,
                    remove,
                } => {
                    let shapes = match redraw {
                        Some(file) => {
                            let (text, source) = drawing(&file)?;
                            let read = painted(&text, &source)?;
                            left = read.left;
                            Some(read.shapes)
                        }
                        None => None,
                    };
                    let pairs = recolour
                        .iter()
                        .map(|pair| {
                            pair.split_once('=')
                                .map(|(from, to)| [from.trim().to_owned(), to.trim().to_owned()])
                                .ok_or_else(|| {
                                    format!("--recolour is FROM=TO, and `{pair}` is not")
                                })
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    EnclosureOp::ArtPart {
                        id,
                        part: part.unwrap_or_default(),
                        by: match by {
                            Some(by) => Some(lengths(&by, "how far across and down: 2,-1.5")?),
                            None => None,
                        },
                        recolour: Some(pairs).filter(|pairs| !pairs.is_empty()),
                        shapes,
                        to,
                        remove: remove.then_some(true),
                    }
                }
                ArtCommand::Image {
                    id,
                    panel,
                    file,
                    at,
                    size,
                } => {
                    let place = match (at, size) {
                        (Some(at), Some(size)) => Some((
                            place(&at)?,
                            lengths(&size, "a size across and down: 40x30")?,
                        )),
                        _ => None,
                    };
                    image(&projects, chosen, &id, &panel, &file, place).await?
                }
                ArtCommand::Brief {
                    said,
                    subject,
                    mood,
                    dominant,
                } => EnclosureOp::ArtBrief {
                    said,
                    subject,
                    mood,
                    dominant,
                },
                ArtCommand::Choose { id, back } => EnclosureOp::ArtChoose {
                    id,
                    back: back.then_some(true),
                },
                ArtCommand::Discard { ids } => EnclosureOp::ArtDiscard { ids },
                ArtCommand::Compare { .. }
                | ArtCommand::Suits
                | ArtCommand::Measure
                | ArtCommand::Families
                | ArtCommand::Generate { .. }
                | ArtCommand::Models
                | ArtCommand::Candidates
                | ArtCommand::Candidate { .. }
                | ArtCommand::Look { .. } => unreachable!("told above"),
                ArtCommand::Scale {
                    what,
                    id,
                    radius,
                    ticks,
                    from,
                    to,
                    colour,
                } => {
                    let (_, found, _, _) = shown(&projects, chosen, &[]).await?;
                    let panel = found
                        .items
                        .iter()
                        .find(|item| item.what == what)
                        .map(|item| item.panel.clone())
                        .ok_or_else(|| format!("{what} is on no panel: place it first"))?;
                    art(
                        id.unwrap_or_else(|| format!("scale-{what}")),
                        panel,
                        colour,
                        Drawn::Scale {
                            what,
                            radius: mm(radius.unwrap_or(8.5)),
                            ticks: ticks.unwrap_or(11),
                            from,
                            to,
                        },
                    )
                }
                ArtCommand::Line {
                    id,
                    panel,
                    from,
                    to,
                    width,
                    colour,
                } => art(
                    id,
                    panel,
                    colour,
                    Drawn::Line {
                        from: place(&from)?,
                        to: place(&to)?,
                        width: mm(width.unwrap_or(0.3)),
                    },
                ),
                ArtCommand::Rect {
                    id,
                    panel,
                    at,
                    size,
                    width,
                    colour,
                } => art(
                    id,
                    panel,
                    colour,
                    Drawn::Rect {
                        at: place(&at)?,
                        size: lengths(&size, "a size across and down: 30x12")?,
                        width: length(width),
                    },
                ),
                ArtCommand::Circle {
                    id,
                    panel,
                    at,
                    radius,
                    width,
                    colour,
                } => art(
                    id,
                    panel,
                    colour,
                    Drawn::Circle {
                        at: place(&at)?,
                        radius: mm(radius),
                        width: length(width),
                    },
                ),
                ArtCommand::Graphic {
                    id,
                    panel,
                    at,
                    size,
                    file,
                    colour,
                    may_be_cut,
                } => {
                    let (op, not_taken) = graphic(&id, &panel, place(&at)?, &size, &file, colour)?;
                    left = not_taken;
                    if may_be_cut {
                        after = Some(EnclosureOp::ArtCut {
                            ids: vec![id],
                            may: true,
                        });
                    }
                    op
                }
                ArtCommand::Cut { ids, not } => EnclosureOp::ArtCut { ids, may: !not },
                ArtCommand::Move { by, ids } => EnclosureOp::ArtMove {
                    ids,
                    by: lengths(&by, "how far across and down: 2,-1.5")?,
                },
                ArtCommand::Align { edge, ids } => EnclosureOp::ArtAlign { ids, edge },
                ArtCommand::Colours { colour, ink } => EnclosureOp::ArtColours { colour, ink },
                ArtCommand::First { title, font } => EnclosureOp::ArtFirst { title, font },
                ArtCommand::Remove { ids } => EnclosureOp::Unart { ids },
            };
            let ops: Vec<EnclosureOp> = std::iter::once(op).chain(after).collect();
            let (project, mut said) = edit(&projects, chosen, &ops).await?;
            said.extend(left);
            if target.json {
                println!("{:#}", json!({ "project": project, "result": said }));
            } else {
                println!("{project}: {}", said.join("; "));
            }
            return Ok(ExitCode::SUCCESS);
        }
        EnclosureCommand::Export { directory, art } => {
            let (project, wrote) = export(&projects, chosen, &directory, &art).await?;
            if target.json {
                let files: Vec<_> = wrote
                    .iter()
                    .map(|(file, about)| json!({ "file": file, "about": about }))
                    .collect();
                println!("{:#}", json!({ "project": project, "files": files }));
            } else {
                print!("{}", exported_text(&project, &wrote));
            }
            return Ok(ExitCode::SUCCESS);
        }
        EnclosureCommand::Box { name } => EnclosureOp::Box { name },
        EnclosureCommand::Shape {
            kind,
            size,
            thickness,
        } => EnclosureOp::Shape {
            kind,
            size: lengths(
                &size,
                "a size across, from back to front and high: 430x200x60",
            )?,
            thickness: mm(thickness),
        },
        EnclosureCommand::Material { id, finish } => EnclosureOp::Material { id, finish },
        EnclosureCommand::Mains { powered } => EnclosureOp::Mains {
            powered: match powered.as_str() {
                "yes" => Some(true),
                "no" => Some(false),
                _ => None,
            },
        },
        EnclosureCommand::Board {
            at,
            under,
            tall,
            none,
        } => EnclosureOp::Board {
            at: match at.filter(|_| !none) {
                Some(at) => Some(lengths(&at, "a place across and down: 12,8")?),
                None => None,
            },
            under: length(under),
            tall: length(tall),
        },
        EnclosureCommand::Place {
            what,
            panel,
            at,
            kind,
            drill,
            size,
            pitch,
            body,
            behind,
        } => EnclosureOp::Place {
            what,
            panel,
            at: lengths(&at, "a place across and down: 30,20")?,
            kind,
            drill: length(drill),
            size: match size {
                Some(size) => Some(lengths(&size, "a width and a height: 60x30")?),
                None => None,
            },
            pitch: length(pitch),
            body: length(body),
            behind: length(behind),
        },
        EnclosureCommand::PlaceAll => EnclosureOp::PlaceAll,
        EnclosureCommand::Refit => EnclosureOp::Refit,
        EnclosureCommand::Remove { what } => EnclosureOp::Remove { what },
        EnclosureCommand::Finish {
            what,
            colour,
            made_of,
            gloss,
        } => EnclosureOp::Finish {
            what,
            colour,
            made_of,
            gloss,
        },
        EnclosureCommand::Knob {
            what,
            knob,
            shaft,
            colour,
        } => {
            // With a colour it is two changes, made together or not at
            // all.
            let mut ops = Vec::new();
            if knob.is_some() || shaft.is_some() || colour.is_none() {
                ops.push(EnclosureOp::Knob {
                    what: what.clone(),
                    knob,
                    shaft,
                });
            }
            if colour.is_some() {
                ops.push(EnclosureOp::Finish {
                    what: Some(what),
                    colour,
                    made_of: None,
                    gloss: None,
                });
            }
            let (project, said) = edit(&projects, chosen, &ops).await?;
            if target.json {
                println!("{:#}", json!({ "project": project, "result": said }));
            } else {
                println!("{project}: {}", said.join("; "));
            }
            return Ok(ExitCode::SUCCESS);
        }
        EnclosureCommand::Legend {
            panel,
            at,
            text,
            height,
        } => EnclosureOp::Legend {
            panel,
            at: lengths(&at, "a place across and down: 30,20")?,
            text,
            height: length(height),
        },
        EnclosureCommand::Unlegend { panel, text } => EnclosureOp::Unlegend { panel, text },
    };
    let (project, said) = edit(&projects, chosen, &[op]).await?;
    if target.json {
        println!("{:#}", json!({ "project": project, "result": said }));
    } else {
        println!("{project}: {}", said.join("; "));
    }
    Ok(ExitCode::SUCCESS)
}

/// What is known of one standard box, or of them all, as the command
/// and the tool say it.
pub(crate) fn boxes_text(name: Option<&str>) -> Result<String, Failure> {
    use daudio_core::board::boxes::{BOXES, box_named};
    match name {
        Some(name) => Ok(box_named(name)
            .ok_or_else(|| {
                format!(
                    "there is no record of a box called `{name}`; there are: {}",
                    BOXES
                        .iter()
                        .map(|known| known.name)
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            })?
            .text()),
        None => Ok(BOXES
            .iter()
            .map(|known| known.text())
            .collect::<Vec<_>>()
            .join("\n")),
    }
}
