//! Watching the projects directory, so a change made by hand or by git is
//! picked up without anyone asking.

use std::io;
use std::sync::Arc;
use std::time::Duration;

use notify::{RecursiveMode, Watcher as _};
use tokio::sync::mpsc;

use crate::Shared;

/// How long the directory must be quiet before a burst of changes is
/// reported as one.
const QUIET: Duration = Duration::from_millis(150);

/// Watches for as long as it is kept.
pub(crate) struct Watcher {
    _watcher: notify::RecommendedWatcher,
}

pub(crate) fn start(shared: Arc<Shared>) -> io::Result<Watcher> {
    let directory = shared.store.repository().projects_dir();
    std::fs::create_dir_all(&directory)?;

    let (changed, mut changes) = mpsc::unbounded_channel::<()>();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        // Reads do not change the tree.
        if event.is_ok_and(|event| !event.kind.is_access()) {
            let _ = changed.send(());
        }
    })
    .map_err(io::Error::other)?;
    watcher
        .watch(&directory, RecursiveMode::Recursive)
        .map_err(io::Error::other)?;

    tokio::spawn(async move {
        while changes.recv().await.is_some() {
            // Wait for the burst to end: a checkout touches many files.
            while let Ok(Some(())) = tokio::time::timeout(QUIET, changes.recv()).await {}
            shared.tree_changed_outside();
        }
    });
    Ok(Watcher { _watcher: watcher })
}
