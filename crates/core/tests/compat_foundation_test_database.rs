//! Feature-Test: database tests are fenced to the dedicated test database.
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-test-database-guard

mod support;

use laravel::testing::prelude::*;

/// A test that touches the database is connected to a `scart_test*` copy, never the development database.
#[laravel::test(app = support::create)]
async fn database_tests_run_only_on_the_dedicated_scart_test_database(_app: Application) {
    gp247_core::testing::assert_test_database().await;
}
