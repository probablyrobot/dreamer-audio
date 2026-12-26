//! The views a project has and what can be laid over each: the names a
//! pane, a command and a tool all use. No I/O.

/// A project is looked at as one of these.
pub const VIEWS: [&str; 3] = ["schematic", "board", "enclosure"];

/// What can be laid over a view: every net's voltage at rest, the heat
/// of the parts and of the box, and the nets coloured by their class.
pub const OVERLAYS: [&str; 3] = ["voltages", "heat", "classes"];

/// The overlays a view has. A box has no nets: only its heat.
pub fn overlays_of(view: &str) -> &'static [&'static str] {
    match view {
        "enclosure" => &["heat"],
        _ => &OVERLAYS,
    }
}

/// Why a name is not a view's, if it is not.
pub fn view_problem(name: &str) -> Option<String> {
    (!VIEWS.contains(&name)).then(|| {
        format!(
            "there is no view `{}`; the views are {}",
            name.replace(|c: char| c.is_control(), " "),
            VIEWS.join(", ")
        )
    })
}

/// Which overlays are on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Overlays {
    pub voltages: bool,
    pub heat: bool,
    pub classes: bool,
}

impl Overlays {
    /// The overlays of these names, for a view: one the view has not is
    /// refused, and so is a name that is none's.
    pub fn named<S: AsRef<str>>(view: &str, names: &[S]) -> Result<Self, String> {
        let mut on = Self::default();
        for name in names {
            let name = name.as_ref();
            if !OVERLAYS.contains(&name) {
                return Err(format!(
                    "there is no overlay `{}`; the overlays are {}",
                    name.replace(|c: char| c.is_control(), " "),
                    OVERLAYS.join(", ")
                ));
            }
            if !overlays_of(view).contains(&name) {
                return Err(format!(
                    "the {view} has no `{name}` to lay over it: it has {}",
                    overlays_of(view).join(", ")
                ));
            }
            match name {
                "voltages" => on.voltages = true,
                "heat" => on.heat = true,
                _ => on.classes = true,
            }
        }
        Ok(on)
    }

    /// Whether any needs a run of the circuit.
    pub fn needs_a_run(self) -> bool {
        self.voltages || self.heat
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_overlay_is_one_its_view_has() {
        assert_eq!(
            Overlays::named("board", &["heat", "classes"]),
            Ok(Overlays {
                voltages: false,
                heat: true,
                classes: true
            })
        );
        assert_eq!(
            Overlays::named("enclosure", &["voltages"]),
            Err("the enclosure has no `voltages` to lay over it: it has heat".to_owned())
        );
        assert_eq!(
            Overlays::named("schematic", &["currents"]),
            Err(
                "there is no overlay `currents`; the overlays are voltages, heat, classes"
                    .to_owned()
            )
        );
        assert_eq!(
            view_problem("3d"),
            Some("there is no view `3d`; the views are schematic, board, enclosure".to_owned())
        );
        assert_eq!(view_problem("board"), None);
        assert!(
            !Overlays::named::<&str>("schematic", &[])
                .unwrap()
                .needs_a_run()
        );
    }
}
