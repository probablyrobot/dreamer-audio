//! Lettering of our own, for artwork: letters made of strokes, so that
//! what is printed is paths and no font has to be had by whoever prints
//! it, and none is added to the repository.
//!
//! `deco` is capitals and figures of one stroke weight in the manner of
//! the 1920s and 30s: round letters that are whole circles, and a low
//! waist. It is drawn here, by us, from lines and arcs; it is no copy of
//! a typeface.

/// The lettering there is: its name and what it is.
pub const FONTS: [(&str, &str); 2] = [
    (
        "sans",
        "the sans-serif of the computer that draws it: turn it to outlines before it is printed",
    ),
    (
        "deco",
        "ours: capitals and figures of one stroke weight, round letters whole circles and a \
         low waist; strokes, so it is paths wherever it goes",
    ),
];

/// How wide a stroke of `deco` is, in thousandths of its height.
pub const WEIGHT: i32 = 90;
/// The space between two letters, in thousandths of the height.
pub const BETWEEN: i32 = 220;
/// Where the low bars are, in thousandths of the height.
const WAIST: f64 = 0.34;

/// A stroke: points in a letter's own space, across from its left and
/// up from its foot, in parts of its height.
type Stroke = Vec<[f64; 2]>;

fn line(points: &[[f64; 2]]) -> Stroke {
    points.to_vec()
}

/// Part of an ellipse, from one angle to another in degrees,
/// anticlockwise from the right with up as up.
fn arc(centre: [f64; 2], radii: [f64; 2], from: f64, to: f64) -> Stroke {
    let steps = ((to - from).abs() / 10.0).ceil().max(1.0) as usize;
    (0..=steps)
        .map(|step| {
            let angle = (from + (to - from) * step as f64 / steps as f64).to_radians();
            [
                centre[0] + radii[0] * angle.cos(),
                centre[1] + radii[1] * angle.sin(),
            ]
        })
        .collect()
}

/// Strokes joined end to end into one.
fn joined(parts: &[Stroke]) -> Stroke {
    let mut all: Stroke = Vec::new();
    for part in parts {
        for point in part {
            if all.last().is_none_or(|last| {
                (last[0] - point[0]).abs() > 1e-9 || (last[1] - point[1]).abs() > 1e-9
            }) {
                all.push(*point);
            }
        }
    }
    all
}

/// A letter of `deco`: how wide it is and its strokes. None for a sign
/// it has not.
fn deco(sign: char) -> Option<(f64, Vec<Stroke>)> {
    let w = WAIST;
    let bowl = |stem: bool| {
        // The bowl of P, R and B: out from the stem's top, round, and
        // back to the stem above the waist.
        let mut strokes = vec![joined(&[
            line(&[[0.0, 1.0], [0.28, 1.0]]),
            arc([0.28, 0.69], [0.31, 0.31], 90.0, -90.0),
            line(&[[0.28, 0.38], [0.0, 0.38]]),
        ])];
        if stem {
            strokes.push(line(&[[0.0, 0.0], [0.0, 1.0]]));
        }
        strokes
    };
    Some(match sign.to_ascii_uppercase() {
        ' ' => (0.3, Vec::new()),
        'A' => (
            0.72,
            vec![
                line(&[[0.0, 0.0], [0.36, 1.0], [0.72, 0.0]]),
                line(&[[0.36 * w, w], [0.72 - 0.36 * w, w]]),
            ],
        ),
        'B' => {
            let mut strokes = bowl(true);
            strokes.push(joined(&[
                line(&[[0.0, 0.38], [0.36, 0.38]]),
                arc([0.36, 0.19], [0.24, 0.19], 90.0, -90.0),
                line(&[[0.36, 0.0], [0.0, 0.0]]),
            ]));
            (0.6, strokes)
        }
        'C' => (0.86, vec![arc([0.5, 0.5], [0.5, 0.5], 45.0, 315.0)]),
        'D' => (
            0.68,
            vec![joined(&[
                line(&[[0.0, 0.0], [0.0, 1.0], [0.18, 1.0]]),
                arc([0.18, 0.5], [0.5, 0.5], 90.0, -90.0),
                line(&[[0.18, 0.0], [0.0, 0.0]]),
            ])],
        ),
        'E' => (
            0.5,
            vec![
                line(&[[0.5, 1.0], [0.0, 1.0], [0.0, 0.0], [0.5, 0.0]]),
                line(&[[0.0, w], [0.4, w]]),
            ],
        ),
        'F' => (
            0.5,
            vec![
                line(&[[0.5, 1.0], [0.0, 1.0], [0.0, 0.0]]),
                line(&[[0.0, w], [0.4, w]]),
            ],
        ),
        'G' => (
            1.0,
            vec![joined(&[
                arc([0.5, 0.5], [0.5, 0.5], 45.0, 360.0),
                line(&[[1.0, 0.5], [0.56, 0.5]]),
            ])],
        ),
        'H' => (
            0.62,
            vec![
                line(&[[0.0, 0.0], [0.0, 1.0]]),
                line(&[[0.62, 0.0], [0.62, 1.0]]),
                line(&[[0.0, w], [0.62, w]]),
            ],
        ),
        'I' => (0.0, vec![line(&[[0.0, 0.0], [0.0, 1.0]])]),
        'J' => (
            0.42,
            vec![joined(&[
                line(&[[0.42, 1.0], [0.42, 0.21]]),
                arc([0.21, 0.21], [0.21, 0.21], 0.0, -180.0),
            ])],
        ),
        'K' => (
            0.58,
            vec![
                line(&[[0.0, 0.0], [0.0, 1.0]]),
                line(&[[0.0, w], [0.58, 1.0]]),
                line(&[[0.16, 0.52], [0.58, 0.0]]),
            ],
        ),
        'L' => (0.46, vec![line(&[[0.0, 1.0], [0.0, 0.0], [0.46, 0.0]])]),
        'M' => (
            0.86,
            vec![line(&[
                [0.0, 0.0],
                [0.0, 1.0],
                [0.43, 0.2],
                [0.86, 1.0],
                [0.86, 0.0],
            ])],
        ),
        'N' => (
            0.64,
            vec![line(&[[0.0, 0.0], [0.0, 1.0], [0.64, 0.0], [0.64, 1.0]])],
        ),
        'O' => (1.0, vec![arc([0.5, 0.5], [0.5, 0.5], 0.0, 360.0)]),
        'P' => (0.59, bowl(true)),
        'Q' => (
            1.0,
            vec![
                arc([0.5, 0.5], [0.5, 0.5], 0.0, 360.0),
                line(&[[0.62, 0.24], [0.98, -0.08]]),
            ],
        ),
        'R' => {
            let mut strokes = bowl(true);
            strokes.push(line(&[[0.28, 0.38], [0.6, 0.0]]));
            (0.6, strokes)
        }
        'S' => (
            0.54,
            vec![joined(&[
                arc([0.27, 0.74], [0.26, 0.26], 30.0, 270.0),
                arc([0.27, 0.24], [0.27, 0.24], 90.0, -150.0),
            ])],
        ),
        'T' => (
            0.62,
            vec![
                line(&[[0.0, 1.0], [0.62, 1.0]]),
                line(&[[0.31, 1.0], [0.31, 0.0]]),
            ],
        ),
        'U' => (
            0.62,
            vec![joined(&[
                line(&[[0.0, 1.0], [0.0, 0.31]]),
                arc([0.31, 0.31], [0.31, 0.31], 180.0, 360.0),
                line(&[[0.62, 0.31], [0.62, 1.0]]),
            ])],
        ),
        'V' => (0.68, vec![line(&[[0.0, 1.0], [0.34, 0.0], [0.68, 1.0]])]),
        'W' => (
            0.96,
            vec![line(&[
                [0.0, 1.0],
                [0.24, 0.0],
                [0.48, 0.8],
                [0.72, 0.0],
                [0.96, 1.0],
            ])],
        ),
        'X' => (
            0.62,
            vec![
                line(&[[0.0, 1.0], [0.62, 0.0]]),
                line(&[[0.62, 1.0], [0.0, 0.0]]),
            ],
        ),
        'Y' => (
            0.64,
            vec![
                line(&[[0.0, 1.0], [0.32, 0.42], [0.64, 1.0]]),
                line(&[[0.32, 0.42], [0.32, 0.0]]),
            ],
        ),
        'Z' => (
            0.58,
            vec![line(&[[0.0, 1.0], [0.58, 1.0], [0.0, 0.0], [0.58, 0.0]])],
        ),
        '0' => (0.56, vec![arc([0.28, 0.5], [0.28, 0.5], 0.0, 360.0)]),
        '1' => (0.28, vec![line(&[[0.0, 0.78], [0.28, 1.0], [0.28, 0.0]])]),
        '2' => (
            0.56,
            vec![joined(&[
                arc([0.28, 0.72], [0.28, 0.28], 160.0, -45.0),
                line(&[[0.0, 0.0], [0.56, 0.0]]),
            ])],
        ),
        '3' => (
            0.56,
            vec![joined(&[
                arc([0.27, 0.74], [0.26, 0.26], 150.0, -90.0),
                arc([0.27, 0.24], [0.29, 0.24], 90.0, -150.0),
            ])],
        ),
        '4' => (
            0.56,
            vec![line(&[[0.42, 0.0], [0.42, 1.0], [0.0, 0.3], [0.56, 0.3]])],
        ),
        '5' => (
            0.56,
            vec![joined(&[
                line(&[[0.5, 1.0], [0.1, 1.0], [0.07, 0.56]]),
                arc([0.26, 0.3], [0.3, 0.3], 130.0, -150.0),
            ])],
        ),
        '6' => (
            0.56,
            vec![joined(&[
                line(&[[0.44, 1.0], [0.16, 0.7], [0.02, 0.42]]),
                arc([0.28, 0.3], [0.28, 0.3], 180.0, -180.0),
            ])],
        ),
        '7' => (0.56, vec![line(&[[0.0, 1.0], [0.56, 1.0], [0.18, 0.0]])]),
        '8' => (
            0.56,
            vec![
                arc([0.28, 0.74], [0.25, 0.26], 0.0, 360.0),
                arc([0.28, 0.24], [0.28, 0.24], 0.0, 360.0),
            ],
        ),
        '9' => (
            0.56,
            vec![joined(&[
                arc([0.28, 0.7], [0.28, 0.3], 0.0, 360.0),
                line(&[[0.54, 0.58], [0.4, 0.3], [0.12, 0.0]]),
            ])],
        ),
        '-' => (0.4, vec![line(&[[0.0, w], [0.4, w]])]),
        '+' => (
            0.4,
            vec![
                line(&[[0.0, 0.4], [0.4, 0.4]]),
                line(&[[0.2, 0.2], [0.2, 0.6]]),
            ],
        ),
        '/' => (0.4, vec![line(&[[0.0, 0.0], [0.4, 1.0]])]),
        '.' => (0.0, vec![line(&[[0.0, 0.0], [0.0, 0.02]])]),
        ':' => (
            0.0,
            vec![
                line(&[[0.0, 0.0], [0.0, 0.02]]),
                line(&[[0.0, 0.5], [0.0, 0.52]]),
            ],
        ),
        '!' => (
            0.0,
            vec![
                line(&[[0.0, 0.3], [0.0, 1.0]]),
                line(&[[0.0, 0.0], [0.0, 0.02]]),
            ],
        ),
        '\'' => (0.0, vec![line(&[[0.0, 0.8], [0.0, 1.0]])]),
        _ => return None,
    })
}

/// What of a text `deco` cannot write, each sign once.
pub fn unwritten(text: &str) -> Vec<char> {
    let mut found: Vec<char> = Vec::new();
    for sign in text.chars() {
        if deco(sign).is_none() && !found.contains(&sign) {
            found.push(sign);
        }
    }
    found
}

/// How wide a text of `deco` is at a height, its stroke's weight with
/// it, in micrometres.
pub fn width(text: &str, height: i32) -> i32 {
    let h = f64::from(height);
    let mut wide = 0.0;
    let mut signs = 0;
    for sign in text.chars() {
        if let Some((w, _)) = deco(sign) {
            wide += w;
            signs += 1;
        }
    }
    let between = f64::from(BETWEEN) / 1000.0 * f64::from((signs - 1).max(0));
    ((wide + between + f64::from(WEIGHT) / 1000.0) * h).round() as i32
}

/// A text of `deco` as strokes on a panel: its foot at `at` from its
/// left end, `height` tall, in micrometres, the panel's down being
/// down. A sign it has not is left out: `unwritten` says which.
pub fn strokes(text: &str, at: [i32; 2], height: i32) -> Vec<Vec<[i32; 2]>> {
    let h = f64::from(height);
    let half = f64::from(WEIGHT) / 2000.0;
    let mut left = half;
    let mut found = Vec::new();
    for sign in text.chars() {
        let Some((w, strokes)) = deco(sign) else {
            continue;
        };
        for stroke in strokes {
            found.push(
                stroke
                    .iter()
                    .map(|[x, y]| {
                        [
                            at[0] + ((left + x) * h).round() as i32,
                            at[1] - (y * h).round() as i32,
                        ]
                    })
                    .collect(),
            );
        }
        left += w + f64::from(BETWEEN) / 1000.0;
    }
    found
}
