//! Types shared by the backend, the CLI and the pages. This crate does no I/O.

mod event;
mod server_info;

pub use event::Event;
pub use server_info::{ServerInfo, path_key};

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
