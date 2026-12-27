use serde::{Deserialize, Serialize};

use crate::ProjectPath;

/// What the backend tells every connected page and agent, over the one
/// WebSocket. On the wire an event is `{"type": "...", "data": {...}}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum Event {
    /// The first event on every connection: what is true right now, so a
    /// page needs no second request to draw itself.
    #[serde(rename = "hello")]
    Hello {
        version: String,
        project: Option<ProjectPath>,
    },
    /// Another project was selected, or none.
    #[serde(rename = "project.selected")]
    ProjectSelected { project: Option<ProjectPath> },
    /// Projects or folders were made, renamed, moved or removed, by the
    /// backend or behind its back. Ask for the tree again.
    #[serde(rename = "projects.changed")]
    ProjectsChanged,
    /// A commit was made, or commits were exchanged with the remote. Ask
    /// for the versions' status again.
    #[serde(rename = "versions.changed")]
    VersionsChanged,
    /// A project's circuit file changed. Ask for the circuit again.
    #[serde(rename = "circuit.changed")]
    CircuitChanged { project: ProjectPath },
    /// A run of a project's circuit gave its report. Ask for the last
    /// report again, and for the circuit: what a run at rest found comes
    /// with it.
    #[serde(rename = "results.changed")]
    ResultsChanged { project: ProjectPath },
    /// The sound library changed: a sound was added or removed, or the
    /// file of one was put back. Ask for the sounds again.
    #[serde(rename = "sounds.changed")]
    SoundsChanged,
    /// What is asked to be played changed: it started, stopped, switched
    /// to its other sound, or goes round another stretch. Ask what is
    /// played again; the analysis pane does what it says.
    #[serde(rename = "playback.changed")]
    PlaybackChanged { project: ProjectPath },
    /// What is asked to be played live through a project's circuit
    /// changed: it started, with another signal, or stopped. Ask what
    /// is asked again; the analysis pane does what it says.
    #[serde(rename = "live.changed")]
    LiveChanged { project: ProjectPath },
    /// The trial positions of a project's controls changed: a knob was
    /// turned, or the positions were kept or dropped. Ask for the
    /// controls again; what was run at other positions is stale.
    #[serde(rename = "controls.changed")]
    ControlsChanged { project: ProjectPath },
    /// A project's enclosure file changed: its box, what is on a panel,
    /// its artwork. Ask for the enclosure again.
    #[serde(rename = "enclosure.changed")]
    EnclosureChanged { project: ProjectPath },
    /// A command said how a project's enclosure is to be looked at as a
    /// solid: the pane that shows it takes that look.
    #[serde(rename = "enclosure.look")]
    EnclosureLook { project: ProjectPath },
    /// The parts catalogue changed: a part was added, edited or removed.
    /// Ask for the parts again.
    #[serde(rename = "parts.changed")]
    PartsChanged,
    /// A reference was recorded or removed: one of a project's own, or
    /// one about a part (`project` is then none). Ask for the references
    /// again.
    #[serde(rename = "refs.changed")]
    RefsChanged { project: Option<ProjectPath> },
    /// What a project keeps for its bill of materials changed: a note, a
    /// price, an extra line. Ask for the bill of materials again.
    #[serde(rename = "bom.changed")]
    BomChanged { project: ProjectPath },
    /// What a project keeps for building changed: how many are built,
    /// how the board is ordered. Ask for the plan again.
    #[serde(rename = "build.changed")]
    BuildChanged { project: ProjectPath },
    /// A project's board file changed: a footprint, a place, a track.
    /// Ask for the board again. A change to the circuit changes what is
    /// left to do on its board too, and is told as `circuit.changed`.
    #[serde(rename = "board.changed")]
    BoardChanged { project: ProjectPath },
    /// Components of a project's circuit were picked out, on the canvas
    /// or in the bill of materials, or none any more. Every pane marks
    /// them; `from` is the pane that picked them, which already has.
    /// `devices` are what is bought (`V1`), `keys` the scene's pieces
    /// (`component:V1a`, `component:V1b`). `net` is there when a net is
    /// picked out, and then nothing else is.
    #[serde(rename = "circuit.highlight")]
    Highlight {
        project: ProjectPath,
        devices: Vec<String>,
        keys: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        net: Option<String>,
        from: String,
    },
    /// Someone points at a piece of the selected project's circuit, or
    /// asks for a view of it, or both: the canvas changes to the view
    /// and brings the piece into it. `key` is a scene key,
    /// `component:Q3`; `view` one of [`crate::view::VIEWS`].
    #[serde(rename = "circuit.show")]
    Show {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        key: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        view: Option<String>,
        /// The arrangement of the schematic to change to: one of
        /// [`crate::circuit::ARRANGEMENTS`].
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sheet: Option<String>,
    },
    /// A simulation left the queue and is running. `name` is the
    /// analysis's own.
    #[serde(rename = "run.started")]
    RunStarted {
        id: u64,
        project: Option<ProjectPath>,
        name: String,
    },
    /// How far a running simulation is, in thousandths of its sweep.
    #[serde(rename = "run.progress")]
    RunProgress { id: u64, thousandths: u16 },
    /// A simulation ended: with results (`ok`), possibly from the cache
    /// without running, or with `error` saying why not.
    #[serde(rename = "run.finished")]
    RunFinished {
        id: u64,
        project: Option<ProjectPath>,
        name: String,
        ok: bool,
        cached: bool,
        milliseconds: u64,
        error: Option<String>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wire_form_is_type_and_data() {
        let event = Event::ProjectSelected {
            project: Some(ProjectPath::parse("pedals/fuzz").unwrap()),
        };
        let json = serde_json::to_string(&event).unwrap();
        assert_eq!(
            json,
            r#"{"type":"project.selected","data":{"project":"pedals/fuzz"}}"#
        );
        assert_eq!(serde_json::from_str::<Event>(&json).unwrap(), event);

        let changed = serde_json::to_string(&Event::ProjectsChanged).unwrap();
        assert_eq!(changed, r#"{"type":"projects.changed"}"#);
        assert_eq!(
            serde_json::from_str::<Event>(&changed).unwrap(),
            Event::ProjectsChanged
        );
    }
}
