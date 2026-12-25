use serde::{Deserialize, Serialize};

/// What the backend tells every connected page and agent, over the one
/// WebSocket. On the wire an event is `{"type": "...", "data": {...}}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum Event {
    /// The first event on every connection: what is true right now, so a
    /// page needs no second request to draw itself.
    #[serde(rename = "hello")]
    Hello {
        version: String,
        project: Option<String>,
    },
    /// Another project was selected, or none.
    #[serde(rename = "project.selected")]
    ProjectSelected { project: Option<String> },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wire_form_is_type_and_data() {
        let event = Event::ProjectSelected {
            project: Some("fuzz".into()),
        };
        let json = serde_json::to_string(&event).unwrap();
        assert_eq!(
            json,
            r#"{"type":"project.selected","data":{"project":"fuzz"}}"#
        );
        assert_eq!(serde_json::from_str::<Event>(&json).unwrap(), event);
    }
}
