//! Types shared by the backend, the CLI and the pages. This crate does no I/O.

pub mod analysis;
pub mod board;
pub mod bom;
pub mod build;
pub mod buying;
pub mod circuit;
pub mod enclosure;
mod event;
pub mod generator;
pub mod heat;
pub mod imagegen;
pub mod import;
pub mod layout;
pub mod live;
pub mod mark;
pub mod measure;
pub mod missing;
pub mod modelfigures;
pub mod modelfind;
pub mod models;
pub mod netlist;
pub mod package;
pub mod parts;
pub mod playback;
mod project;
pub mod reduced;
pub mod reference;
pub mod results;
pub mod scene;
mod server_info;
mod sexpr;
pub mod sound;
pub mod spread;
pub mod symbol;
pub mod thermal;
pub mod trial;
pub mod view;
pub mod websearch;
mod workspace;

pub use event::Event;
pub use project::{
    NAME_LIMIT, NameError, Node, NodeKind, ProjectOp, ProjectOpResult, ProjectPath, check_name,
};
pub use server_info::{ServerInfo, path_key};
pub use workspace::{Page, WORKSPACE_MARKER, WorkspaceSpec};

/// The name of the program, as the user types it.
pub const PROGRAM: &str = "daudio";

/// The name of the Dreamer workspace the workbench opens as.
pub const WORKSPACE: &str = "audio";

/// The version of this build.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_is_semver_shaped() {
        assert_eq!(VERSION.split('.').count(), 3);
    }
}
