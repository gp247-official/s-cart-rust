//! Test application of the `s-cart` app.
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-test-database-guard

use laravel::Application;
use laravel::foundation::ApplicationBuilder;

/// Create a fresh application for tests.
pub fn create() -> Application {
    configure().create()
}

/// Test application builder: the app on the guarded test database (ADR-compat-foundation-test-database-guard),
/// so tests refuse to start unless it is a local `scart_test*` database distinct from the one in `.env`.
pub fn configure() -> ApplicationBuilder {
    gp247_core::testing::guarded_application(crate::configure(), env!("CARGO_MANIFEST_DIR"))
        // WHY: tests prepare only the rows they need, so to the application their site is not installed.
        .with_env("GP247_INSTALL_GATE", "false")
}
