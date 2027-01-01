//! The kinds of events a crate or plugin records: their names, what each may say and the admin screen it belongs to.
// @aidlc-unit api-sync
// @aidlc-story US-api-sync-event-record
// @aidlc-story US-api-sync-event-read

use serde_json::{Map, Value};

/// Longest name of a kind.
const NAME_MAX: usize = 64;

/// A kind of event.
///
/// AI-DLC: unit api-sync · story US-api-sync-event-record
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EventType {
    /// `<subject>.<what happened>`, in lower case.
    pub name: &'static str,
    /// What the event may say. Anything else is dropped when it is recorded: an event names what changed and never carries
    /// the name, address or e-mail of a person.
    pub fields: &'static [&'static str],
    /// Admin screen, relative to the admin prefix: whoever may open it may read these events.
    pub screen: &'static str,
}

impl EventType {
    /// The fields of `data` this kind may say.
    pub fn keep(&self, data: Value) -> Value {
        let Value::Object(mut sent) = data else {
            return Value::Object(Map::new());
        };
        sent.retain(|name, _| self.fields.contains(&name.as_str()));
        Value::Object(sent)
    }
}

/// Whether `name` is parts of lower-case letters, digits and `_`, at least two, joined by dots.
pub fn is_event_name(name: &str) -> bool {
    let part = |part: &str| {
        part.starts_with(|first: char| first.is_ascii_lowercase())
            && part
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
    };
    name.len() <= NAME_MAX && name.contains('.') && name.split('.').all(part)
}

/// Every kind of event of the application.
///
/// AI-DLC: unit api-sync · story US-api-sync-event-record
#[derive(Debug, Clone, Default)]
pub struct EventTypes(Vec<EventType>);

impl EventTypes {
    /// Adds a kind; one that is badly named or whose name is taken is left out.
    pub fn add(&mut self, kind: EventType) -> &mut Self {
        if is_event_name(kind.name) && self.get(kind.name).is_none() {
            self.0.push(kind);
        } else {
            tracing::warn!(event = kind.name, "event type left out: its name is taken or malformed");
        }
        self
    }

    /// The kind called `name`.
    pub fn get(&self, name: &str) -> Option<&EventType> {
        self.0.iter().find(|kind| kind.name == name)
    }

    /// The kinds, in the order they were added.
    pub fn iter(&self) -> impl Iterator<Item = &EventType> {
        self.0.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const MOVED: EventType = EventType {
        name: "stock.changed",
        fields: &["delta", "stock"],
        screen: "product",
    };

    #[test]
    fn a_name_says_what_and_what_happened() {
        for name in ["stock.changed", "order.payment_status_changed", "a.b.c2"] {
            assert!(is_event_name(name), "{name}");
        }
        let long = format!("a.{}", "b".repeat(63));
        for name in [
            "",
            "stock",
            "Stock.changed",
            "stock.",
            ".x",
            "stock..x",
            "1a.b",
            "a.b-c",
            long.as_str(),
        ] {
            assert!(!is_event_name(name), "{name}");
        }
    }

    #[test]
    fn an_event_says_only_what_its_kind_allows() {
        let kept = MOVED.keep(json!({ "delta": -1, "email": "a@example.com" }));
        assert_eq!(kept, json!({ "delta": -1 }));
        assert_eq!(MOVED.keep(json!("text")), json!({}));
    }

    #[test]
    fn a_name_is_given_once() {
        let mut kinds = EventTypes::default();
        kinds
            .add(MOVED)
            .add(EventType {
                screen: "other",
                ..MOVED
            })
            .add(EventType { name: "bad", ..MOVED });
        assert_eq!(kinds.iter().count(), 1);
        assert_eq!(kinds.get("stock.changed").map(|kind| kind.screen), Some("product"));
    }
}
