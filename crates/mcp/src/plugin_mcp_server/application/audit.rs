//! Every call of a tool leaves a line in the operation log: who, with which token, what was asked and how it ended. Never a token, a
//! code to confirm with, or how to reach a person.
// @aidlc-unit plugin-mcp-server
// @aidlc-story US-plugin-mcp-server-audit-log

use gp247_core::admin_shell::application::operation_log::{Entry, record};
use laravel::context::Context;
use serde_json::{Map, Value, json};

use super::caller::Caller;
use super::confirmations::PARAMETER as CONFIRMATION;
use crate::plugin_mcp_server::domain::arguments::Arguments;
use crate::plugin_mcp_server::domain::mask::{logged_id, scrubbed};

/// Longest text of a parameter that is logged.
const TEXT_MAX: usize = 500;
/// Most parameters that are logged.
const MOST: usize = 30;
/// Parameter that may hold anything about a customer; only how long it is gets logged.
const NOTE: &str = "note";

/// How a call ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The tool answered.
    Done,
    /// The account or the token may not use the tool.
    Denied,
    /// The tool refused, and why; or it broke.
    Error(String),
}

/// Where a request came from.
#[derive(Debug, Clone, Default)]
pub struct From {
    /// Address.
    pub ip: String,
    /// Program.
    pub user_agent: String,
}

/// The line of a call, written when the call ends — or is abandoned: an agent that hangs up leaves one too.
///
/// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-audit-log
pub struct Line(Option<Draft>);

/// What is known of a call before it ends.
struct Draft {
    entry: Entry,
    token: Value,
    arguments: Map<String, Value>,
}

impl Draft {
    /// Writes the line. WHY even while the site records no operations: this is somebody's data on its way out of the site, to a
    /// company that is not the owner's.
    async fn write(mut self, outcome: &str, error: Option<String>) {
        self.entry.input = json!({
            "token": self.token,
            "arguments": self.arguments,
            "outcome": outcome,
            "error": error,
        })
        .to_string();
        record(self.entry).await;
    }
}

impl Line {
    /// Starts the line of a call of `tool` by `caller`.
    pub fn of(caller: &Caller, from: &From, tool: &str, arguments: &Arguments) -> Self {
        Self(Some(Draft {
            entry: Entry {
                user_id: caller.user.id.clone(),
                method: "MCP".to_owned(),
                path: format!("mcp/{tool}"),
                ip: from.ip.clone(),
                user_agent: from.user_agent.clone(),
                input: String::new(),
            },
            token: json!({ "id": caller.token.id, "name": caller.token.name }),
            arguments: told(arguments.sent()),
        }))
    }

    /// Writes it. A failure is reported and never changes the answer.
    pub async fn ended(mut self, outcome: &Outcome) {
        let (word, error) = match outcome {
            Outcome::Done => ("ok", None),
            Outcome::Denied => ("denied", None),
            Outcome::Error(why) => ("error", Some(scrubbed(why))),
        };
        if let Some(draft) = self.0.take() {
            draft.write(word, error).await;
        }
    }
}

impl Drop for Line {
    /// Hands the line of an abandoned call to a background task.
    fn drop(&mut self) {
        let Some(draft) = self.0.take() else { return };
        // WHY: outside the application there is nothing to write with, and a panic here would abort the process.
        if Context::current().is_none() {
            return;
        }
        let line = async move {
            draft.write("interrupted", None).await;
            Ok(())
        };
        if let Err(error) = laravel::task::background(line) {
            tracing::error!(%error, "an abandoned MCP call was not recorded");
        }
    }
}

/// The parameters as they are logged.
fn told(sent: &Map<String, Value>) -> Map<String, Value> {
    sent.iter()
        .take(MOST)
        .map(|(name, value)| {
            let name = scrubbed(&name.chars().take(64).collect::<String>());
            let is_id = name == "id" || name.ends_with("_id");
            let value = match value {
                _ if name == CONFIRMATION => json!("***"),
                Value::String(text) if name == NOTE => json!(format!("[{} characters]", text.chars().count())),
                Value::String(text) if is_id => json!(logged_id(&text.chars().take(64).collect::<String>())),
                Value::Number(number) => match scrubbed(&number.to_string()) {
                    same if same == number.to_string() => value.clone(),
                    hidden => json!(hidden),
                },
                Value::String(text) => json!(scrubbed(&text.chars().take(TEXT_MAX).collect::<String>())),
                Value::Array(items) => json!(format!("[{} items]", items.len())),
                Value::Object(_) => json!("[object]"),
                plain => plain.clone(),
            };
            (name, value)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_holds_no_secret_and_nobody() {
        let sent = json!({
            "keyword": "ann@example.com", "confirm_code": "abc", "types": ["a", "b"], "page": 2, "o": {}, "phone": 901_234_567,
            "order_id": "O-260101-77", "note": "Ann wants it after five", "customer_id": "0901234567", "ann@example.com": 1,
        });
        let told = Value::Object(told(sent.as_object().expect("fields")));
        assert_eq!(told["keyword"], "a***@e***.com");
        assert_eq!(
            (&told["confirm_code"], &told["types"]),
            (&json!("***"), &json!("[2 items]"))
        );
        assert_eq!((&told["phone"], &told["customer_id"]), (&json!("***"), &json!("***")));
        assert_eq!(
            (&told["order_id"], &told["a***@e***.com"]),
            (&json!("O-260101-77"), &json!(1))
        );
        assert_eq!(told["note"], "[23 characters]");
        assert_eq!((&told["page"], &told["o"]), (&json!(2), &json!("[object]")));
    }
}
