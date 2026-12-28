//! The Dreamer workspace file for the workbench window, in the grammar of
//! Dreamer's `docs/workspaces.md`.
//!
//! ```text
//! ┌────────┬───────────────┬──────────────────────┬─────────────┐
//! │Projects│ Harness (50%) │   Circuit (58%)      │             │
//! │        ├───────────────┤                      │  Analysis   │
//! │  12%   │ Bill of       ├──────────────────────┤             │
//! │        │ materials 28% │   Chassis    40%     │    20%      │
//! └────────┴───────────────┴──────────────────────┴─────────────┘
//! ```
//!
//! The chassis is under the circuit, in its column: the schematic, the
//! board or the box above, and the look of the box below, both in sight.

use crate::WORKSPACE;

/// One of the five pages the backend serves into a web pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Projects,
    Bom,
    Circuit,
    Chassis,
    Analysis,
}

impl Page {
    pub const ALL: [Page; 5] = [
        Page::Projects,
        Page::Bom,
        Page::Circuit,
        Page::Chassis,
        Page::Analysis,
    ];

    /// The page's path on the backend, without the slash.
    pub fn path(self) -> &'static str {
        match self {
            Page::Projects => "projects",
            Page::Bom => "bom",
            Page::Circuit => "circuit",
            Page::Chassis => "chassis",
            Page::Analysis => "analysis",
        }
    }

    /// The pane's title.
    pub fn title(self) -> &'static str {
        match self {
            Page::Projects => "Projects",
            Page::Bom => "Bill of materials",
            Page::Circuit => "Circuit",
            Page::Chassis => "Chassis",
            Page::Analysis => "Analysis",
        }
    }

    /// The page a pane shows, from its address: any host and port, since a
    /// pane may still point at a backend that has since restarted.
    pub fn of_url(url: &str) -> Option<Page> {
        let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
        let (_, path) = rest.split_once('/')?;
        let name = path.split(['#', '?', '/']).next()?;
        Page::ALL.into_iter().find(|page| page.path() == name)
    }
}

/// The first line of a workspace file `daudio up` wrote. A file without it
/// is the user's own and is never replaced.
pub const WORKSPACE_MARKER: &str = "# Written by `daudio up`, and rewritten each time it runs.";

/// What the workspace file is made from.
#[derive(Debug, Clone, Copy)]
pub struct WorkspaceSpec<'a> {
    /// `http://localhost:PORT`
    pub base_url: &'a str,
    pub token: &'a str,
    /// The projects repository: where the harness starts.
    pub projects: &'a str,
    /// The command line of the harness, typed into the terminal pane.
    pub harness: &'a str,
}

impl WorkspaceSpec<'_> {
    /// The address of a page. The token is in the fragment, which a browser
    /// never sends: not in a request line, a log or a `Referer`. The page
    /// sends it in a header of each request, its WebSocket's included.
    pub fn page_url(&self, page: Page) -> String {
        format!("{}/{}#token={}", self.base_url, page.path(), self.token)
    }

    pub fn to_yaml(&self) -> String {
        let web = |page: Page, indent: &str, size: &str| {
            format!(
                "{indent}- title: {}\n{size}{indent}  web: {}\n",
                quoted(page.title()),
                quoted(&self.page_url(page)),
            )
        };
        let mut text = String::new();
        text.push_str(WORKSPACE_MARKER);
        text.push_str("\n# Remove the line above to make this file yours.\n");
        text.push_str("version: 1\n");
        text.push_str(&format!("name: {WORKSPACE}\n"));
        text.push_str(&format!("root: {}\n", quoted(self.projects)));
        text.push_str("windows:\n");
        text.push_str("  - name: bench\n");
        text.push_str("    focus: true\n");
        text.push_str("    layout:\n");
        text.push_str("      split: horizontal\n");
        text.push_str("      panes:\n");
        text.push_str(&web(Page::Projects, "        ", "          size: 12%\n"));
        text.push_str("        - split: vertical\n");
        text.push_str("          size: 28%\n");
        text.push_str("          panes:\n");
        text.push_str("            - title: \"Harness\"\n");
        text.push_str(&format!("              run: {}\n", quoted(self.harness)));
        text.push_str("              focus: true\n");
        text.push_str(&web(Page::Bom, "            ", ""));
        // The circuit's column has no size: it takes what is left, 40%.
        // The chassis is under the circuit, which keeps most of it.
        text.push_str("        - split: vertical\n");
        text.push_str("          panes:\n");
        text.push_str(&web(Page::Circuit, "            ", ""));
        text.push_str(&web(
            Page::Chassis,
            "            ",
            "              size: 42%\n",
        ));
        text.push_str(&web(Page::Analysis, "        ", "          size: 20%\n"));
        text
    }
}

/// A YAML double-quoted scalar, so `#`, `:` and a leading `~` stay literal.
fn quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for character in text.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPEC: WorkspaceSpec<'static> = WorkspaceSpec {
        base_url: "http://localhost:4100",
        token: "t0ken",
        projects: "/home/u/My \"projects\"",
        harness: "claude",
    };

    #[test]
    fn the_workspace_is_the_six_panes() {
        let expected = r##"# Written by `daudio up`, and rewritten each time it runs.
# Remove the line above to make this file yours.
version: 1
name: audio
root: "/home/u/My \"projects\""
windows:
  - name: bench
    focus: true
    layout:
      split: horizontal
      panes:
        - title: "Projects"
          size: 12%
          web: "http://localhost:4100/projects#token=t0ken"
        - split: vertical
          size: 28%
          panes:
            - title: "Harness"
              run: "claude"
              focus: true
            - title: "Bill of materials"
              web: "http://localhost:4100/bom#token=t0ken"
        - split: vertical
          panes:
            - title: "Circuit"
              web: "http://localhost:4100/circuit#token=t0ken"
            - title: "Chassis"
              size: 42%
              web: "http://localhost:4100/chassis#token=t0ken"
        - title: "Analysis"
          size: 20%
          web: "http://localhost:4100/analysis#token=t0ken"
"##;
        assert_eq!(SPEC.to_yaml(), expected);
    }

    #[test]
    fn a_pane_address_names_its_page() {
        for page in Page::ALL {
            assert_eq!(Page::of_url(&SPEC.page_url(page)), Some(page));
        }
        assert_eq!(Page::of_url("localhost:9/circuit"), Some(Page::Circuit));
        assert_eq!(
            Page::of_url("http://127.0.0.1:9/bom?x=1#token=old"),
            Some(Page::Bom)
        );
        assert_eq!(Page::of_url("https://example.com/"), None);
        assert_eq!(Page::of_url("http://localhost:9/circuits"), None);
    }
}
