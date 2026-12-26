//! The pages: the files under `web/`, built into the program, or read from
//! the source tree in development so an edit shows on reload.

use std::path::{Component, Path, PathBuf};

use axum::body::Body;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use include_dir::{Dir, include_dir};

static EMBEDDED: Dir<'static> = include_dir!("$CARGO_MANIFEST_DIR/../../web");

/// Where the pages come from.
#[derive(Debug, Clone, Default)]
pub enum WebSource {
    /// The files built into this program.
    #[default]
    Embedded,
    /// A directory, read on every request.
    Directory(PathBuf),
}

impl WebSource {
    /// The source tree's `web/` when this is a development build and the
    /// tree is still there; the built-in files otherwise.
    pub fn for_this_build() -> Self {
        let tree = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web");
        if cfg!(debug_assertions) && tree.is_dir() {
            Self::Directory(tree)
        } else {
            Self::Embedded
        }
    }

    pub async fn respond(&self, request_path: &str) -> Response {
        let Some(relative) = file_for(request_path) else {
            return StatusCode::NOT_FOUND.into_response();
        };
        let bytes = match self {
            Self::Embedded => EMBEDDED
                .get_file(&relative)
                .map(|file| file.contents().to_vec()),
            Self::Directory(root) => tokio::fs::read(root.join(&relative)).await.ok(),
        };
        match bytes {
            Some(bytes) => (
                [
                    (header::CONTENT_TYPE, content_type(&relative)),
                    (header::CACHE_CONTROL, "no-store"),
                    (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
                ],
                Body::from(bytes),
            )
                .into_response(),
            None => StatusCode::NOT_FOUND.into_response(),
        }
    }
}

/// The file a request path names: `/` is `index.html`, `/circuit` is
/// `circuit.html`, and anything with an extension is itself. `/sheet`
/// is the circuit's page too, which shows only the single sheet there.
/// `None` for a path that tries to leave the directory.
fn file_for(request_path: &str) -> Option<PathBuf> {
    let trimmed = request_path.trim_start_matches('/');
    if trimmed == "sheet" {
        return Some(PathBuf::from("circuit.html"));
    }
    let mut path = PathBuf::new();
    for component in Path::new(trimmed).components() {
        match component {
            Component::Normal(part) if !part.to_string_lossy().starts_with('.') => path.push(part),
            _ => return None,
        }
    }
    if path.as_os_str().is_empty() {
        return Some(PathBuf::from("index.html"));
    }
    if path.extension().is_none() {
        path.set_extension("html");
    }
    Some(path)
}

fn content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "wasm" => "application/wasm",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "wav" => "audio/wav",
        "txt" | "md" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_paths_map_to_files() {
        assert_eq!(file_for("/"), Some("index.html".into()));
        assert_eq!(file_for("/circuit"), Some("circuit.html".into()));
        assert_eq!(file_for("/sheet"), Some("circuit.html".into()));
        assert_eq!(file_for("/lib/events.js"), Some("lib/events.js".into()));
    }

    #[test]
    fn paths_cannot_leave_the_directory() {
        assert_eq!(file_for("/../Cargo.toml"), None);
        assert_eq!(file_for("/lib/../../x.js"), None);
        assert_eq!(file_for("/.git/config"), None);
        assert_eq!(file_for("//etc/passwd"), Some("etc/passwd.html".into()));
    }

    #[test]
    fn the_index_page_is_built_in() {
        assert!(EMBEDDED.get_file("index.html").is_some());
    }
}
