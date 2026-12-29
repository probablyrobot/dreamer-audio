//! The instructions a projects repository carries for an agent:
//! `AGENTS.md`, `CLAUDE.md`, the skills, and `.mcp.json` naming the tools.
//!
//! `daudio projects init` writes them and `daudio projects
//! update-instructions` brings them up to this build's. What the user
//! wrote is kept: in `AGENTS.md` only the marked block is replaced, in
//! `.mcp.json` only the entry for `daudio`, and a skill only while it is
//! as some build wrote it.

use std::fs;
use std::io;
use std::path::Path;

use serde_json::{Value, json};

use super::Repository;

const AGENTS: &str = include_str!("starting/AGENTS.md");

/// The skills a repository starts with, each by its name: one for each
/// kind of work, found by a harness by its description.
pub const SKILLS: &[(&str, &str)] = &[
    ("circuit-design", include_str!("starting/SKILL.md")),
    (
        "parts-and-buying",
        include_str!("starting/skills/parts-and-buying.md"),
    ),
    ("simulation", include_str!("starting/skills/simulation.md")),
    ("live-play", include_str!("starting/skills/live-play.md")),
    ("heat", include_str!("starting/skills/heat.md")),
    ("board", include_str!("starting/skills/board.md")),
    ("chassis", include_str!("starting/skills/chassis.md")),
    ("production", include_str!("starting/skills/production.md")),
    (
        "circuit-import",
        include_str!("starting/skills/circuit-import.md"),
    ),
];

/// The hash of every text the one skill of earlier builds had, a line
/// each: such a file carries no stamp, and is ours if it is one of
/// these. Made with `git log` over `starting/SKILL.md` and `shasum`.
const EARLIER: &str = include_str!("starting/earlier.sha256");

/// Where a starting skill's text has its stamp put.
const MARK_LINE: &str = "<!-- daudio:skill -->\n";
const STAMP: &str = "<!-- daudio skill, sha256 of the rest ";
/// What this build's text of a skill is called beside one the user
/// changed: no harness reads it as a skill.
const BESIDE: &str = ".daudio";
const BEGIN: &str = "<!-- daudio:begin -->";
const END: &str = "<!-- daudio:end -->";

pub const AGENTS_FILE: &str = "AGENTS.md";
pub const CLAUDE_FILE: &str = "CLAUDE.md";
pub const SKILLS_DIR: &str = ".claude/skills";
pub const SKILL_FILE: &str = ".claude/skills/circuit-design/SKILL.md";

/// Where the skill called `name` is, from the repository's root.
pub fn skill_file(name: &str) -> String {
    format!("{SKILLS_DIR}/{name}/SKILL.md")
}

/// The skills as a repository is given them, each with its file.
pub fn skills() -> Vec<(&'static str, String, String)> {
    SKILLS
        .iter()
        .map(|(name, text)| (*name, skill_file(name), stamped(text)))
        .collect()
}
pub const MCP_FILE: &str = ".mcp.json";

/// The part of the starting `AGENTS.md` that is kept current.
fn block() -> &'static str {
    let from = AGENTS
        .find(BEGIN)
        .expect("the starting AGENTS.md has a block");
    let to = AGENTS
        .find(END)
        .expect("the starting AGENTS.md ends its block")
        + END.len();
    &AGENTS[from..to]
}

/// `AGENTS.md` with this build's block: in place of the one it has, or
/// after what is there if it has none.
fn agents(existing: Option<&str>) -> String {
    let Some(existing) = existing else {
        return AGENTS.to_owned();
    };
    match (existing.find(BEGIN), existing.find(END)) {
        (Some(from), Some(to)) if from < to => {
            format!(
                "{}{}{}",
                &existing[..from],
                block(),
                &existing[to + END.len()..]
            )
        }
        _ => format!("{}\n\n{}\n", existing.trim_end(), block()),
    }
}

/// `.mcp.json` with the `daudio` server in it, and whatever else it had.
fn mcp(existing: Option<&str>) -> io::Result<String> {
    let mut settings: Value = match existing {
        Some(text) if !text.trim().is_empty() => serde_json::from_str(text).map_err(|error| {
            io::Error::other(format!(
                "{MCP_FILE} is not JSON ({error}); it was left as it is"
            ))
        })?,
        _ => json!({}),
    };
    let Some(top) = settings.as_object_mut() else {
        return Err(io::Error::other(format!(
            "{MCP_FILE} is not a JSON object; it was left as it is"
        )));
    };
    let servers = top.entry("mcpServers").or_insert_with(|| json!({}));
    let Some(servers) = servers.as_object_mut() else {
        return Err(io::Error::other(format!(
            "`mcpServers` in {MCP_FILE} is not an object; it was left as it is"
        )));
    };
    servers.insert(
        "daudio".to_owned(),
        json!({ "command": "daudio", "args": ["mcp"] }),
    );
    Ok(format!("{settings:#}\n"))
}

/// A skill as it is in a repository: the starting text with, in place
/// of its mark, a line that says whose it is and holds the hash of the
/// rest, by which a file that was changed since is told from one that
/// was not.
fn stamped(text: &str) -> String {
    let hash = crate::build::sha256(text.replace(MARK_LINE, "").as_bytes());
    text.replace(
        MARK_LINE,
        &format!(
            "{STAMP}{hash}. `daudio projects update-instructions` replaces this file while it \
             is as written, and leaves one you changed. -->\n"
        ),
    )
}

/// Whether a skill's file is as a build wrote it: its stamp's hash is
/// that of the rest of it, or, for one from before skills were stamped,
/// its text is one a build came with.
fn as_written(existing: &str) -> bool {
    let stamp = existing.lines().find_map(|line| {
        let hash = line.strip_prefix(STAMP)?.split('.').next()?;
        Some((line, hash))
    });
    match stamp {
        Some((line, hash)) => {
            let rest = existing.replacen(&format!("{line}\n"), "", 1);
            crate::build::sha256(rest.as_bytes()) == hash
        }
        None => {
            let hash = crate::build::sha256(existing.as_bytes());
            EARLIER.lines().any(|known| known == hash)
        }
    }
}

/// What bringing the instructions up to date did to a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Updated {
    /// Written: new, or brought up to this build's.
    Wrote(String),
    /// A skill that was changed here and is not this build's: left as it
    /// is, with this build's written beside it under the second name.
    Kept(String, String),
}

impl Updated {
    /// As the command says it.
    pub fn said(&self) -> String {
        match self {
            Self::Wrote(name) => format!("wrote {name}"),
            Self::Kept(name, beside) => {
                let skill = name
                    .trim_start_matches(SKILLS_DIR)
                    .trim_matches('/')
                    .trim_end_matches("/SKILL.md");
                format!(
                    "kept {name}, which was changed here; this build's is beside it as \
                     {beside}, and `daudio projects update-instructions --replace {skill}` puts \
                     it in place of yours"
                )
            }
        }
    }
}

impl Repository {
    /// Brings the instruction files up to this build's. Returns what it
    /// did, file by file; a file that was current already is not touched.
    /// A skill named in `replace` is written whatever it holds.
    pub fn update_instructions(&self, replace: &[String]) -> io::Result<Vec<Updated>> {
        if let Some(unknown) = replace
            .iter()
            .find(|name| !SKILLS.iter().any(|(known, _)| known == name))
        {
            return Err(io::Error::other(format!(
                "`{unknown}` is no skill of this build's; they are {}",
                SKILLS
                    .iter()
                    .map(|(name, _)| *name)
                    .collect::<Vec<_>>()
                    .join(", ")
            )));
        }
        let read = |name: &str| fs::read_to_string(self.root().join(name)).ok();
        let write = |name: &str, text: &str| -> io::Result<()> {
            let file = self.root().join(name);
            if let Some(directory) = file.parent() {
                fs::create_dir_all(directory)?;
            }
            write_whole(&file, text)
        };
        let wanted = [
            (AGENTS_FILE, agents(read(AGENTS_FILE).as_deref())),
            // Claude Code reads CLAUDE.md; it holds only the import. One
            // the user wrote is theirs.
            (
                CLAUDE_FILE,
                read(CLAUDE_FILE).unwrap_or_else(|| "@AGENTS.md\n".to_owned()),
            ),
            (MCP_FILE, mcp(read(MCP_FILE).as_deref())?),
        ];
        let mut done = Vec::new();
        for (name, text) in wanted {
            if read(name).as_deref() != Some(text.as_str()) {
                write(name, &text)?;
                done.push(Updated::Wrote(name.to_owned()));
            }
        }
        for (skill, text) in SKILLS {
            let name = skill_file(skill);
            let beside = format!("{name}{BESIDE}");
            let text = stamped(text);
            let existing = read(&name);
            let ours = existing.as_deref().is_none_or(as_written)
                || replace.iter().any(|named| named == skill);
            if existing.as_deref() == Some(text.as_str()) || ours {
                // Nothing of this build's stays beside one that is in
                // place.
                let _ = fs::remove_file(self.root().join(&beside));
                if existing.as_deref() != Some(text.as_str()) {
                    write(&name, &text)?;
                    done.push(Updated::Wrote(name));
                }
            } else {
                // Said each time, so that a skill that is not this
                // build's is never passed over as current.
                if read(&beside).as_deref() != Some(text.as_str()) {
                    write(&beside, &text)?;
                }
                done.push(Updated::Kept(name, beside));
            }
        }
        Ok(done)
    }
}

fn write_whole(file: &Path, text: &str) -> io::Result<()> {
    crate::circuits::write_whole(file, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_marked_block_of_agents_md_is_replaced() {
        assert_eq!(agents(None), AGENTS);
        assert_eq!(agents(Some(AGENTS)), AGENTS);
        let theirs = format!("# Mine\n\nAbove.\n\n{BEGIN}\nold\n{END}\n\nBelow, mine too.\n");
        let updated = agents(Some(&theirs));
        assert!(updated.starts_with("# Mine\n\nAbove.\n\n<!-- daudio:begin -->\n"));
        assert!(updated.ends_with("<!-- daudio:end -->\n\nBelow, mine too.\n"));
        assert!(!updated.contains("\nold\n") && updated.contains("## The workbench"));
        // A file with no block gets one after what it has.
        let plain = agents(Some("# Mine\n\nOnly mine.\n"));
        assert!(plain.starts_with("# Mine\n\nOnly mine.\n\n<!-- daudio:begin -->"));
        assert_eq!(agents(Some(&plain)), plain);
    }

    #[test]
    fn a_skill_is_ours_while_it_is_as_a_build_wrote_it() {
        for (name, text) in SKILLS {
            // Each has the mark once, after its front matter, and says
            // its own name there.
            assert_eq!(text.matches(MARK_LINE).count(), 1, "{name}");
            assert!(
                text.starts_with(&format!("---\nname: {name}\ndescription: ")),
                "{name}"
            );
            let written = stamped(text);
            assert!(!written.contains(MARK_LINE) && written.contains(STAMP));
            assert!(as_written(&written), "{name}");
            // A word changed, a line added, the stamp taken out: theirs.
            assert!(!as_written(&written.replacen("circuit", "circuits", 1)));
            assert!(!as_written(&format!("{written}\nMine.\n")));
            assert!(!as_written(&text.replace(MARK_LINE, "")), "{name}");
        }
        // What an earlier build wrote carries no stamp and is known by
        // its hash; anything else without one is somebody's own.
        assert!(EARLIER.lines().count() > 50);
        assert!(
            EARLIER
                .lines()
                .all(|hash| hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()))
        );
        assert!(!as_written("---\nname: circuit-design\n---\n\nMine.\n"));
    }

    #[test]
    fn mcp_json_keeps_the_servers_it_has() {
        let fresh = mcp(None).unwrap();
        assert_eq!(
            fresh,
            "{\n  \"mcpServers\": {\n    \"daudio\": {\n      \"args\": [\n        \"mcp\"\n      ],\n      \"command\": \"daudio\"\n    }\n  }\n}\n"
        );
        assert_eq!(mcp(Some(&fresh)).unwrap(), fresh);
        let theirs = r#"{"mcpServers": {"other": {"command": "x"}, "daudio": {"command": "old"}}, "more": 1}"#;
        let merged: Value = serde_json::from_str(&mcp(Some(theirs)).unwrap()).unwrap();
        assert_eq!(merged["mcpServers"]["other"]["command"], "x");
        assert_eq!(merged["mcpServers"]["daudio"]["command"], "daudio");
        assert_eq!(merged["more"], 1);
        assert!(
            mcp(Some("not json"))
                .unwrap_err()
                .to_string()
                .contains("left as it is")
        );
        assert!(mcp(Some("[]")).is_err());
    }
}
