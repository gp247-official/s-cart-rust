//! The product search index from the command line, and the hourly look at the products it does not show yet.
// @aidlc-unit storefront
// @aidlc-story US-CLI-product-search-index-rebuild
// @aidlc-story US-CMP-product-search-index-schema
// @aidlc-adr ADR-storefront-product-search-index

use gp247_core::system_cli::{CommandReport, ErrorCode, OutputFormat, Precondition, run_reported};
use laravel::console::{Console, command};
use laravel::container::Registrar;
use serde_json::{Value, json};

use super::jobs::{SliceOutcome, begin_rebuild, catch_up_later, rebuild_is_running, rebuild_slice};
use crate::storefront::application::search_index::progress;
use crate::storefront::application::search_state::status;

/// Error of a run that found another one at work.
const REBUILD_RUNNING: ErrorCode = ErrorCode::new("rebuild_running");
/// Scheduled task indexing the products whose own job was given up.
pub const CATCH_UP_TASK: &str = "gp247-product-search-catch-up";

/// Registers the task.
///
/// AI-DLC: unit storefront · story US-CMP-product-search-index-schema
pub fn register(app: &mut Registrar) {
    app.schedule()
        .call(|| async {
            if let Err(error) = catch_up_later().await {
                laravel::report(error);
            }
        })
        .name(CATCH_UP_TASK)
        .hourly()
        .on_one_runner();
}

/// The state of the index, for people and programs.
async fn state() -> laravel::Result<Value> {
    let now = status().await?;
    let progress = progress(now.cursor.as_deref()).await?;
    Ok(json!({
        "state": now.state.as_str(),
        "rebuilding": rebuild_is_running().await?,
        "built_at": now.built_at,
        "products": progress.products,
        "indexed": progress.indexed,
        "waiting": progress.waiting(),
    }))
}

/// Prints `state` for people.
fn tell(console: &mut Console, state: &Value) {
    console.info(format!(
        "Index: {}. {} of {} products are up to date, {} wait.",
        state["state"].as_str().unwrap_or_default(),
        state["indexed"],
        state["products"],
        state["waiting"],
    ));
}

/// Rebuild the product search index now, or with `--status` only tell how far it is.
///
/// The shop goes on searching the index it has. A run that was interrupted can be started again after a minute.
#[command("gp247:shop-search-index")]
pub async fn search_index_command(
    /// Only show the state of the index
    #[arg(long)]
    status: bool,
    #[command(flatten)] format: OutputFormat,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:shop-search-index", format);
    run_reported(console, &mut report, async |console, report| {
        // WHY: no production block (rule data-safety D2) — the index is made from the products and changes none.
        if let Some(code) = report.require(console, Precondition::Installed).await {
            return Ok(code);
        }
        if !status {
            let owner = laravel::str::ulid().to_string();
            if !begin_rebuild(&owner).await? {
                return Ok(refused(console, report, "A rebuild is already running."));
            }
            loop {
                match rebuild_slice(&owner).await? {
                    SliceOutcome::Continue(_) => {}
                    SliceOutcome::Done => break,
                    SliceOutcome::LockLost => {
                        return Ok(refused(console, report, "Another rebuild took over; this one stopped."));
                    }
                }
            }
        }
        let state = state().await?;
        Ok(report.success(console, state.clone(), |console| tell(console, &state)))
    })
    .await
}

/// Ends the run because another rebuild is on it.
fn refused(console: &mut Console, report: &mut CommandReport, message: &str) -> u8 {
    report.failure(console, REBUILD_RUNNING, message, Value::Null)
}
