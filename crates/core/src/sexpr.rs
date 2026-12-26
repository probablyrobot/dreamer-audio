//! S-expressions, as KiCad writes its files: a word, or a list of
//! pieces in brackets. A file is data: it is read into pieces and
//! nothing in it is run or followed.

/// A piece of an S-expression: a word, or a list of pieces.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Piece {
    Word(String),
    List(Vec<Piece>),
}

/// How deep lists may nest.
const DEEPEST: usize = 64;

/// Reads a file that is one list. `what` is what the file holds, for
/// what is said of one that is not it.
pub(crate) fn pieces(text: &str, largest: usize, what: &str) -> Result<Piece, String> {
    if text.len() > largest {
        return Err(format!(
            "the file is larger than {} MB: that is not one {what}",
            largest / 1_000_000
        ));
    }
    let mut stack: Vec<Vec<Piece>> = Vec::new();
    let mut top: Option<Piece> = None;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '(' => {
                if top.is_some() {
                    return Err(format!(
                        "there is something after the {what}'s closing bracket"
                    ));
                }
                if stack.len() >= DEEPEST {
                    return Err(format!("its lists are nested too deep to be a {what}"));
                }
                stack.push(Vec::new());
            }
            ')' => {
                let done = stack.pop().ok_or("a closing bracket has no opening one")?;
                match stack.last_mut() {
                    Some(parent) => parent.push(Piece::List(done)),
                    None => top = Some(Piece::List(done)),
                }
            }
            '"' => {
                let mut word = String::new();
                loop {
                    match chars.next() {
                        None => return Err("a quoted text does not end".to_owned()),
                        Some('"') => break,
                        Some('\\') => word.extend(chars.next()),
                        Some(other) => word.push(other),
                    }
                }
                stack
                    .last_mut()
                    .ok_or("the file does not start with a bracket")?
                    .push(Piece::Word(word));
            }
            c if c.is_whitespace() => {}
            c => {
                let mut word = String::from(c);
                while let Some(&next) = chars.peek() {
                    if next.is_whitespace() || next == '(' || next == ')' {
                        break;
                    }
                    word.push(next);
                    chars.next();
                }
                stack
                    .last_mut()
                    .ok_or("the file does not start with a bracket")?
                    .push(Piece::Word(word));
            }
        }
    }
    if !stack.is_empty() {
        return Err("a bracket is not closed".to_owned());
    }
    top.ok_or_else(|| "the file is empty".to_owned())
}

impl Piece {
    pub(crate) fn list(&self) -> Option<&[Piece]> {
        match self {
            Self::List(list) => Some(list),
            Self::Word(_) => None,
        }
    }

    pub(crate) fn word(&self) -> Option<&str> {
        match self {
            Self::Word(word) => Some(word),
            Self::List(_) => None,
        }
    }
}

/// What a list is called: its first word.
pub(crate) fn head(list: &[Piece]) -> &str {
    list.first().and_then(Piece::word).unwrap_or_default()
}

/// The lists called `name` directly inside `list`.
pub(crate) fn children<'a>(list: &'a [Piece], name: &'a str) -> impl Iterator<Item = &'a [Piece]> {
    list.iter()
        .filter_map(Piece::list)
        .filter(move |child| head(child) == name)
}
