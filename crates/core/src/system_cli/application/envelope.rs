//! Machine-readable result of a `gp247:*` command (`--json`): the envelope S-Cart PHP prints.
// @aidlc-unit system-cli
// @aidlc-story US-CLI-001
// @aidlc-adr ADR-system-cli-command-output-envelope

use serde::Serialize;
use serde_json::{Map, Value};

/// Stable snake_case code of a failed command, shared with S-Cart PHP where PHP has one.
///
/// AI-DLC: unit system-cli · story US-CLI-001
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct ErrorCode(&'static str);

impl ErrorCode {
    /// An unexpected failure; the message never carries connection strings or SQL.
    pub const INTERNAL_ERROR: Self = Self("internal_error");
    /// The database could not be reached.
    pub const DATABASE_UNREACHABLE: Self = Self("database_unreachable");
    /// The core tables are missing: the site is not installed yet.
    pub const NOT_INSTALLED: Self = Self("not_installed");
    /// A change needs `--force` when nobody can answer the confirmation.
    pub const CONFIRMATION_REQUIRED: Self = Self("confirmation_required");
    /// Arguments or options were refused; `data.errors` lists them per field.
    pub const INVALID_INPUT: Self = Self("invalid_input");
    /// A password had to be given and none was.
    pub const PASSWORD_REQUIRED: Self = Self("password_required");

    /// A command-specific code, such as `user_not_found`.
    pub const fn new(code: &'static str) -> Self {
        Self(code)
    }

    /// The code as printed.
    pub const fn as_str(self) -> &'static str {
        self.0
    }
}

/// `error` member of a failed envelope.
///
/// AI-DLC: unit system-cli · story US-CLI-001
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ErrorBody {
    /// Stable code.
    pub code: ErrorCode,
    /// Human-readable explanation, safe to show.
    pub message: String,
}

/// `{ok, command, data, warnings, error}`, exactly one per `--json` run.
///
/// AI-DLC: unit system-cli · story US-CLI-001
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Envelope {
    /// Whether the command did what it was asked.
    pub ok: bool,
    /// Command name, such as `gp247:doctor`.
    pub command: String,
    /// Result; always an object.
    pub data: Map<String, Value>,
    /// Non-fatal problems, also printed to stderr.
    pub warnings: Vec<String>,
    /// Why the command failed; `null` on success.
    pub error: Option<ErrorBody>,
}

impl Envelope {
    /// Envelope of a successful run.
    pub fn success(command: &str, data: Value, warnings: Vec<String>) -> Self {
        Self {
            ok: true,
            command: command.to_string(),
            data: into_object(data),
            warnings,
            error: None,
        }
    }

    /// Envelope of a failed run.
    pub fn failure(command: &str, code: ErrorCode, message: &str, data: Value, warnings: Vec<String>) -> Self {
        Self {
            ok: false,
            command: command.to_string(),
            data: into_object(data),
            warnings,
            error: Some(ErrorBody {
                code,
                message: message.to_string(),
            }),
        }
    }

    /// Process exit status: `0` when `ok`, `1` otherwise (ADR-system-cli-command-output-envelope, D4).
    pub const fn exit_code(&self) -> u8 {
        if self.ok { 0 } else { 1 }
    }

    /// The envelope as one line of JSON.
    pub fn to_line(&self) -> String {
        // WHY: every member is a string, bool, map of JSON values or vector of strings, so serializing
        // cannot fail; the fallback still keeps stdout a valid JSON object.
        serde_json::to_string(self)
            .unwrap_or_else(|_| r#"{"ok":false,"command":"","data":{},"warnings":[],"error":null}"#.to_string())
    }
}

/// `data` as an object: `null` becomes `{}`, any other non-object value is kept under `value`.
fn into_object(data: Value) -> Map<String, Value> {
    match data {
        Value::Object(map) => map,
        Value::Null => Map::new(),
        other => Map::from_iter([("value".to_string(), other)]),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_successful_envelope_has_the_php_shape_and_exits_zero() {
        let envelope = Envelope::success("gp247:info", json!({"installed": true}), vec![]);
        let parsed: Value = serde_json::from_str(&envelope.to_line()).unwrap();
        assert_eq!(
            parsed,
            json!({"ok": true, "command": "gp247:info", "data": {"installed": true}, "warnings": [], "error": null})
        );
        assert_eq!(envelope.exit_code(), 0);
    }

    #[test]
    fn a_failed_envelope_carries_the_code_and_message_and_exits_one() {
        let envelope = Envelope::failure(
            "gp247:admin-password",
            ErrorCode::new("user_not_found"),
            "No administrator named `bob`.",
            Value::Null,
            vec!["careful".into()],
        );
        let parsed: Value = serde_json::from_str(&envelope.to_line()).unwrap();
        assert_eq!(parsed["ok"], json!(false));
        assert_eq!(parsed["data"], json!({}));
        assert_eq!(parsed["warnings"], json!(["careful"]));
        assert_eq!(
            parsed["error"],
            json!({"code": "user_not_found", "message": "No administrator named `bob`."})
        );
        assert_eq!(envelope.exit_code(), 1);
    }

    #[test]
    fn data_is_always_an_object() {
        assert_eq!(Envelope::success("x", json!(null), vec![]).data, Map::new());
        assert_eq!(Envelope::success("x", json!("k"), vec![]).data["value"], json!("k"));
    }

    #[test]
    fn the_envelope_is_a_single_line() {
        let envelope = Envelope::success("x", json!({"text": "a\nb"}), vec![]);
        assert!(!envelope.to_line().contains('\n'));
    }

    #[test]
    fn shared_codes_are_stable_snake_case() {
        for code in [
            ErrorCode::INTERNAL_ERROR,
            ErrorCode::DATABASE_UNREACHABLE,
            ErrorCode::NOT_INSTALLED,
            ErrorCode::CONFIRMATION_REQUIRED,
            ErrorCode::INVALID_INPUT,
            ErrorCode::PASSWORD_REQUIRED,
        ] {
            assert!(code.as_str().chars().all(|c| c.is_ascii_lowercase() || c == '_'));
        }
    }
}
