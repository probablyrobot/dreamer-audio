//! Watching the projects directory, so a change made by hand or by git is
//! picked up without anyone asking.

use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use notify::{RecursiveMode, Watcher as _};
use tokio::sync::mpsc;

use daudio_core::{Event, ProjectPath};

use crate::Shared;
use crate::projects::CIRCUIT_FILE;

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

    let (changed, mut changes) = mpsc::unbounded_channel::<Vec<PathBuf>>();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        // Reads do not change the tree.
        if let Ok(event) = event
            && !event.kind.is_access()
        {
            let _ = changed.send(event.paths);
        }
    })
    .map_err(io::Error::other)?;
    watcher
        .watch(&directory, RecursiveMode::Recursive)
        .map_err(io::Error::other)?;

    tokio::spawn(async move {
        while let Some(mut paths) = changes.recv().await {
            // Wait for the burst to end: a checkout touches many files.
            while let Ok(Some(more)) = tokio::time::timeout(QUIET, changes.recv()).await {
                paths.extend(more);
            }
            shared.tree_changed_outside();
            // The projects whose circuit file was among them, or what
            // they keep about heat, which is laid over the same drawing.
            let mut circuits: Vec<ProjectPath> = paths
                .iter()
                .filter(|path| {
                    path.file_name().is_some_and(|name| {
                        name == CIRCUIT_FILE
                            || name == daudio_core::heat::FILE
                            || name == daudio_core::enclosure::FILE
                    })
                })
                .filter_map(|path| path.parent()?.strip_prefix(&directory).ok())
                .filter_map(|inside| ProjectPath::parse(inside.to_str()?).ok())
                .collect();
            circuits.sort();
            circuits.dedup();
            for project in circuits {
                shared.emit(Event::CircuitChanged { project });
            }
            // And those whose references were.
            let mut references: Vec<ProjectPath> = paths
                .iter()
                .filter(|path| {
                    path.file_name()
                        .is_some_and(|name| name == daudio_core::reference::FILE)
                })
                .filter_map(|path| path.parent()?.strip_prefix(&directory).ok())
                .filter_map(|inside| ProjectPath::parse(inside.to_str()?).ok())
                .collect();
            references.sort();
            references.dedup();
            // And those whose bill of materials' kept things were.
            let mut bills: Vec<ProjectPath> = paths
                .iter()
                .filter(|path| {
                    path.file_name()
                        .is_some_and(|name| name == daudio_core::bom::FILE)
                })
                .filter_map(|path| path.parent()?.strip_prefix(&directory).ok())
                .filter_map(|inside| ProjectPath::parse(inside.to_str()?).ok())
                .collect();
            bills.sort();
            bills.dedup();
            for project in bills {
                shared.emit(Event::BomChanged { project });
            }
            // And those whose choices for building were.
            let mut builds: Vec<ProjectPath> = paths
                .iter()
                .filter(|path| {
                    path.file_name()
                        .is_some_and(|name| name == daudio_core::build::FILE)
                })
                .filter_map(|path| path.parent()?.strip_prefix(&directory).ok())
                .filter_map(|inside| ProjectPath::parse(inside.to_str()?).ok())
                .collect();
            builds.sort();
            builds.dedup();
            for project in builds {
                shared.emit(Event::BuildChanged { project });
            }
            // And those whose board was.
            let mut boards: Vec<ProjectPath> = paths
                .iter()
                .filter(|path| {
                    path.file_name()
                        .is_some_and(|name| name == daudio_core::board::FILE)
                })
                .filter_map(|path| path.parent()?.strip_prefix(&directory).ok())
                .filter_map(|inside| ProjectPath::parse(inside.to_str()?).ok())
                .collect();
            boards.sort();
            boards.dedup();
            for project in boards {
                shared.emit(Event::BoardChanged { project });
            }
            // And those whose enclosure was.
            let mut boxes: Vec<ProjectPath> = paths
                .iter()
                .filter(|path| {
                    path.file_name()
                        .is_some_and(|name| name == daudio_core::enclosure::FILE)
                })
                .filter_map(|path| path.parent()?.strip_prefix(&directory).ok())
                .filter_map(|inside| ProjectPath::parse(inside.to_str()?).ok())
                .collect();
            boxes.sort();
            boxes.dedup();
            for project in boxes {
                shared.emit(Event::EnclosureChanged { project });
            }
            for project in references {
                shared.emit(Event::RefsChanged {
                    project: Some(project),
                });
            }
        }
    });
    Ok(Watcher { _watcher: watcher })
}
