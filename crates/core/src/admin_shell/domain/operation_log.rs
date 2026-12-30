//! What the operation log keeps of a write in the admin area (S-Cart PHP `LogOperation`, `LivewireOperationLog`):
//! the submitted fields without their secrets, cut to a bounded depth and size, and how the write ended.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-livewire-operation-log
// @aidlc-adr ADR-admin-shell-operation-log-middleware

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

/// What replaces a secret.
pub const MASK: &str = "***";
/// Largest row content, in bytes; the submitted fields of a larger one are left out.
pub const MAX_INPUT_BYTES: usize = 60_000;
/// Characters kept of a long text when the row would otherwise be too large.
const MAX_LONG_TEXT: usize = 500;
/// Levels of nested fields kept.
pub const MAX_DEPTH: usize = 10;
/// Width of the `path` and `user_agent` columns.
pub const MAX_TEXT: usize = 255;
/// Days rows are kept unless the site says otherwise.
pub const DEFAULT_KEEP_DAYS: u32 = 365;
/// Fewest days rows are kept, whatever the site says.
pub const MIN_KEEP_DAYS: u32 = 90;

/// A field whose name contains one of these, in any case, is a secret (the list of S-Cart PHP and
/// the usual names of payment gateways).
const SECRET_PARTS: [&str; 13] = [
    "password",
    "secret",
    "secrect_key",
    "api_key",
    "apikey",
    "token",
    "license",
    "client_id",
    "passwd",
    "passphrase",
    "private_key",
    "access_key",
    "hash_key",
];
/// Fields naming the setting that the field beside them holds the value of.
const NAMING_FIELDS: [&str; 2] = ["key", "name"];
/// Field holding the value of the setting named beside it.
const VALUE_FIELD: &str = "value";

/// How a write ended.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-livewire-operation-log
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperationResult {
    /// The handler answered.
    Done,
    /// The submitted fields were refused.
    Invalid,
    /// The administrator may not do this.
    Denied,
    /// Anything else went wrong.
    Failed,
    /// The client left, or the time was up, before the answer: the change may have been made or not.
    Interrupted,
}

impl OperationResult {
    /// The result of a request answered with the error status `status`, or with no error at all.
    pub fn of(status: Option<u16>) -> Self {
        match status {
            None => Self::Done,
            Some(422) => Self::Invalid,
            Some(401 | 403) => Self::Denied,
            Some(_) => Self::Failed,
        }
    }

    /// The word stored in the row.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::Invalid => "invalid",
            Self::Denied => "denied",
            Self::Failed => "failed",
            Self::Interrupted => "interrupted",
        }
    }
}

/// Which submitted fields are secrets.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-livewire-operation-log
#[derive(Debug, Clone, Default)]
pub struct SecretNames {
    /// Parts of names, in lower case.
    parts: Vec<String>,
    /// Whole names, in lower case.
    names: BTreeSet<String>,
}

impl SecretNames {
    /// The built-in list, the comma-separated parts of `extra`, and the fields `declared` as secrets by the
    /// configuration forms.
    pub fn new<'a>(extra: &str, declared: impl IntoIterator<Item = &'a str>) -> Self {
        let extra = extra.split(',').map(str::trim).filter(|part| !part.is_empty());
        Self {
            parts: SECRET_PARTS.into_iter().chain(extra).map(str::to_lowercase).collect(),
            names: declared.into_iter().map(str::to_lowercase).collect(),
        }
    }

    /// Whether the field `name` holds a secret.
    pub fn covers(&self, name: &str) -> bool {
        let name = name.to_lowercase();
        self.names.contains(&name) || self.parts.iter().any(|part| name.contains(part.as_str()))
    }

    /// `fields` with every secret masked, at any depth, and what lies deeper than [`MAX_DEPTH`] left out.
    pub fn scrub(&self, fields: &Map<String, Value>) -> Value {
        self.scrub_object(fields, 1)
    }

    /// One level of fields.
    fn scrub_object(&self, fields: &Map<String, Value>, depth: usize) -> Value {
        if depth > MAX_DEPTH {
            return json!({ "_depth_limit": true });
        }
        // WHY: free settings are posted as a name and a value side by side, so the name tells what the value is.
        let names_a_secret = NAMING_FIELDS
            .iter()
            .filter_map(|field| fields.get(*field)?.as_str())
            .any(|name| self.covers(name));
        let kept = fields.iter().map(|(name, value)| {
            let secret = self.covers(name) || (names_a_secret && name == VALUE_FIELD);
            let value = if secret {
                masked(value)
            } else {
                self.scrub_value(value, depth)
            };
            (name.clone(), value)
        });
        Value::Object(kept.collect())
    }

    /// The value of a field at `depth`.
    fn scrub_value(&self, value: &Value, depth: usize) -> Value {
        match value {
            Value::Object(fields) => self.scrub_object(fields, depth + 1),
            Value::Array(_) if depth >= MAX_DEPTH => json!({ "_depth_limit": true }),
            Value::Array(items) => items.iter().map(|item| self.scrub_value(item, depth + 1)).collect(),
            other => other.clone(),
        }
    }

    /// `path` with the segments that `pattern` (`/invitation/{token}/accept`) names like secrets masked, cut to its
    /// column.
    pub fn scrub_path(&self, path: &str, pattern: Option<&str>) -> String {
        let mut names = pattern.unwrap_or_default().split('/');
        let mut masked_to_the_end = false;
        let segments = path.split('/').map(|segment| {
            let parameter = names.next().and_then(|name| name.strip_prefix('{'));
            let secret = parameter.is_some_and(|name| self.covers(name));
            // WHY: `{*token}` takes every segment that follows.
            masked_to_the_end |= secret && parameter.is_some_and(|name| name.starts_with('*'));
            if secret || masked_to_the_end { MASK } else { segment }
        });
        clean_text(&segments.collect::<Vec<_>>().join("/"), MAX_TEXT)
    }
}

/// The mask, or nothing where nothing was typed: that a secret was left blank is worth knowing.
fn masked(value: &Value) -> Value {
    match value {
        Value::Null => Value::Null,
        Value::String(text) if text.is_empty() => Value::String(String::new()),
        _ => Value::String(MASK.to_owned()),
    }
}

/// `text` without control characters, cut to `max` characters.
pub fn clean_text(text: &str, max: usize) -> String {
    text.chars().filter(|c| !c.is_control()).take(max).collect()
}

/// `value` with its long texts cut, telling how much is missing.
fn shortened(value: Value) -> Value {
    match value {
        Value::String(text) => match text.char_indices().nth(MAX_LONG_TEXT) {
            Some((end, _)) => {
                let left = text[end..].chars().count();
                Value::String(format!("{}… (+{left})", &text[..end]))
            }
            None => Value::String(text),
        },
        Value::Array(items) => items.into_iter().map(shortened).collect(),
        Value::Object(fields) => Value::Object(fields.into_iter().map(|(k, v)| (k, shortened(v))).collect()),
        other => other,
    }
}

/// Whether `fields` hold a field called `name`, at any depth.
pub fn has_field(fields: &Map<String, Value>, name: &str) -> bool {
    /// The same for any value.
    fn within(value: &Value, name: &str) -> bool {
        match value {
            Value::Object(fields) => has_field(fields, name),
            Value::Array(items) => items.iter().any(|item| within(item, name)),
            _ => false,
        }
    }
    fields.iter().any(|(key, value)| key == name || within(value, name))
}

/// The `input` column of a row: how the write ended, and its fields. Fields too large for a row lose the end of their
/// long texts first, and are left out altogether only when that is not enough.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-livewire-operation-log
pub fn row_input(result: OperationResult, reason: Option<&str>, data: Value) -> String {
    let row = |data: &Value| match reason {
        Some(reason) => json!({ "result": result.code(), "reason": reason, "data": data }).to_string(),
        None => json!({ "result": result.code(), "data": data }).to_string(),
    };
    let full = row(&data);
    if full.len() <= MAX_INPUT_BYTES {
        return full;
    }
    let short = row(&shortened(data));
    if short.len() <= MAX_INPUT_BYTES {
        return short;
    }
    row(&json!({ "_truncated": true }))
}

/// Days to keep rows as the site wrote them in `raw`, never fewer than `min`. What is not a number counts as `default`:
/// a slip of the pen must not delete rows early, nor keep the site from starting.
pub fn keep_days(raw: &str, default: u32, min: u32) -> u32 {
    raw.trim().parse().unwrap_or(default).max(min)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The fields of a JSON object.
    fn fields(value: Value) -> Map<String, Value> {
        match value {
            Value::Object(fields) => fields,
            other => panic!("not an object: {other}"),
        }
    }

    /// The names of a site that adds `pin` and declares the field `merchant`.
    fn names() -> SecretNames {
        SecretNames::new(" pin , ", ["Merchant"])
    }

    #[test]
    fn secrets_are_masked_at_any_depth_and_in_any_case() {
        let scrubbed = names().scrub(&fields(json!({
            "title": "Lamp",
            "New_Password": "a", "apiKey": "b", "card_PIN": "c", "merchant": "d", "merchant_name": "kept",
            "values": { "smtp_password": "e", "host": "mail" },
            "rows": [{ "access_token": "f", "id": 1 }],
        })));
        assert_eq!(
            scrubbed,
            json!({
                "title": "Lamp",
                "New_Password": MASK, "apiKey": MASK, "card_PIN": MASK, "merchant": MASK, "merchant_name": "kept",
                "values": { "smtp_password": MASK, "host": "mail" },
                "rows": [{ "access_token": MASK, "id": 1 }],
            })
        );
    }

    #[test]
    fn a_whole_group_named_as_a_secret_is_masked() {
        let scrubbed = names().scrub(&fields(json!({ "secrets": { "a": "x" }, "tokens": ["y"] })));
        assert_eq!(scrubbed, json!({ "secrets": MASK, "tokens": MASK }));
    }

    #[test]
    fn the_value_of_a_setting_named_as_a_secret_is_masked() {
        let scrub = |key: &str| names().scrub(&fields(json!({ "key": key, "value": "v" })));
        assert_eq!(scrub("stripe_secret"), json!({ "key": "stripe_secret", "value": MASK }));
        assert_eq!(scrub("greeting"), json!({ "key": "greeting", "value": "v" }));
    }

    #[test]
    fn a_secret_left_blank_shows_as_blank() {
        let scrubbed = names().scrub(&fields(json!({ "password": "", "token": null })));
        assert_eq!(scrubbed, json!({ "password": "", "token": null }));
    }

    #[test]
    fn fields_nested_too_deep_are_left_out() {
        let mut nested = json!({ "password": "deep" });
        for _ in 0..30 {
            nested = json!({ "a": nested });
        }
        let kept = names().scrub(&fields(nested)).to_string();
        assert!(kept.contains("_depth_limit") && !kept.contains("deep\""), "{kept}");
        assert_eq!(kept.matches("\"a\"").count(), MAX_DEPTH);

        let mut lists = json!(["deep"]);
        for _ in 0..30 {
            lists = json!([lists]);
        }
        let kept = names().scrub(&fields(json!({ "a": lists }))).to_string();
        assert!(kept.contains("_depth_limit") && !kept.contains("\"deep\""), "{kept}");
    }

    #[test]
    fn tokens_of_the_path_are_masked_and_long_paths_cut() {
        let scrub = |path, pattern| names().scrub_path(path, Some(pattern));
        assert_eq!(
            scrub("/a/invite/ab%2Bcd/3", "/a/invite/{token}/{id}"),
            "/a/invite/***/3"
        );
        assert_eq!(scrub("/a/file/x/y", "/a/file/{*token}"), "/a/file/***/***");
        assert_eq!(
            names().scrub_path("/a/token", None),
            "/a/token",
            "a fixed segment is no secret"
        );
        assert_eq!(names().scrub_path(&"é".repeat(300), None).chars().count(), MAX_TEXT);
    }

    #[test]
    fn a_row_too_large_loses_its_long_texts_before_its_fields() {
        let parsed = |row: &str| serde_json::from_str::<Value>(row).unwrap();
        let small = row_input(OperationResult::Invalid, None, json!({ "a": 1 }));
        assert_eq!(parsed(&small), json!({ "result": "invalid", "data": { "a": 1 } }));

        let long = "é".repeat(MAX_INPUT_BYTES);
        let large = row_input(
            OperationResult::Done,
            None,
            json!({ "ids": [7], "rows": [{ "text": long }] }),
        );
        let data = &parsed(&large)["data"];
        assert_eq!(data["ids"], json!([7]));
        let text = data["rows"][0]["text"].as_str().unwrap();
        assert!(text.starts_with("éé") && text.ends_with("… (+59500)"), "{text}");

        let many = json!((0..20_000).collect::<Vec<_>>());
        let endless = row_input(OperationResult::Denied, Some("no_permission"), json!({ "ids": many }));
        assert_eq!(
            parsed(&endless),
            json!({ "result": "denied", "reason": "no_permission", "data": { "_truncated": true } })
        );
    }

    #[test]
    fn a_field_is_found_at_any_depth() {
        let form = fields(json!({ "product": [{ "custom_fields": {} }] }));
        assert!(has_field(&form, "custom_fields") && !has_field(&form, "values"));
    }

    #[test]
    fn the_status_of_the_error_tells_the_result() {
        let results =
            [None, Some(422), Some(403), Some(401), Some(404), Some(500)].map(|s| OperationResult::of(s).code());
        assert_eq!(results, ["done", "invalid", "denied", "denied", "failed", "failed"]);
    }

    #[test]
    fn rows_are_never_kept_fewer_days_than_the_minimum() {
        let days = |raw| keep_days(raw, DEFAULT_KEEP_DAYS, MIN_KEEP_DAYS);
        assert_eq!(["0", "89", " 400 "].map(days), [90, 90, 400]);
        assert_eq!(
            ["", "365d", "-1", "99999999999"].map(days),
            [365; 4],
            "what is no number keeps the default"
        );
    }

    #[test]
    fn control_characters_are_dropped() {
        assert_eq!(clean_text("a\u{0}b\nc", 2), "ab");
    }
}
