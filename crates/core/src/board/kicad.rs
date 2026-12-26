//! Reading a KiCad footprint file (`.kicad_mod`).
//!
//! Only what a board here needs is taken: the pads with their names,
//! places, shapes, sizes and holes, the lines of the front silkscreen,
//! and the front courtyard. Text, 3D models, paste and mask are not. A
//! file is data: nothing in it is run or followed anywhere.

use super::footprint::{Footprint, Pad, mm, name_problem};

/// A piece of an S-expression: a word, or a list of pieces.
#[derive(Debug, Clone, PartialEq)]
enum Piece {
    Word(String),
    List(Vec<Piece>),
}

/// The largest file read: a footprint is a few kilobytes.
const LARGEST: usize = 2_000_000;
/// How deep lists may nest.
const DEEPEST: usize = 64;

fn pieces(text: &str) -> Result<Piece, String> {
    if text.len() > LARGEST {
        return Err("the file is larger than 2 MB: that is not one footprint".to_owned());
    }
    let mut stack: Vec<Vec<Piece>> = Vec::new();
    let mut top: Option<Piece> = None;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '(' => {
                if top.is_some() {
                    return Err("there is something after the footprint's closing bracket".into());
                }
                if stack.len() >= DEEPEST {
                    return Err("its lists are nested too deep to be a footprint".to_owned());
                }
                stack.push(Vec::new());
            }
            ')' => {
                let done = stack.pop().ok_or("a closing bracket has no opening one")?;
                match stack.last_mut() {
                    Some(parent) => parent.push(Piece::List(done)),
                    None => top = Some(Piece::List(done)),
                }
            }
            '"' => {
                let mut word = String::new();
                loop {
                    match chars.next() {
                        None => return Err("a quoted text does not end".to_owned()),
                        Some('"') => break,
                        Some('\\') => word.extend(chars.next()),
                        Some(other) => word.push(other),
                    }
                }
                stack
                    .last_mut()
                    .ok_or("the file does not start with a bracket")?
                    .push(Piece::Word(word));
            }
            c if c.is_whitespace() => {}
            c => {
                let mut word = String::from(c);
                while let Some(&next) = chars.peek() {
                    if next.is_whitespace() || next == '(' || next == ')' {
                        break;
                    }
                    word.push(next);
                    chars.next();
                }
                stack
                    .last_mut()
                    .ok_or("the file does not start with a bracket")?
                    .push(Piece::Word(word));
            }
        }
    }
    if !stack.is_empty() {
        return Err("a bracket is not closed".to_owned());
    }
    top.ok_or_else(|| "the file is empty".to_owned())
}

impl Piece {
    fn list(&self) -> Option<&[Piece]> {
        match self {
            Self::List(list) => Some(list),
            Self::Word(_) => None,
        }
    }

    fn word(&self) -> Option<&str> {
        match self {
            Self::Word(word) => Some(word),
            Self::List(_) => None,
        }
    }
}

/// What a list is called: its first word.
fn head(list: &[Piece]) -> &str {
    list.first().and_then(Piece::word).unwrap_or_default()
}

/// The lists called `name` directly inside `list`.
fn children<'a>(list: &'a [Piece], name: &'a str) -> impl Iterator<Item = &'a [Piece]> {
    list.iter()
        .filter_map(Piece::list)
        .filter(move |child| head(child) == name)
}

/// The numbers after a list's name, in millimetres, as micrometres.
fn lengths(list: &[Piece]) -> Vec<i32> {
    list.iter()
        .skip(1)
        .filter_map(Piece::word)
        .filter_map(|word| word.parse::<f64>().ok())
        .filter(|value| value.is_finite() && value.abs() < 2000.0)
        .map(mm)
        .collect()
}

fn pair(list: &[Piece], name: &str) -> Option<[i32; 2]> {
    let found = lengths(children(list, name).next()?);
    (found.len() >= 2).then(|| [found[0], found[1]])
}

/// Whether one of a list's layers is `layer`.
fn on(list: &[Piece], layer: &str) -> bool {
    children(list, "layer")
        .chain(children(list, "layers"))
        .any(|layers| layers.iter().skip(1).any(|word| word.word() == Some(layer)))
}

/// A footprint from the text of a KiCad footprint file.
pub fn from_kicad(text: &str) -> Result<Footprint, String> {
    let top = pieces(text)?;
    let list = top.list().unwrap_or_default();
    if !matches!(head(list), "footprint" | "module") {
        return Err(
            "it is not a KiCad footprint: such a file starts with `(footprint` or `(module`"
                .to_owned(),
        );
    }
    let given = list.get(1).and_then(Piece::word).unwrap_or_default();
    // A name as a library has it, `Library:Name`, is the name.
    let name: String = given
        .rsplit(':')
        .next()
        .unwrap_or_default()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+') {
                c
            } else {
                '_'
            }
        })
        .take(64)
        .collect();
    if let Some(problem) = name_problem(&name) {
        return Err(problem);
    }
    let about: String = children(list, "descr")
        .next()
        .and_then(|descr| descr.get(1))
        .and_then(Piece::word)
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .take(200)
        .collect();

    let mut pads = Vec::new();
    let mut holes = Vec::new();
    for pad in children(list, "pad") {
        let name = pad.get(1).and_then(Piece::word).unwrap_or_default();
        let kind = pad.get(2).and_then(Piece::word).unwrap_or_default();
        let shape = pad.get(3).and_then(Piece::word).unwrap_or_default();
        let place = children(pad, "at").next().map(lengths).unwrap_or_default();
        let (Some(&x), Some(&y)) = (place.first(), place.get(1)) else {
            return Err(format!("pad {name} has no place"));
        };
        // The third number of a place is a turn, in degrees and not a
        // length: a quarter turn swaps the pad's sides.
        let quarter = children(pad, "at")
            .next()
            .and_then(|at| at.get(3))
            .and_then(Piece::word)
            .and_then(|turn| turn.parse::<f64>().ok())
            .is_some_and(|turn| (turn.abs() % 180.0 - 90.0).abs() < 1.0);
        let Some(mut size) = pair(pad, "size") else {
            return Err(format!("pad {name} has no size"));
        };
        if quarter {
            size.swap(0, 1);
        }
        let drill = children(pad, "drill")
            .next()
            .map(lengths)
            .unwrap_or_default();
        // An oval hole is as wide as its narrower side for our purposes.
        let drill = drill.iter().copied().min().unwrap_or(0);
        match kind {
            "np_thru_hole" => {
                if drill > 0 {
                    holes.push([x, y, drill]);
                }
            }
            "thru_hole" | "smd" => {
                if kind == "smd" && !on(pad, "F.Cu") && !on(pad, "*.Cu") {
                    // Paste or mask alone is not a pad.
                    continue;
                }
                if name.is_empty() {
                    return Err("it has a copper pad with no name".to_owned());
                }
                pads.push(Pad {
                    name: name.to_owned(),
                    at: [x, y],
                    shape: match shape {
                        "circle" => "round",
                        "oval" => "oval",
                        _ => "rect",
                    }
                    .to_owned(),
                    size,
                    drill: if kind == "smd" { 0 } else { drill },
                });
            }
            // A connector's fingers and the like: not for this.
            other => return Err(format!("pad {name} is a `{other}` pad, which is not read")),
        }
    }

    let mut lines = Vec::new();
    let mut circles = Vec::new();
    let mut yard: Option<[i32; 4]> = None;
    let mut grow = |x: i32, y: i32| {
        let yard = yard.get_or_insert([x, y, x, y]);
        *yard = [
            yard[0].min(x),
            yard[1].min(y),
            yard[2].max(x),
            yard[3].max(y),
        ];
    };
    for shape in list.iter().filter_map(Piece::list) {
        let (silk, court) = (on(shape, "F.SilkS"), on(shape, "F.CrtYd"));
        if !silk && !court {
            continue;
        }
        match head(shape) {
            "fp_line" | "fp_rect" => {
                let (Some(a), Some(b)) = (pair(shape, "start"), pair(shape, "end")) else {
                    continue;
                };
                if court {
                    grow(a[0], a[1]);
                    grow(b[0], b[1]);
                } else if head(shape) == "fp_line" {
                    lines.push([a[0], a[1], b[0], b[1]]);
                } else {
                    lines.extend([
                        [a[0], a[1], b[0], a[1]],
                        [b[0], a[1], b[0], b[1]],
                        [b[0], b[1], a[0], b[1]],
                        [a[0], b[1], a[0], a[1]],
                    ]);
                }
            }
            "fp_circle" => {
                let (Some(centre), Some(end)) = (pair(shape, "center"), pair(shape, "end")) else {
                    continue;
                };
                let radius = f64::from(end[0] - centre[0])
                    .hypot(f64::from(end[1] - centre[1]))
                    .round() as i32;
                if court {
                    grow(centre[0] - radius, centre[1] - radius);
                    grow(centre[0] + radius, centre[1] + radius);
                } else if radius > 0 {
                    circles.push([centre[0], centre[1], radius]);
                }
            }
            "fp_poly" if court => {
                for points in children(shape, "pts") {
                    for point in children(points, "xy") {
                        if let [x, y, ..] = lengths(point)[..] {
                            grow(x, y);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    // With no courtyard drawn: a quarter of a millimetre around the pads
    // and the outline.
    let courtyard = yard.unwrap_or_else(|| {
        let mut all = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
        let mut take = |x: i32, y: i32| {
            all = [all[0].min(x), all[1].min(y), all[2].max(x), all[3].max(y)];
        };
        for pad in &pads {
            take(pad.at[0] - pad.size[0] / 2, pad.at[1] - pad.size[1] / 2);
            take(pad.at[0] + pad.size[0] / 2, pad.at[1] + pad.size[1] / 2);
        }
        for line in &lines {
            take(line[0], line[1]);
            take(line[2], line[3]);
        }
        for circle in &circles {
            take(circle[0] - circle[2], circle[1] - circle[2]);
            take(circle[0] + circle[2], circle[1] + circle[2]);
        }
        [
            all[0] - 250,
            all[1] - 250,
            all[2].saturating_add(250),
            all[3].saturating_add(250),
        ]
    });

    let footprint = Footprint {
        name,
        about,
        pads,
        courtyard,
        lines,
        circles,
        holes,
        source: String::new(),
        panel: None,
        licence: String::new(),
    };
    match footprint.problems().into_iter().next() {
        Some(problem) => Err(problem),
        None => Ok(footprint),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A footprint written for this test in KiCad's form: a two-pin
    /// header, with a mounting hole and a pad that is paste only.
    const HEADER: &str = r#"(footprint "Ours:Header 1x02 (test)" (version 20221018) (generator test)
  (layer "F.Cu")
  (descr "Two pins, a tenth of an inch apart")
  (fp_text reference "REF**" (at 0 -2.3) (layer "F.SilkS") (effects (font (size 1 1))))
  (fp_line (start -1.33 -1.33) (end 1.33 -1.33) (layer "F.SilkS") (width 0.12))
  (fp_rect (start -1.33 -1.33) (end 1.33 3.87) (layer "F.SilkS") (width 0.12))
  (fp_circle (center 0 1.27) (end 0.5 1.27) (layer "F.SilkS") (width 0.12))
  (fp_line (start -1.8 -1.8) (end 1.8 -1.8) (layer "F.CrtYd") (width 0.05))
  (fp_line (start 1.8 -1.8) (end 1.8 4.35) (layer "F.CrtYd") (width 0.05))
  (fp_line (start -1.8 4.35) (end -1.8 -1.8) (layer "F.CrtYd") (width 0.05))
  (fp_line (start -3 -3) (end 3 3) (layer "F.Fab") (width 0.1))
  (pad "1" thru_hole rect (at 0 0) (size 1.7 1.7) (drill 1) (layers "*.Cu" "*.Mask"))
  (pad "2" thru_hole oval (at 0 2.54 90) (size 2.4 1.7) (drill oval 1 1.4) (layers "*.Cu" "*.Mask"))
  (pad "" np_thru_hole circle (at 5 0) (size 3.2 3.2) (drill 3.2) (layers "*.Cu" "*.Mask"))
  (pad "" smd rect (at 0 6) (size 1 1) (layers "F.Paste"))
  (model "${KICAD6_3DMODEL_DIR}/x.wrl" (offset (xyz 0 0 0)))
)"#;

    #[test]
    fn a_kicad_footprint_gives_its_pads_outline_and_courtyard() {
        let footprint = from_kicad(HEADER).unwrap();
        assert_eq!(footprint.name, "Header_1x02__test_");
        assert_eq!(footprint.about, "Two pins, a tenth of an inch apart");
        assert_eq!(footprint.pads.len(), 2);
        assert_eq!(
            footprint.pads[0],
            Pad {
                name: "1".to_owned(),
                at: [0, 0],
                shape: "rect".to_owned(),
                size: [1700, 1700],
                drill: 1000,
            }
        );
        // A quarter turn swaps the second pad's sides.
        assert_eq!(footprint.pads[1].at, [0, 2540]);
        assert_eq!(footprint.pads[1].shape, "oval");
        assert_eq!(footprint.pads[1].size, [1700, 2400]);
        assert_eq!(footprint.pads[1].drill, 1000);
        assert_eq!(footprint.holes, [[5000, 0, 3200]]);
        // One line, the four of the rectangle, and the circle; nothing of
        // the fabrication layer or the text.
        assert_eq!(footprint.lines.len(), 5);
        assert_eq!(footprint.circles, [[0, 1270, 500]]);
        assert_eq!(footprint.courtyard, [-1800, -1800, 1800, 4350]);
        assert_eq!(footprint.problems(), Vec::<String>::new());
    }

    #[test]
    fn an_older_file_and_one_with_no_courtyard_are_read_too() {
        let old = "(module R_0805 (layer F.Cu)\n  (pad 1 smd rect (at -0.95 0) (size 0.7 1.3) \
                   (layers F.Cu F.Paste F.Mask))\n  (pad 2 smd rect (at 0.95 0) (size 0.7 1.3) \
                   (layers F.Cu F.Paste F.Mask)))";
        let footprint = from_kicad(old).unwrap();
        assert_eq!(footprint.name, "R_0805");
        assert_eq!(footprint.pads[0].drill, 0);
        // A quarter of a millimetre around the pads.
        assert_eq!(footprint.courtyard, [-1550, -900, 1550, 900]);
    }

    #[test]
    fn what_is_not_a_footprint_is_refused_with_the_reason() {
        for (text, said) in [
            ("", "the file is empty"),
            ("(kicad_pcb (version 4))", "it is not a KiCad footprint"),
            (
                "(footprint \"x\" (pad \"1\" thru_hole",
                "a bracket is not closed",
            ),
            ("(footprint \"x\"))", "a closing bracket has no opening one"),
            (
                "(footprint \"x\") (more)",
                "something after the footprint's closing bracket",
            ),
            ("(footprint \"x\" \"unended)", "a quoted text does not end"),
            ("(footprint \"x\")", "it has no pads"),
            (
                "(footprint \"\" (pad 1 smd rect (at 0 0) (size 1 1) (layers F.Cu)))",
                "is not a name for a footprint",
            ),
            (
                "(footprint \"x\" (pad \"1\" thru_hole circle (size 1 1)))",
                "pad 1 has no place",
            ),
            (
                "(footprint \"x\" (pad \"1\" thru_hole circle (at 0 0)))",
                "pad 1 has no size",
            ),
            (
                "(footprint \"x\" (pad \"1\" thru_hole circle (at 0 0) (size 1 1) (drill 2)))",
                "leaves no copper around it",
            ),
            (
                "(footprint \"x\" (pad \"1\" connect rect (at 0 0) (size 1 1) (layers F.Cu)))",
                "is a `connect` pad, which is not read",
            ),
        ] {
            let refused = from_kicad(text).unwrap_err();
            assert!(refused.contains(said), "{text}: {refused}");
        }
        let deep = format!("{}footprint{}", "(".repeat(100), ")".repeat(100));
        assert!(from_kicad(&deep).unwrap_err().contains("nested too deep"));
    }
}
