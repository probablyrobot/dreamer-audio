//! The projects repository: the user's work, apart from the app.

mod instructions;
mod repository;
mod store;
mod versions;

pub use instructions::{
    AGENTS_FILE, CLAUDE_FILE, MCP_FILE, SKILL_FILE, SKILLS, SKILLS_DIR, Updated, skill_file, skills,
};
pub use repository::{InitError, Initialized, Repository, links_under};
pub use store::{CIRCUIT_FILE, Effect, ProjectError, Start, Store, templates, templates_about};
pub use versions::{
    Change, Changes, Committed, Distance, FileChange, REMOTE, Status, Synced, VersionError,
    Versions, describe,
};
