//! What an agent passes to a tool. Agents are lenient with types, so a number may come as text; what cannot be meant is refused with
//! a sentence the agent can act on.
// @aidlc-unit plugin-mcp-server
// @aidlc-story US-plugin-mcp-server-catalog-read

use laravel::numeric::Decimal;
use laravel::time::civil::Date;
use laravel::time::fmt::strtime;
use serde_json::{Map, Value};

/// Why a tool did not do what it was asked, in words for the agent.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct Refusal(pub String);

impl Refusal {
    /// The record is not there, or not the account's to see: one answer for both.
    pub fn not_found() -> Self {
        Self("Not found.".to_owned())
    }
}

/// The parameters of a call.
#[derive(Debug, Clone, Default)]
pub struct Arguments(Map<String, Value>);

impl From<Map<String, Value>> for Arguments {
    fn from(sent: Map<String, Value>) -> Self {
        Self(sent)
    }
}

impl Arguments {
    /// Everything sent, for the log.
    pub fn sent(&self) -> &Map<String, Value> {
        &self.0
    }

    /// The text `name`; nothing when it is missing or blank.
    ///
    /// # Errors
    ///
    /// It is no text, or longer than `most` characters.
    pub fn text(&self, name: &str, most: usize) -> Result<Option<String>, Refusal> {
        let text = match self.0.get(name) {
            None | Some(Value::Null) => return Ok(None),
            Some(Value::String(text)) => text.trim().to_owned(),
            Some(Value::Number(number)) => number.to_string(),
            Some(_) => return Err(Refusal(format!("{name} must be a text."))),
        };
        if text.chars().count() > most {
            return Err(Refusal(format!("{name} must have at most {most} characters.")));
        }
        if text.contains('\0') {
            return Err(Refusal(format!("{name} holds a character that is not text.")));
        }
        Ok((!text.is_empty()).then_some(text))
    }

    /// The text `name` of a change: blank when it was sent blank, which clears what is there; nothing when it was not sent.
    ///
    /// # Errors
    ///
    /// As [`Self::text`].
    pub fn cleared(&self, name: &str, most: usize) -> Result<Option<String>, Refusal> {
        let text = self.text(name, most)?;
        let sent = self.0.get(name).is_some_and(|value| !value.is_null());
        Ok(sent.then(|| text.unwrap_or_default()))
    }

    /// The number `name`, exactly as it was sent.
    ///
    /// # Errors
    ///
    /// It is no number, or further than `most` from zero.
    pub fn amount(&self, name: &str, most: i64) -> Result<Option<Decimal>, Refusal> {
        let Some(text) = self.text(name, 40)? else {
            return Ok(None);
        };
        let most = Decimal::from(most);
        text.parse::<Decimal>()
            .ok()
            .filter(|number| *number <= most && *number >= -most.clone())
            .map(Some)
            .ok_or_else(|| Refusal(format!("{name} must be a number from -{most} to {most}.")))
    }

    /// The text `name`, which must be there.
    ///
    /// # Errors
    ///
    /// As [`Self::text`], or it is missing.
    pub fn needed(&self, name: &str, most: usize) -> Result<String, Refusal> {
        self.text(name, most)?
            .ok_or_else(|| Refusal(format!("{name} is required.")))
    }

    /// The whole number `name`.
    ///
    /// # Errors
    ///
    /// It is no whole number, or outside `least..=most`.
    pub fn whole(&self, name: &str, least: i64, most: i64) -> Result<Option<i64>, Refusal> {
        let number = match self.0.get(name) {
            None | Some(Value::Null) => return Ok(None),
            Some(Value::String(text)) if text.trim().is_empty() => return Ok(None),
            Some(Value::String(text)) => text.trim().parse().ok(),
            Some(number) => number.as_i64(),
        };
        match number {
            Some(number) if (least..=most).contains(&number) => Ok(Some(number)),
            _ => Err(Refusal(format!(
                "{name} must be a whole number from {least} to {most}."
            ))),
        }
    }

    /// The yes or no `name`; no when it is missing.
    ///
    /// # Errors
    ///
    /// It is neither.
    pub fn flag(&self, name: &str) -> Result<bool, Refusal> {
        match self.0.get(name) {
            None | Some(Value::Null) => Ok(false),
            Some(Value::Bool(flag)) => Ok(*flag),
            Some(Value::String(text)) if text == "true" => Ok(true),
            Some(Value::String(text)) if text == "false" => Ok(false),
            Some(_) => Err(Refusal(format!("{name} must be true or false."))),
        }
    }

    /// The yes or no `name`; nothing when it was not sent.
    ///
    /// # Errors
    ///
    /// It is neither.
    pub fn choose(&self, name: &str) -> Result<Option<bool>, Refusal> {
        match self.0.get(name) {
            None | Some(Value::Null) => Ok(None),
            Some(_) => self.flag(name).map(Some),
        }
    }

    /// The choice `name`, one of `choices`.
    ///
    /// # Errors
    ///
    /// It is none of them.
    pub fn choice(&self, name: &str, choices: &[&'static str]) -> Result<Option<&'static str>, Refusal> {
        let Some(text) = self.text(name, 64)? else {
            return Ok(None);
        };
        choices
            .iter()
            .copied()
            .find(|choice| *choice == text)
            .map(Some)
            .ok_or_else(|| Refusal(format!("{name} must be one of: {}.", choices.join(", "))))
    }

    /// The day `name`, written as `2026-12-31`.
    ///
    /// # Errors
    ///
    /// It is no day.
    pub fn day(&self, name: &str) -> Result<Option<Date>, Refusal> {
        let Some(text) = self.text(name, 20)? else {
            return Ok(None);
        };
        let day = strtime::parse("%Y-%m-%d", &text).and_then(|parsed| parsed.to_date());
        // WHY the year: the database knows none before the first.
        day.ok()
            .filter(|day| day.year() >= 1)
            .map(Some)
            .ok_or_else(|| Refusal(format!("Invalid date \"{text}\" in {name} (expected YYYY-MM-DD).")))
    }

    /// The list of texts `name`, at most `most` of them.
    ///
    /// # Errors
    ///
    /// It is no list of texts, or too long.
    pub fn texts(&self, name: &str, most: usize) -> Result<Vec<String>, Refusal> {
        let wrong = || Refusal(format!("{name} must be a list of at most {most} texts."));
        match self.0.get(name) {
            None | Some(Value::Null) => Ok(Vec::new()),
            Some(Value::Array(items)) if items.len() <= most => items
                .iter()
                .map(|item| item.as_str().map(str::to_owned).ok_or_else(wrong))
                .collect(),
            Some(_) => Err(wrong()),
        }
    }

    /// Page and size of a list: `page` from 1, `per_page` at most 50, 20 when it is missing.
    ///
    /// # Errors
    ///
    /// They are no numbers.
    pub fn page(&self) -> Result<(u64, u64), Refusal> {
        let page = self.whole("page", 1, 100_000)?.unwrap_or(1);
        let size = self.whole("per_page", 1, i64::from(i32::MAX))?.unwrap_or(20).min(50);
        Ok((page.unsigned_abs(), size.unsigned_abs()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sent(value: Value) -> Arguments {
        match value {
            Value::Object(sent) => Arguments(sent),
            other => panic!("{other}"),
        }
    }

    #[test]
    fn numbers_may_come_as_text_and_texts_as_numbers() {
        let sent = sent(json!({ "page": "2", "id": 12, "blank": " ", "none": null, "per_page": 500 }));
        assert_eq!(sent.page(), Ok((2, 50)));
        assert_eq!(sent.text("id", 5), Ok(Some("12".into())));
        assert_eq!((sent.text("blank", 5), sent.text("none", 5)), (Ok(None), Ok(None)));
        assert_eq!(Arguments::default().page(), Ok((1, 20)));
    }

    #[test]
    fn what_cannot_be_meant_is_told() {
        let sent = sent(json!({
            "n": 1.5, "big": 99, "day": "31/12/2026", "sort": "price; drop", "list": [1], "flag": 3, "t": ["x"], "zero": "a\u{0}",
        }));
        assert!(sent.whole("n", 0, 9).is_err() && sent.whole("big", 0, 9).is_err());
        assert!(
            Arguments::from(json!({ "d": "0000-01-01" }).as_object().cloned().unwrap_or_default())
                .day("d")
                .is_err()
        );
        assert!(sent.day("day").is_err() && sent.flag("flag").is_err());
        assert!(sent.texts("list", 5).is_err() && sent.text("t", 5).is_err() && sent.text("zero", 5).is_err());
        assert_eq!(
            sent.choice("sort", &["price", "sku"]).unwrap_err().0,
            "sort must be one of: price, sku."
        );
        assert_eq!(sent.needed("id", 5).unwrap_err().0, "id is required.");
        assert!(sent.text("day", 3).is_err());
    }

    #[test]
    fn a_change_tells_what_is_cleared_from_what_is_not_sent() {
        let sent = sent(
            json!({ "title": " ", "none": null, "text": "a", "off": false, "delta": -2.50, "big": "1000001", "n": "x" }),
        );
        assert_eq!(sent.cleared("title", 5), Ok(Some(String::new())));
        assert_eq!((sent.cleared("none", 5), sent.cleared("gone", 5)), (Ok(None), Ok(None)));
        assert_eq!(sent.cleared("text", 5), Ok(Some("a".into())));
        assert_eq!((sent.choose("off"), sent.choose("gone")), (Ok(Some(false)), Ok(None)));
        assert_eq!(
            sent.amount("delta", 9).unwrap().unwrap(),
            "-2.5".parse::<Decimal>().unwrap()
        );
        assert_eq!(sent.amount("gone", 9), Ok(None));
        assert!(sent.amount("big", 1_000_000).is_err() && sent.amount("n", 9).is_err() && sent.choose("n").is_err());
    }

    #[test]
    fn days_flags_and_lists_are_read() {
        let sent = sent(json!({ "day": "2026-12-31", "flag": "true", "list": ["a", "b"] }));
        assert_eq!(sent.day("day").unwrap().unwrap().to_string(), "2026-12-31");
        assert_eq!((sent.flag("flag"), sent.flag("none")), (Ok(true), Ok(false)));
        assert_eq!(sent.texts("list", 2).unwrap(), ["a", "b"]);
    }
}
