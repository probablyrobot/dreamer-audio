//! How the solid enclosure is looked at, and a shaded picture of it.
//!
//! A look is where the eye is (turned about the box and raised over
//! it), how far the lid is lifted off, a cut through the box, and
//! whether its walls are seen through. The pane and a picture file take
//! the same look and the same triangles (`solid.rs`); the pane draws
//! them itself as the pointer turns them, and a picture is drawn here,
//! point by point, with what is nearer hiding what is further.

use serde::{Deserialize, Serialize};

use super::solid::{Model, Point, Solid};

/// How the box is looked at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Look {
    /// Degrees round the box from its front, and up over it: `[0, 0]`
    /// is the front seen level, `[0, 90]` the face from above.
    pub orbit: [i32; 2],
    /// How far the lid is lifted off, in micrometres.
    #[serde(default)]
    pub apart: i32,
    /// A cut: everything further along an axis than a place is left
    /// out. The axis is `x` (across), `y` (from the back) or `z` (down
    /// from the face).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<Section>,
    /// The walls seen through, to show what is inside.
    #[serde(default)]
    pub ghost: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Section {
    pub axis: char,
    pub at: i32,
}

/// The looks that have a name.
pub const LOOKS: [(&str, [i32; 2]); 7] = [
    ("three-quarter", [-35, 35]),
    ("top", [0, 90]),
    ("bottom", [0, -90]),
    ("front", [0, 0]),
    ("back", [180, 0]),
    ("left", [-90, 0]),
    ("right", [90, 0]),
];

impl Default for Look {
    fn default() -> Self {
        Self {
            orbit: LOOKS[0].1,
            apart: 0,
            section: None,
            ghost: false,
        }
    }
}

impl Look {
    /// What is wrong with it, if anything.
    pub fn problem(&self) -> Option<String> {
        let [round, up] = self.orbit;
        if !(-360..=360).contains(&round) || !(-90..=90).contains(&up) {
            return Some(
                "a look is turned -360 to 360 degrees round the box and raised -90 to 90 over it"
                    .to_owned(),
            );
        }
        if !(0..=500_000).contains(&self.apart) {
            return Some("the lid is lifted off by 0 to 500 mm".to_owned());
        }
        if let Some(section) = self.section
            && (!matches!(section.axis, 'x' | 'y' | 'z')
                || !(-1_000_000..=1_000_000).contains(&section.at))
        {
            return Some("a cut is at a place along x, y or z, as `x=30`".to_owned());
        }
        None
    }

    /// A named look, or `ROUND,UP` in degrees.
    pub fn orbit_of(text: &str) -> Result<[i32; 2], String> {
        if let Some((_, orbit)) = LOOKS.iter().find(|(name, _)| *name == text) {
            return Ok(*orbit);
        }
        let wrong = || {
            format!(
                "`{text}` is not a look: one is {}, or degrees round the box and up over it, \
                 as `-35,35`",
                LOOKS.map(|(name, _)| name).join(", ")
            )
        };
        let (round, up) = text.split_once(',').ok_or_else(wrong)?;
        let orbit = [
            round.trim().parse().map_err(|_| wrong())?,
            up.trim().parse().map_err(|_| wrong())?,
        ];
        let look = Self {
            orbit,
            ..Self::default()
        };
        look.problem().map_or(Ok(orbit), Err)
    }

    /// A cut as it is written: `x=30`, in millimetres.
    pub fn section_of(text: &str) -> Result<Section, String> {
        let wrong = || format!("`{text}` is not a cut: one is an axis and a place, as `x=30`");
        let (axis, at) = text.split_once('=').ok_or_else(wrong)?;
        let axis = match axis.trim() {
            "x" => 'x',
            "y" => 'y',
            "z" => 'z',
            _ => return Err(wrong()),
        };
        let at: f64 = at.trim().parse().map_err(|_| wrong())?;
        if !at.is_finite() || at.abs() > 1000.0 {
            return Err(wrong());
        }
        Ok(Section {
            axis,
            at: (at * 1000.0).round() as i32,
        })
    }

    /// As a sentence.
    pub fn said(&self) -> String {
        let [round, up] = self.orbit;
        let mut text = match LOOKS.iter().find(|(_, orbit)| *orbit == self.orbit) {
            Some((name, _)) => format!("seen {name}"),
            None => format!("turned {round} degrees round and raised {up}"),
        };
        if self.apart > 0 {
            text.push_str(&format!(", the lid {} off", super::said(self.apart)));
        }
        if let Some(section) = self.section {
            text.push_str(&format!(
                ", cut at {} = {}",
                section.axis,
                super::said(section.at)
            ));
        }
        if self.ghost {
            text.push_str(", the walls seen through");
        }
        text
    }
}

impl Solid {
    /// The edges that show: where two of its faces meet at more than a
    /// slight angle. Each as two of its points.
    pub fn edges(&self) -> Vec<[u32; 2]> {
        use std::collections::BTreeMap;
        let normal = |triangle: &[u32; 3]| -> [f64; 3] {
            let p = |index: u32| self.points[index as usize].map(f64::from);
            let (a, b, c) = (p(triangle[0]), p(triangle[1]), p(triangle[2]));
            let (u, v) = (
                [b[0] - a[0], b[1] - a[1], b[2] - a[2]],
                [c[0] - a[0], c[1] - a[1], c[2] - a[2]],
            );
            let n = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            let long = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-9);
            [n[0] / long, n[1] / long, n[2] / long]
        };
        let mut beside: BTreeMap<[u32; 2], Vec<[f64; 3]>> = BTreeMap::new();
        for triangle in &self.triangles {
            let n = normal(triangle);
            for at in 0..3 {
                let (a, b) = (triangle[at], triangle[(at + 1) % 3]);
                beside.entry([a.min(b), a.max(b)]).or_default().push(n);
            }
        }
        beside
            .into_iter()
            .filter(|(_, normals)| match normals.as_slice() {
                [a, b] => a[0] * b[0] + a[1] * b[1] + a[2] * b[2] < 0.94,
                _ => true,
            })
            .map(|(edge, _)| edge)
            .collect()
    }
}

/// A place in the box as the eye has it: to the right, up, and towards
/// the eye, in millimetres from the box's middle.
pub fn seen(point: Point, size: [i32; 3], orbit: [i32; 2]) -> [f64; 3] {
    let [x, y, z] = [0, 1, 2].map(|axis| f64::from(point[axis]) - f64::from(size[axis]) / 2.0);
    // The face is up, and the front is towards the eye.
    let (wx, wy, wz) = (x / 1000.0, -z / 1000.0, y / 1000.0);
    let (round, up) = (
        f64::from(orbit[0]).to_radians(),
        f64::from(orbit[1]).to_radians(),
    );
    let (rx, rz) = (
        wx * round.cos() - wz * round.sin(),
        wx * round.sin() + wz * round.cos(),
    );
    [
        rx,
        wy * up.cos() - rz * up.sin(),
        wy * up.sin() + rz * up.cos(),
    ]
}

/// A colour for each kind of solid: red, green, blue.
pub type Colours<'a> = &'a dyn Fn(&Solid) -> Surface;

/// How a solid is drawn: its colour, and how much of the light it gives
/// back as a sheen, from nothing to all of it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Surface {
    pub colour: [u8; 3],
    pub shine: f32,
}

/// How much of the light each gloss gives back as a sheen, and how
/// narrow the sheen is. These are ours, for the look of a picture: no
/// maker's finish is measured by them.
pub const SHINES: [(&str, f32); 3] = [("matte", 0.0), ("satin", 0.15), ("gloss", 0.4)];
pub const SHEEN: i32 = 16;

/// The sheen where a face with this facing is seen, in the eye's space:
/// most where the face lies half way between the light and the eye.
pub fn sheen(n: [f64; 3], light: [f64; 3]) -> f64 {
    let half = [light[0], light[1], light[2] + 1.0];
    let long = (half[0] * half[0] + half[1] * half[1] + half[2] * half[2]).sqrt();
    let toward = ((n[0] * half[0] + n[1] * half[1] + n[2] * half[2]) / long).max(0.0);
    toward.powi(SHEEN)
}

/// A picture to lay on a panel: points of red, green, blue and how
/// solid, row by row from the top.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Raster {
    pub width: u32,
    pub height: u32,
    pub points: Vec<u8>,
}

/// A shaded picture: `width` by `height` points of red, green, blue and
/// how solid, row by row from the top. The same model and look give the
/// same picture. `art` is the model's artwork as pictures, one for each
/// of its patches in their order; with none, the box is bare.
pub fn shade(
    model: &Model,
    look: &Look,
    [width, height]: [u32; 2],
    colours: Colours<'_>,
    ground: [u8; 3],
    art: &[Raster],
) -> Vec<u8> {
    // Drawn twice as large and brought down, so that edges are smooth.
    const FINE: u32 = 2;
    let (w, h) = ((width * FINE) as usize, (height * FINE) as usize);
    let mut colour = vec![
        [
            f32::from(ground[0]),
            f32::from(ground[1]),
            f32::from(ground[2])
        ];
        w * h
    ];
    let mut depth = vec![f32::MIN; w * h];

    // Everything in view, to fit the picture with a margin.
    let mut reach = 1e-6_f64;
    for solid in &model.solids {
        for point in &solid.points {
            let [sx, sy, _] = seen(*point, model.size, look.orbit);
            reach = reach
                .max(sx.abs() / f64::from(width))
                .max(sy.abs() / f64::from(height));
        }
    }
    let scale = 0.46 / reach * f64::from(FINE);
    let to_screen = |p: [f64; 3]| -> [f64; 3] {
        [
            w as f64 / 2.0 + p[0] * scale,
            h as f64 / 2.0 - p[1] * scale,
            p[2],
        ]
    };
    let cut = look.section.map(|section| {
        let axis = match section.axis {
            'x' => 0,
            'y' => 1,
            _ => 2,
        };
        (axis, f64::from(section.at))
    });
    // Light from over the eye's left shoulder, and some from everywhere.
    let light = {
        let l = [-0.45_f64, 0.65, 0.62];
        let long = (l[0] * l[0] + l[1] * l[1] + l[2] * l[2]).sqrt();
        [l[0] / long, l[1] / long, l[2] / long]
    };

    for solid in &model.solids {
        let surface = colours(solid);
        let base = surface.colour.map(f32::from);
        let through = look.ghost && matches!(solid.role, "wall" | "lid");
        let eyes: Vec<[f64; 3]> = solid
            .points
            .iter()
            .map(|point| to_screen(seen(*point, model.size, look.orbit)))
            .collect();
        for triangle in &solid.triangles {
            let [a, b, c] = triangle.map(|index| eyes[index as usize]);
            let along = triangle.map(|index| {
                cut.map_or(0.0, |(axis, _)| {
                    f64::from(solid.points[index as usize][axis])
                })
            });
            // Its facing, in the eye's space (the screen's y runs down).
            let n = {
                let (u, v) = (
                    [b[0] - a[0], a[1] - b[1], (b[2] - a[2]) * scale],
                    [c[0] - a[0], a[1] - c[1], (c[2] - a[2]) * scale],
                );
                let n = [
                    u[1] * v[2] - u[2] * v[1],
                    u[2] * v[0] - u[0] * v[2],
                    u[0] * v[1] - u[1] * v[0],
                ];
                let long = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-12);
                [n[0] / long, n[1] / long, n[2] / long]
            };
            let facing = n[2] > 0.0;
            // The back of a face shows only where the box is cut open.
            if !facing && cut.is_none() {
                continue;
            }
            let lit = if facing {
                let direct = (n[0] * light[0] + n[1] * light[1] + n[2] * light[2]).max(0.0);
                0.42 + 0.14 * (n[1] + 1.0) / 2.0 + 0.5 * direct
            } else {
                0.3
            } as f32;
            let lift = if facing {
                255.0 * surface.shine * sheen(n, light) as f32
            } else {
                0.0
            };
            let shade = base.map(|part| (part * lit + lift).min(255.0));
            let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
            if area.abs() < 1e-9 {
                continue;
            }
            let (left, right) = (
                a[0].min(b[0]).min(c[0]).floor().max(0.0) as usize,
                (a[0].max(b[0]).max(c[0]).ceil() as usize).min(w.saturating_sub(1)),
            );
            let (top, bottom) = (
                a[1].min(b[1]).min(c[1]).floor().max(0.0) as usize,
                (a[1].max(b[1]).max(c[1]).ceil() as usize).min(h.saturating_sub(1)),
            );
            for row in top..=bottom {
                for column in left..=right {
                    let (px, py) = (column as f64 + 0.5, row as f64 + 0.5);
                    let wa = ((b[0] - px) * (c[1] - py) - (b[1] - py) * (c[0] - px)) / area;
                    let wb = ((c[0] - px) * (a[1] - py) - (c[1] - py) * (a[0] - px)) / area;
                    let wc = 1.0 - wa - wb;
                    if wa < 0.0 || wb < 0.0 || wc < 0.0 {
                        continue;
                    }
                    if let Some((_, at)) = cut
                        && wa * along[0] + wb * along[1] + wc * along[2] > at
                    {
                        continue;
                    }
                    let near = (wa * a[2] + wb * b[2] + wc * c[2]) as f32;
                    let slot = row * w + column;
                    if near <= depth[slot] {
                        continue;
                    }
                    if through {
                        // A wall seen through: a wash over what is
                        // behind it, which stays the nearest thing.
                        for part in 0..3 {
                            colour[slot][part] = colour[slot][part] * 0.82 + shade[part] * 0.18;
                        }
                        continue;
                    }
                    depth[slot] = near;
                    colour[slot] = shade;
                }
            }
        }
    }

    // The artwork, on the panels that face the eye: each point of the
    // picture is asked which point of its panel it is.
    for (patch, raster) in model.art.iter().zip(art) {
        if raster.width == 0
            || raster.height == 0
            || raster.points.len() != (raster.width * raster.height * 4) as usize
        {
            continue;
        }
        let corners = patch
            .corners
            .map(|corner| to_screen(seen(corner, model.size, look.orbit)));
        let [a, b, _, d] = corners;
        // Across and down the panel, on the screen.
        let (u, v) = ([b[0] - a[0], b[1] - a[1]], [d[0] - a[0], d[1] - a[1]]);
        let area = u[0] * v[1] - u[1] * v[0];
        // Seen from outside it runs clockwise on a screen whose y runs
        // down; from behind, or edge on, it is not seen.
        if area < 1e-6 {
            continue;
        }
        let xs = corners.map(|corner| corner[0]);
        let ys = corners.map(|corner| corner[1]);
        let span = |values: [f64; 4], most: usize| {
            (
                values
                    .iter()
                    .copied()
                    .fold(f64::MAX, f64::min)
                    .floor()
                    .max(0.0) as usize,
                (values
                    .iter()
                    .copied()
                    .fold(f64::MIN, f64::max)
                    .ceil()
                    .max(0.0) as usize)
                    .min(most.saturating_sub(1)),
            )
        };
        let ((left, right), (top, bottom)) = (span(xs, w), span(ys, h));
        for row in top..=bottom {
            for column in left..=right {
                let (px, py) = (column as f64 + 0.5 - a[0], row as f64 + 0.5 - a[1]);
                let s = (px * v[1] - py * v[0]) / area;
                let t = (u[0] * py - u[1] * px) / area;
                if !(0.0..1.0).contains(&s) || !(0.0..1.0).contains(&t) {
                    continue;
                }
                if let Some((axis, at)) = cut {
                    let [p, q, _, r] = patch.corners.map(|corner| f64::from(corner[axis]));
                    if p + (q - p) * s + (r - p) * t > at {
                        continue;
                    }
                }
                let near = (a[2] + (b[2] - a[2]) * s + (d[2] - a[2]) * t) as f32;
                let slot = row * w + column;
                if near < depth[slot] {
                    continue;
                }
                let from = ((t * f64::from(raster.height)) as usize * raster.width as usize
                    + (s * f64::from(raster.width)) as usize)
                    * 4;
                let solid = f32::from(raster.points[from + 3]) / 255.0;
                if solid <= 0.0 {
                    continue;
                }
                // The picture's points are already weighed by how solid
                // they are.
                for (part, under) in colour[slot].iter_mut().enumerate() {
                    *under = *under * (1.0 - solid) + f32::from(raster.points[from + part]);
                }
            }
        }
    }

    // The edges that show, a little nearer than their faces.
    for solid in &model.solids {
        if look.ghost && matches!(solid.role, "wall" | "lid") {
            continue;
        }
        let dark = colours(solid).colour.map(|part| f32::from(part) * 0.35);
        for [from, to] in solid.edges() {
            let (p, q) = (solid.points[from as usize], solid.points[to as usize]);
            if let Some((axis, at)) = cut
                && (f64::from(p[axis]) > at || f64::from(q[axis]) > at)
            {
                continue;
            }
            let (a, b) = (
                to_screen(seen(p, model.size, look.orbit)),
                to_screen(seen(q, model.size, look.orbit)),
            );
            let steps = ((b[0] - a[0]).abs().max((b[1] - a[1]).abs()).ceil() as usize).max(1);
            for step in 0..=steps {
                let part = step as f64 / steps as f64;
                let (px, py) = (a[0] + (b[0] - a[0]) * part, a[1] + (b[1] - a[1]) * part);
                let near = (a[2] + (b[2] - a[2]) * part) as f32 + 0.12;
                if px < 0.0 || py < 0.0 || px >= w as f64 || py >= h as f64 {
                    continue;
                }
                let slot = py as usize * w + px as usize;
                if near >= depth[slot] {
                    colour[slot] = dark;
                }
            }
        }
    }

    let mut picture = Vec::with_capacity((width * height * 4) as usize);
    let fine = FINE as usize;
    for row in 0..height as usize {
        for column in 0..width as usize {
            let mut sum = [0.0_f32; 3];
            for dy in 0..fine {
                for dx in 0..fine {
                    let at = colour[(row * fine + dy) * w + column * fine + dx];
                    for part in 0..3 {
                        sum[part] += at[part];
                    }
                }
            }
            let count = (fine * fine) as f32;
            picture.extend(sum.map(|part| (part / count).round().clamp(0.0, 255.0) as u8));
            picture.push(255);
        }
    }
    picture
}

/// A colour written `#rrggbb`, as its three parts.
fn parts(colour: &str) -> Option<[u8; 3]> {
    let part = |from: usize| u8::from_str_radix(colour.get(from..from + 2)?, 16).ok();
    Some([part(1)?, part(3)?, part(5)?])
}

/// How much a gloss shines, by its name.
fn shine_named(gloss: &str) -> f32 {
    SHINES
        .iter()
        .find(|(name, _)| *name == gloss)
        .map_or(0.0, |(_, shine)| *shine)
}

/// The gloss a solid has where nothing says one: its finish's for the
/// box, its kind's for the rest. Ours, for the look.
pub fn usual_gloss(role: &str, finish: Option<&str>) -> &'static str {
    match role {
        "wall" | "lid" | "boss" => match finish {
            Some("painted" | "varnished") => "gloss",
            Some("powder") => "matte",
            _ => "satin",
        },
        "screw" | "nut" | "metal" | "glass" | "lamp" => "gloss",
        "knob" => "satin",
        _ => "matte",
    }
}

/// How a solid is drawn: its colour and its shine. What its thing's
/// finish says, and for the rest the usual: the box's gloss is `gloss`
/// where one is said.
pub fn surface_of(
    solid: &Solid,
    finish: Option<&str>,
    painted: Option<[u8; 3]>,
    gloss: Option<&str>,
) -> Surface {
    let said = solid.finish.as_ref();
    // What it is made of stands for the piece's own kind.
    let role = match said.and_then(|finish| finish.made_of.as_deref()) {
        Some("metal") => "metal",
        Some("plastic") => "knob",
        _ => solid.role,
    };
    let colour = said
        .and_then(|finish| finish.colour.as_deref())
        .and_then(parts)
        .unwrap_or_else(|| colour_for(role, finish, painted));
    let boxes = matches!(solid.role, "wall" | "lid" | "boss");
    let shine = said
        .and_then(|finish| finish.gloss.as_deref())
        .or(if boxes { gloss } else { None })
        .unwrap_or_else(|| usual_gloss(role, finish));
    Surface {
        colour,
        shine: shine_named(shine),
    }
}

/// The colour a solid is drawn in where its thing says none: what it is
/// made of, as it looks. A wall is its finish's; the rest are the
/// things' usual ones.
pub fn colour_of(solid: &Solid, finish: Option<&str>, painted: Option<[u8; 3]>) -> [u8; 3] {
    colour_for(solid.role, finish, painted)
}

fn colour_for(role: &str, finish: Option<&str>, painted: Option<[u8; 3]>) -> [u8; 3] {
    match role {
        "wall" | "lid" | "boss" => match finish {
            _ if painted.is_some() => painted.unwrap_or_default(),
            Some("painted") => [0x3c, 0x5a, 0x78],
            Some("powder") => [0x2f, 0x33, 0x38],
            Some("anodised") => [0x6e, 0x76, 0x80],
            Some("varnished") => [0x9c, 0x6b, 0x3a],
            _ => [0xb4, 0xb8, 0xbc],
        },
        "screw" | "nut" | "metal" => [0xc8, 0xcc, 0xd0],
        "knob" => [0x1c, 0x1d, 0x20],
        "plastic" => [0x26, 0x27, 0x2b],
        "glass" => [0xa8, 0xc4, 0xcc],
        "lamp" => [0xe0, 0x4a, 0x3a],
        "iron" => [0x40, 0x44, 0x4a],
        "board" => [0x2e, 0x6b, 0x4a],
        _ => [0x90, 0x90, 0x90],
    }
}

impl Model {
    /// As a page takes it to draw: millimetres, each solid with its
    /// colour, its triangles and the edges that show, as plain lists.
    pub fn json(&self, finish: Option<&str>) -> serde_json::Value {
        let mm = |length: i32| f64::from(length) / 1000.0;
        let surface = |solid: &Solid| surface_of(solid, finish, self.colour, self.gloss.as_deref());
        serde_json::json!({
            "size": self.size.map(mm),
            "left_out": self.left_out,
            "solids": self.solids.iter().map(|solid| serde_json::json!({
                "name": solid.name,
                "role": solid.role,
                "what": solid.what,
                "panel": solid.panel,
                "colour": surface(solid).colour,
                "shine": surface(solid).shine,
                "points": solid.points.iter().flatten().map(|length| mm(*length)).collect::<Vec<f64>>(),
                "triangles": solid.triangles.iter().flatten().collect::<Vec<&u32>>(),
                "edges": solid.edges().into_iter().flatten().collect::<Vec<u32>>(),
            })).collect::<Vec<_>>(),
            "art": self.art.iter().map(|patch| serde_json::json!({
                "panel": patch.panel,
                "corners": patch.corners.map(|corner| corner.map(mm)),
                "size": patch.size.map(mm),
                "svg": patch.svg,
            })).collect::<Vec<_>>(),
        })
    }
}
