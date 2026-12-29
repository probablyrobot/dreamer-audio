//! The instructions a projects repository carries for an agent:
//! `AGENTS.md`, `CLAUDE.md`, two skills, and `.mcp.json` naming the
//! tools.
//!
//! `daudio projects init` writes them and `daudio projects
//! update-instructions` brings them up to this build's. What the user
//! wrote is kept: in `AGENTS.md` only the marked block is replaced, and
//! in `.mcp.json` only the entry for `daudio`.

use std::fs;
use std::io;
use std::path::Path;

use serde_json::{Value, json};

use super::Repository;

const AGENTS: &str = include_str!("starting/AGENTS.md");
const SKILL: &str = include_str!("starting/SKILL.md");
const CHASSIS: &str = include_str!("starting/CHASSIS.md");
const BEGIN: &str = "<!-- daudio:begin -->";
const END: &str = "<!-- daudio:end -->";

pub const AGENTS_FILE: &str = "AGENTS.md";
pub const CLAUDE_FILE: &str = "CLAUDE.md";
pub const SKILL_FILE: &str = ".claude/skills/circuit-design/SKILL.md";
/// How the box is made to look: its artwork, drawn or made by a model.
pub const CHASSIS_SKILL_FILE: &str = ".claude/skills/chassis-design/SKILL.md";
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

impl Repository {
    /// Brings the instruction files up to this build's. Returns the files
    /// it wrote, by name; a file that was current already is not touched.
    pub fn update_instructions(&self) -> io::Result<Vec<&'static str>> {
        let read = |name: &str| fs::read_to_string(self.root().join(name)).ok();
        let wanted = [
            (AGENTS_FILE, agents(read(AGENTS_FILE).as_deref())),
            // Claude Code reads CLAUDE.md; it holds only the import. One
            // the user wrote is theirs.
            (
                CLAUDE_FILE,
                read(CLAUDE_FILE).unwrap_or_else(|| "@AGENTS.md\n".to_owned()),
            ),
            (SKILL_FILE, SKILL.to_owned()),
            (CHASSIS_SKILL_FILE, CHASSIS.to_owned()),
            (MCP_FILE, mcp(read(MCP_FILE).as_deref())?),
        ];
        let mut written = Vec::new();
        for (name, text) in wanted {
            if read(name).as_deref() == Some(text.as_str()) {
                continue;
            }
            let file = self.root().join(name);
            if let Some(directory) = file.parent() {
                fs::create_dir_all(directory)?;
            }
            write_whole(&file, &text)?;
            written.push(name);
        }
        Ok(written)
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
