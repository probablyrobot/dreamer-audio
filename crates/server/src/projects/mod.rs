//! The projects repository: the user's work, apart from the app.

mod instructions;
mod repository;
mod store;
mod versions;

pub use instructions::{AGENTS_FILE, CLAUDE_FILE, MCP_FILE, SKILL_FILE};
pub use repository::{InitError, Initialized, Repository};
pub use store::{
    CIRCUIT_FILE, Effect, ProjectError, Start, Store, links_under, templates, templates_about,
};
pub use versions::{
    Change, Changes, Committed, Distance, FileChange, REMOTE, Status, Synced, VersionError,
    Versions, describe,
};
