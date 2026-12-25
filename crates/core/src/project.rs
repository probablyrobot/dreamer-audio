//! Projects and the folders they are in, as names and paths. No I/O.

use std::fmt;

use serde::{Deserialize, Serialize};

/// The longest name a project or folder may have, in bytes.
pub const NAME_LIMIT: usize = 100;

/// Why a name cannot be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NameError {
    Empty,
    TooLong,
    /// `/` or `\`: a name is one step, never a path.
    Separator,
    /// A leading dot would hide it, and `.` and `..` are not names.
    LeadingDot,
    /// A control character, or space at either end.
    Unprintable,
}

impl fmt::Display for NameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Empty => "a name cannot be empty",
            Self::TooLong => "a name can be at most 100 bytes long",
            Self::Separator => "a name cannot contain `/` or `\\`",
            Self::LeadingDot => "a name cannot start with a dot",
            Self::Unprintable => {
                "a name cannot contain control characters, or start or end with a space"
            }
        })
    }
}

impl std::error::Error for NameError {}

/// Checks one name of a project or folder.
pub fn check_name(name: &str) -> Result<(), NameError> {
    if name.is_empty() {
        return Err(NameError::Empty);
    }
    if name.len() > NAME_LIMIT {
        return Err(NameError::TooLong);
    }
    if name.contains(['/', '\\']) {
        return Err(NameError::Separator);
    }
    if name.starts_with('.') {
        return Err(NameError::LeadingDot);
    }
    if name.chars().any(char::is_control) || name != name.trim() {
        return Err(NameError::Unprintable);
    }
    Ok(())
}

/// Where a project or folder is, below the projects directory:
/// `pedals/fuzz face`. The empty path is the projects directory itself.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct ProjectPath(Vec<String>);

impl ProjectPath {
    /// The projects directory itself.
    pub fn root() -> Self {
        Self::default()
    }

    /// From `a/b/c`. Every step must be a valid name.
    pub fn parse(text: &str) -> Result<Self, NameError> {
        if text.is_empty() {
            return Ok(Self::root());
        }
        let steps: Vec<String> = text.split('/').map(str::to_owned).collect();
        for step in &steps {
            check_name(step)?;
        }
        Ok(Self(steps))
    }

    pub fn is_root(&self) -> bool {
        self.0.is_empty()
    }

    pub fn steps(&self) -> &[String] {
        &self.0
    }

    /// The last step; `None` for the root.
    pub fn name(&self) -> Option<&str> {
        self.0.last().map(String::as_str)
    }

    /// The folder this is in; `None` for the root.
    pub fn parent(&self) -> Option<Self> {
        let (_, rest) = self.0.split_last()?;
        Some(Self(rest.to_vec()))
    }

    /// This path with one more step.
    pub fn child(&self, name: &str) -> Result<Self, NameError> {
        check_name(name)?;
        let mut steps = self.0.clone();
        steps.push(name.to_owned());
        Ok(Self(steps))
    }

    /// Whether this is `other` or somewhere below it.
    pub fn starts_with(&self, other: &Self) -> bool {
        self.0.starts_with(&other.0)
    }

    /// This path with its leading `from` replaced by `to`, when it is
    /// `from` or below it: where something is after a rename or a move.
    pub fn rebased(&self, from: &Self, to: &Self) -> Option<Self> {
        let rest = self.0.strip_prefix(from.0.as_slice())?;
        let mut steps = to.0.clone();
        steps.extend_from_slice(rest);
        Some(Self(steps))
    }
}

impl fmt::Display for ProjectPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0.join("/"))
    }
}

impl std::str::FromStr for ProjectPath {
    type Err = NameError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::parse(text)
    }
}

impl Serialize for ProjectPath {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for ProjectPath {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).map_err(serde::de::Error::custom)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeKind {
    Folder,
    Project,
}

/// One line of the projects tree. A project has no children.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Node {
    pub name: String,
    pub path: ProjectPath,
    pub kind: NodeKind,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<Node>,
}

impl Node {
    /// Every project at or below this node, in tree order.
    pub fn projects(&self) -> Vec<&ProjectPath> {
        match self.kind {
            NodeKind::Project => vec![&self.path],
            NodeKind::Folder => self.children.iter().flat_map(Node::projects).collect(),
        }
    }
}

/// One change to the projects tree. The pages, the command line and the
/// agent all ask for changes in this form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum ProjectOp {
    /// A new project called `name` in `folder`: empty, from a built-in
    /// `template`, or a copy of the project `from`.
    Create {
        name: String,
        #[serde(default)]
        folder: ProjectPath,
        #[serde(default)]
        template: Option<String>,
        #[serde(default)]
        from: Option<ProjectPath>,
    },
    /// A new, empty folder.
    CreateFolder { path: ProjectPath },
    /// Another name, in the same folder.
    Rename { path: ProjectPath, name: String },
    /// Into another folder, with the same name.
    Move {
        path: ProjectPath,
        folder: ProjectPath,
    },
    /// A copy of a project: beside it unless `folder` is given, and called
    /// "NAME copy" unless `name` is.
    Duplicate {
        path: ProjectPath,
        #[serde(default)]
        folder: Option<ProjectPath>,
        #[serde(default)]
        name: Option<String>,
    },
    /// To the trash folder in the repository.
    Delete { path: ProjectPath },
}

/// What an operation did.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ProjectOpResult {
    /// Where the thing made, renamed, moved or copied is now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<ProjectPath>,
    /// Where a deleted thing went, as a path on disk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trash: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_checked() {
        for good in ["fuzz face", "5F2-A", "Ωmega", "a.b", "x"] {
            assert_eq!(check_name(good), Ok(()), "{good}");
        }
        assert_eq!(check_name(""), Err(NameError::Empty));
        assert_eq!(check_name("a/b"), Err(NameError::Separator));
        assert_eq!(check_name("a\\b"), Err(NameError::Separator));
        assert_eq!(check_name(".hidden"), Err(NameError::LeadingDot));
        assert_eq!(check_name(".."), Err(NameError::LeadingDot));
        assert_eq!(check_name(" x"), Err(NameError::Unprintable));
        assert_eq!(check_name("x\n"), Err(NameError::Unprintable));
        assert_eq!(check_name(&"x".repeat(101)), Err(NameError::TooLong));
    }

    #[test]
    fn paths_parse_print_and_nest() {
        let path = ProjectPath::parse("pedals/fuzz face").unwrap();
        assert_eq!(path.to_string(), "pedals/fuzz face");
        assert_eq!(path.name(), Some("fuzz face"));
        assert_eq!(path.parent().unwrap().to_string(), "pedals");
        assert_eq!(path.parent().unwrap().parent(), Some(ProjectPath::root()));
        assert_eq!(ProjectPath::root().parent(), None);
        assert_eq!(ProjectPath::parse("").unwrap(), ProjectPath::root());
        assert!(ProjectPath::parse("pedals/../x").is_err());
        assert!(ProjectPath::parse("/pedals").is_err());
        assert!(ProjectPath::parse("pedals/").is_err());
        assert!(path.starts_with(&ProjectPath::parse("pedals").unwrap()));
        assert!(!path.starts_with(&ProjectPath::parse("ped").unwrap()));
        assert_eq!(path.child("x").unwrap().to_string(), "pedals/fuzz face/x");
        assert!(path.child("a/b").is_err());
    }

    #[test]
    fn a_path_follows_a_rename_above_it() {
        let path = ProjectPath::parse("pedals/fuzz/v2").unwrap();
        let from = ProjectPath::parse("pedals").unwrap();
        let to = ProjectPath::parse("archive/stompboxes").unwrap();
        assert_eq!(
            path.rebased(&from, &to).unwrap().to_string(),
            "archive/stompboxes/fuzz/v2"
        );
        assert_eq!(from.rebased(&from, &to), Some(to.clone()));
        assert_eq!(to.rebased(&from, &path), None);
    }

    #[test]
    fn operations_travel_as_tagged_objects() {
        let op: ProjectOp =
            serde_json::from_str(r#"{"op":"create","name":"fuzz","folder":"pedals"}"#).unwrap();
        assert_eq!(
            op,
            ProjectOp::Create {
                name: "fuzz".into(),
                folder: ProjectPath::parse("pedals").unwrap(),
                template: None,
                from: None,
            }
        );
        let op: ProjectOp = serde_json::from_str(r#"{"op":"create","name":"fuzz"}"#).unwrap();
        assert!(matches!(op, ProjectOp::Create { folder, .. } if folder.is_root()));
        let delete = ProjectOp::Delete {
            path: ProjectPath::parse("pedals/fuzz").unwrap(),
        };
        assert_eq!(
            serde_json::to_string(&delete).unwrap(),
            r#"{"op":"delete","path":"pedals/fuzz"}"#
        );
        assert!(serde_json::from_str::<ProjectOp>(r#"{"op":"delete","path":"../x"}"#).is_err());
    }

    #[test]
    fn paths_travel_as_strings() {
        let path = ProjectPath::parse("amps/5F2-A").unwrap();
        assert_eq!(serde_json::to_string(&path).unwrap(), "\"amps/5F2-A\"");
        assert_eq!(
            serde_json::from_str::<ProjectPath>("\"amps/5F2-A\"").unwrap(),
            path
        );
        assert!(serde_json::from_str::<ProjectPath>("\"../etc\"").is_err());
    }
}
