//! The projects repository: the user's work, apart from the app.

mod repository;
mod store;
mod versions;

pub use repository::{InitError, Initialized, Repository};
pub use store::{CIRCUIT_FILE, Effect, ProjectError, Start, Store, templates};
pub use versions::{
    Change, Changes, Committed, Distance, FileChange, REMOTE, Status, Synced, VersionError,
    Versions, describe,
};
