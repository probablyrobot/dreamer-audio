use serde::{Deserialize, Serialize};

/// What a running backend writes to its runtime file: enough to find it and
/// to be allowed to talk to it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerInfo {
    pub pid: u32,
    pub port: u16,
    pub token: String,
    /// The projects repository this backend serves, as an absolute path.
    pub projects: String,
    pub version: String,
}

impl ServerInfo {
    /// The address pages and requests use.
    pub fn base_url(&self) -> String {
        format!("http://localhost:{}", self.port)
    }
}

/// A short, stable name for a path, used to name the runtime file of the
/// backend that serves it. FNV-1a, so it never changes between builds.
pub fn path_key(path: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in path.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_key_is_stable_and_distinct() {
        assert_eq!(path_key(""), "cbf29ce484222325");
        assert_eq!(path_key("a"), "af63dc4c8601ec8c");
        assert_ne!(path_key("/a/projects"), path_key("/b/projects"));
    }
}
