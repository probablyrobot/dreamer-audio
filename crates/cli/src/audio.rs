//! `daudio audio`: the clips of a project, to play through its circuit.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Subcommand;
use daudio_core::ProjectPath;
use daudio_server::audio;
use serde_json::json;

use crate::circuit;

type Failure = Box<dyn std::error::Error>;

/// What a clip is, for the command's help and the tools'.
pub(crate) const ABOUT: &str = "A clip is a WAV file in the project's `audio/` (uncompressed; \
    channels are mixed to one; any rate, since it is resampled when it is played). It is the \
    voltage of the source: a full-scale sample stands for 1 V unless the analysis says another \
    `full_scale`. Three come with the app, synthesized and not recordings: `guitar` and `bass` \
    (strings as a pickup gives them) and `music` (line level). Play one through the circuit \
    with an analysis of kind `render`.";

#[derive(Subcommand)]
pub enum AudioCommand {
    /// List the project's clips, and the ones that come with the app.
    /// This is what `daudio audio` alone does.
    List,
    /// Put a clip in the project's `audio/`: one that comes with the app
    /// by its name (`guitar`, `bass`, `music`), or a WAV file by its
    /// path. A clip of that name that is already there is left as it is.
    Add {
        /// `guitar`, `bass`, `music`, or the path of a WAV file.
        from: String,
    },
}

/// The clips of a project as text, and as they are.
pub(crate) async fn listed(
    projects: &Path,
    chosen: Option<&ProjectPath>,
) -> Result<(ProjectPath, Vec<audio::Clip>, String), Failure> {
    let (store, project, _) = circuit::on_disk(projects, chosen).await?;
    let clips = audio::clips(&store.directory(&project))?;
    let mut text = String::new();
    if clips.is_empty() {
        text.push_str("no clips yet\n");
    }
    for clip in &clips {
        text.push_str(&format!("{}\n", clip.line()));
    }
    text.push_str("to add with `daudio audio add NAME`:\n");
    for clip in audio::SHIPPED {
        text.push_str(&format!("  {}: {}\n", clip.name, clip.about));
    }
    Ok((project, clips, text))
}

/// Puts a clip in a project; says what it is called there.
pub(crate) async fn added(
    projects: &Path,
    chosen: Option<&ProjectPath>,
    from: &str,
) -> Result<(ProjectPath, String), Failure> {
    let (store, project, _) = circuit::on_disk(projects, chosen).await?;
    let file = audio::add(&store.directory(&project), from)?;
    Ok((project, file))
}

pub async fn run(
    command: Option<AudioCommand>,
    target: circuit::Target,
    projects: std::io::Result<PathBuf>,
) -> Result<ExitCode, Failure> {
    let projects = projects?;
    match command.unwrap_or(AudioCommand::List) {
        AudioCommand::List => {
            let (project, clips, text) = listed(&projects, target.project()).await?;
            if target.json() {
                let clips: Vec<_> = clips
                    .iter()
                    .map(|clip| match &clip.sound {
                        Ok((seconds, rate, channels)) => json!({
                            "file": clip.file, "seconds": seconds, "rate": rate,
                            "channels": channels,
                        }),
                        Err(problem) => json!({ "file": clip.file, "problem": problem }),
                    })
                    .collect();
                let shipped: Vec<_> = audio::SHIPPED
                    .iter()
                    .map(|clip| json!({ "name": clip.name, "about": clip.about }))
                    .collect();
                println!(
                    "{:#}",
                    json!({ "project": project, "clips": clips, "shipped": shipped })
                );
            } else {
                print!("{project}:\n{text}");
            }
        }
        AudioCommand::Add { from } => {
            let (project, file) = added(&projects, target.project(), &from).await?;
            if target.json() {
                println!("{:#}", json!({ "project": project, "file": file }));
            } else {
                println!("{project}: audio/{file}");
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}
