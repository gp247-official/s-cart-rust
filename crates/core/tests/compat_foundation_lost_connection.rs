//! Feature-Test: what a write does when the database connection is lost under it. Checked again at every framework
//! upgrade, because the rule "a write that must not happen twice belongs in a transaction" rests on it.
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-framework-first

mod support;

use gp247_core::testing::ConcurrentDatabase;
use gp247_core::testing::lost_connection::lose_connection_on_insert;
use laravel::db::{self, col, values};
use laravel::testing::prelude::*;

/// Table without a unique index to write to.
const TABLE: &str = "gp247_admin_extension_log";
/// Key of the rows of these tests.
const KEY: &str = "LostConnection";

/// Writes one row.
async fn write() -> laravel::Result<()> {
    db::table(TABLE)
        .insert(values! { action: "test", group: "Plugins", key: KEY, outcome: "ok", source: "cli", created_at: laravel::now() })
        .await
        .map(|_| ())
}

/// Removes the rows of these tests and returns how many there were.
async fn take_rows() -> u64 {
    db::table(TABLE)
        .filter(col("key").eq(KEY))
        .delete()
        .await
        .expect("remove the rows of the run")
}

/// On its own, the statement is sent again and the caller never hears of the loss: had the first one been stored
/// before the connection went, there would be two rows.
#[laravel::test(app = support::create_concurrent)]
async fn a_write_of_its_own_is_sent_again_after_the_connection_is_lost(app: Application) {
    let _turn = ConcurrentDatabase::ready(&app).await;
    take_rows().await;
    let lost = lose_connection_on_insert(TABLE, write).await;
    let rows = take_rows().await;
    assert!(lost.answer.is_ok(), "{lost:?}");
    assert_eq!((lost.attempts, rows), (2, 1));
}

/// In a transaction, the loss is reported and nothing is stored or sent again.
#[laravel::test(app = support::create_concurrent)]
async fn a_write_in_a_transaction_fails_once_when_the_connection_is_lost(app: Application) {
    let _turn = ConcurrentDatabase::ready(&app).await;
    take_rows().await;
    let lost = lose_connection_on_insert(TABLE, async || db::transaction(async |_| write().await).await).await;
    let rows = take_rows().await;
    assert!(lost.answer.is_err(), "{lost:?}");
    assert_eq!((lost.attempts, rows), (1, 0));
}
