//! The skills a projects repository starts with, held to the program:
//! what they name exists, and what the agent has is named.

use std::collections::BTreeSet;

use clap::CommandFactory;
use serde_json::Value;

/// The tools no skill names, each with why.
const LEFT_OUT: [(&str, &str); 1] = [(
    "models_remove",
    "taking an imported model out is housekeeping the user asks for by name; AGENTS.md lists it",
)];

/// Words in a skill that have a tool's first word and are not tools:
/// operations and fields.
const NOT_TOOLS: [&str; 0] = [];

/// The most a skill may be, in bytes: one that is longer is not read.
const LONGEST: usize = 16_000;

fn tools() -> BTreeSet<String> {
    let named = |tools: Value| -> Vec<String> {
        tools
            .as_array()
            .unwrap()
            .iter()
            .map(|tool| tool["name"].as_str().unwrap().to_owned())
            .collect()
    };
    // With those that are offered only where a search provider or an
    // image provider has a key, whether this computer has one or not.
    named(crate::mcp::tools())
        .into_iter()
        .chain(named(crate::mcp::web_tools()))
        .chain(named(crate::mcp::buying_web_tools()))
        .chain(named(crate::mcp::generate_tools()))
        .collect()
}

/// What a text has between backticks.
fn spans(text: &str) -> Vec<&str> {
    text.split('`').skip(1).step_by(2).collect()
}

/// The words of a span that could be a tool's name: lower case letters
/// and figures joined by underscores.
fn words(span: &str) -> impl Iterator<Item = &str> {
    span.split(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'))
        .filter(|word| !word.is_empty())
}

fn texts() -> Vec<(String, String)> {
    let mut texts: Vec<(String, String)> = daudio_server::projects::skills()
        .into_iter()
        .map(|(name, _, text)| (name.to_owned(), text))
        .collect();
    assert_eq!(texts.len(), 9);
    texts.push((
        "AGENTS.md".to_owned(),
        include_str!("../../server/src/projects/starting/AGENTS.md").to_owned(),
    ));
    texts
}

#[test]
fn every_tool_a_skill_names_is_one_and_every_tool_is_named_or_left_out_on_purpose() {
    let tools = tools();
    assert!(tools.len() > 100, "{}", tools.len());
    // A word with a tool's first word is taken to mean a tool.
    let families: BTreeSet<&str> = tools
        .iter()
        .filter_map(|tool| tool.split_once('_').map(|(family, _)| family))
        .collect();
    let mut named = BTreeSet::new();
    for (skill, text) in texts() {
        for span in spans(&text) {
            for word in words(span) {
                if tools.contains(word) {
                    if skill != "AGENTS.md" {
                        named.insert(word.to_owned());
                    }
                    continue;
                }
                let Some((family, _)) = word.split_once('_') else {
                    continue;
                };
                // Inside a command or a list of operations a word is an
                // argument; alone in its span it is meant as a name.
                if span == word && families.contains(family) && !NOT_TOOLS.contains(&word) {
                    panic!("{skill} names `{word}`, which is no tool");
                }
            }
        }
    }
    for (tool, why) in LEFT_OUT {
        assert!(tools.contains(tool), "{tool} is left out and is no tool");
        assert!(!why.is_empty());
    }
    let missing: Vec<&String> = tools
        .iter()
        .filter(|tool| !named.contains(*tool) && !LEFT_OUT.iter().any(|(left, _)| left == *tool))
        .collect();
    assert!(
        missing.is_empty(),
        "no skill names these tools, and they are not left out on purpose: {missing:?}"
    );
    let needless: Vec<&str> = LEFT_OUT
        .iter()
        .map(|(tool, _)| *tool)
        .filter(|tool| named.contains(*tool))
        .collect();
    assert!(needless.is_empty(), "left out and named: {needless:?}");
    // AGENTS.md lists every tool beside its command.
    let agents = &texts().pop().unwrap().1;
    let listed: BTreeSet<&str> = spans(agents).into_iter().flat_map(words).collect();
    let unlisted: Vec<&String> = tools
        .iter()
        .filter(|tool| !listed.contains(tool.as_str()))
        .collect();
    assert!(unlisted.is_empty(), "AGENTS.md lists no {unlisted:?}");
}

#[test]
fn every_command_a_skill_names_is_one_with_the_options_it_gives() {
    // Building every command at once takes more stack than a test's
    // thread has on Linux; the program builds them on its first thread,
    // which has four times as much.
    std::thread::Builder::new()
        .stack_size(16 << 20)
        .spawn(commands_named)
        .unwrap()
        .join()
        .unwrap();
}

fn commands_named() {
    let program = crate::Cli::command();
    let mut seen = 0;
    for (skill, text) in texts() {
        for span in spans(&text) {
            let Some(rest) = span.strip_prefix("daudio ") else {
                continue;
            };
            seen += 1;
            let mut command = &program;
            // The commands passed on the way: an option may be one of
            // theirs.
            let mut passed = vec![&program];
            let mut deep = 0;
            let mut value = false;
            for word in rest.split_whitespace() {
                // What an option before it takes.
                if std::mem::take(&mut value) {
                    continue;
                }
                // What may be left out is in brackets.
                let word = word.trim_start_matches('[').trim_end_matches(']');
                // A word in capitals, in brackets or quoted is what the
                // user gives; an option is held to the command reached.
                if let Some(option) = word.strip_prefix("--") {
                    let option = option
                        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
                        .next()
                        .unwrap();
                    let found = passed.iter().find_map(|command| {
                        command
                            .get_arguments()
                            .find(|argument| argument.get_long() == Some(option))
                    });
                    let Some(found) = found else {
                        panic!(
                            "{skill}: `{span}` gives --{option}, which `daudio {}` does not take",
                            command.get_name()
                        );
                    };
                    value = found.get_action().takes_values() && !word.contains('=');
                    continue;
                }
                let plain = word.bytes().all(|b| b.is_ascii_lowercase() || b == b'-');
                match command.find_subcommand(word) {
                    Some(found) if plain => {
                        command = found;
                        passed.push(found);
                        deep += 1;
                    }
                    // The first word is always a command; a later one
                    // is, where the command reached takes nothing else.
                    _ => assert!(
                        deep > 0 && (!plain || command.get_positionals().next().is_some()),
                        "{skill}: `{span}`: `{word}` is no command of `daudio`"
                    ),
                }
            }
            assert!(deep > 0, "{skill}: `{span}`");
        }
    }
    assert!(seen > 150, "{seen}");
}

#[test]
fn a_skill_is_short_enough_to_be_read_and_about_no_circuit_or_box_of_the_apps() {
    let templates = daudio_server::projects::templates_about();
    let boxes = daudio_core::board::enclosures();
    assert!(templates.len() >= 4 && boxes.len() >= 4);
    let mut texts = texts();
    texts.pop();
    for (skill, text) in &texts {
        assert!(
            text.len() <= LONGEST,
            "{skill} is {} bytes, more than {LONGEST}",
            text.len()
        );
        // Found by its description, which says when to use it.
        let description = text
            .lines()
            .find_map(|line| line.strip_prefix("description: "))
            .unwrap_or_else(|| panic!("{skill} has no description"));
        // It is a value of the front matter's YAML, on one line: a colon
        // with a space after it would end it there.
        assert!(
            description.len() > 120 && description.contains("Use ") && !description.contains(": "),
            "{skill}"
        );
        let has = |name: &str| {
            text.match_indices(name).any(|(at, _)| {
                let edge = |c: Option<char>| c.is_none_or(|c| !c.is_ascii_alphanumeric());
                edge(text[..at].chars().next_back()) && edge(text[at + name.len()..].chars().next())
            })
        };
        // The one with nothing in it is no circuit.
        for (template, _) in templates.iter().filter(|(name, _)| *name != "empty") {
            assert!(!has(template), "{skill} is about the template {template}");
        }
        for known in boxes {
            assert!(!has(known.name), "{skill} is about the box {}", known.name);
        }
        // Each names the others, so that a harness that read one finds
        // the rest.
        for (other, _) in texts.iter().filter(|(other, _)| other != skill) {
            assert!(
                text.contains(&format!("`{other}`")),
                "{skill} names no {other}"
            );
        }
    }
    // Where the pictures an image model makes are written.
    let chassis = &texts.iter().find(|(name, _)| name == "chassis").unwrap().1;
    assert!(
        chassis.contains("<!-- daudio:image-models begin -->")
            && chassis.contains("<!-- daudio:image-models end -->")
    );
}
