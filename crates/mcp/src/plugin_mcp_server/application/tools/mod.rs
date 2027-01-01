//! What each tool finds or changes. They go through the shop's own services where there is one, and keep to the store of the account.
// @aidlc-unit plugin-mcp-server

pub mod changes;
pub mod customers;
pub mod order_changes;
pub mod orders;
pub mod products;
pub mod sales;
pub mod seo;
pub mod seo_changes;
pub mod stock;

use laravel::numeric::Decimal;
use laravel::pagination::Paginator;
use serde_json::{Value, json};

use crate::plugin_mcp_server::domain::arguments::{Arguments, Refusal};
use gp247_core::compat_foundation::application::api::reading::json_number;

/// What the history of an order says of a change made by an agent.
const SOURCE: &str = "MCP";

/// Why a tool has no answer.
#[derive(Debug, thiserror::Error)]
pub enum ToolError {
    /// The agent can do something about it.
    #[error(transparent)]
    Refused(#[from] Refusal),
    /// The shop broke; what happened is for its log only.
    #[error("{0}")]
    Broken(laravel::Error),
}

impl From<laravel::Error> for ToolError {
    fn from(error: laravel::Error) -> Self {
        Self::Broken(error)
    }
}

/// What a tool tells.
pub type Told = Result<Value, ToolError>;

/// The text `name` as somebody would type it: without control characters, blank when it was not sent.
fn typed(sent: &Arguments, name: &str, most: usize) -> Result<String, Refusal> {
    let text = sent.text(name, most)?.unwrap_or_default();
    let text: String = text.chars().filter(|c| *c == '\n' || !c.is_control()).collect();
    Ok(text.trim().to_owned())
}

/// `page` as every list is told.
fn paged<T>(page: Paginator<T>, tell: impl Fn(T) -> Value) -> Value {
    let (number, size, total, last) = (page.current_page(), page.per_page(), page.total(), page.last_page());
    let items: Vec<Value> = page.into_items().into_iter().map(tell).collect();
    json!({ "items": items, "page": number, "per_page": size, "total": total, "last_page": last })
}

/// An amount as a number; nothing counts as zero.
fn number(amount: Option<&Decimal>) -> Value {
    amount.map_or_else(|| json!(0), json_number)
}
