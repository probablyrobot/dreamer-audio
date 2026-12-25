//! The backend: the one long-running program every pane and the agent talk to.

/// The version of the backend, which is the version of the workspace.
pub fn version() -> &'static str {
    daudio_core::VERSION
}

#[cfg(test)]
mod tests {
    #[test]
    fn version_matches_core() {
        assert_eq!(super::version(), daudio_core::VERSION);
    }
}
