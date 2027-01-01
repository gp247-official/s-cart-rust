//! Changes an agent makes in two steps: the first call changes nothing, tells what would change and gives a code; the second carries the
//! code and makes the change. A code stands for one change by one token, lasts five minutes and is used once — also when it is sent
//! with another change, so nobody tries codes out.
// @aidlc-unit plugin-mcp-server
// @aidlc-story US-plugin-mcp-server-order-status-write
// @aidlc-story US-plugin-mcp-server-shipping-status-write
// @aidlc-story US-plugin-mcp-server-stock-adjust-write
// @aidlc-story US-plugin-mcp-server-seo-write

use gp247_core::plugin_manager::application::verifier::sha256_hex;
use laravel::cache;
use laravel::time::ToSpan;
use serde_json::{Value, json};

use super::caller::Caller;
use super::tools::ToolError;
use crate::plugin_mcp_server::domain::arguments::{Arguments, Refusal};

/// Parameter a code comes back in.
pub const PARAMETER: &str = "confirm_code";
/// Minutes a code lasts.
const MINUTES: i64 = 5;
/// Characters of a code.
const LENGTH: usize = 24;
const WRONG: &str = "The confirm_code is wrong, used, expired or belongs to another change. Nothing was changed. Call again without \
                     confirm_code for a new preview and show it to the user.";

/// A change an agent wants to make.
///
/// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-order-status-write
pub struct Change<'c> {
    /// Tool that makes it.
    pub tool: &'static str,
    /// Everything that makes it this change and no other.
    pub terms: Value,
    /// What it will do, for the user to agree to.
    pub preview: Value,
    /// Who asks.
    pub caller: &'c Caller,
}

impl Change<'_> {
    /// What a code stands for.
    fn meaning(&self) -> String {
        let change = json!([self.caller.token.id, self.tool, self.terms]).to_string();
        sha256_hex(change.as_bytes())
    }

    /// Nothing when `sent` confirms the change, so it may be made now; the answer with the preview and a code when it does not try to.
    ///
    /// # Errors
    ///
    /// The code does not confirm this change; the cache fails (and then nothing may be changed).
    ///
    /// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-order-status-write
    pub async fn confirmed(self, sent: &Arguments) -> Result<Option<Value>, ToolError> {
        let Some(code) = sent.text(PARAMETER, 64)? else {
            let code = laravel::str::random(LENGTH);
            cache::put(&key(&code), self.meaning(), MINUTES.minutes()).await?;
            return Ok(Some(json!({
                "applied": false,
                "preview": self.preview,
                PARAMETER: code,
                "expires_in_seconds": MINUTES * 60,
            })));
        };
        let key = key(&code);
        let Some(meant) = cache::get::<String>(&key).await? else {
            return Err(Refusal(WRONG.to_owned()).into());
        };
        // WHY not pull: two calls at once may both read a value before it goes, while only one of them can add a mark.
        let first = cache::add(&format!("{key}:used"), true, MINUTES.minutes()).await?;
        cache::forget(&key).await?;
        if first && meant == self.meaning() {
            Ok(None)
        } else {
            Err(Refusal(WRONG.to_owned()).into())
        }
    }
}

/// Where a code is kept. WHY hashed: whoever reads the cache finds no code to use.
fn key(code: &str) -> String {
    format!("gp247:mcp:confirm:{}", sha256_hex(code.as_bytes()))
}
