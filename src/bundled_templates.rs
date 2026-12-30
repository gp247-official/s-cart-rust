//! Templates shipped with S-Cart (GP247Front): compiled into the binary from `templates/<Key>/` and declared to the
//! storefront engine, which checks them at start and serves them like installed versions
//! (ADR-frontend-template-dev-bundled-default-template).
// @aidlc-unit frontend-template-dev
// @aidlc-story US-TPL-009
// @aidlc-story US-TPL-template-vendor-resident

use gp247_front::frontend_template_dev::application::bundled_template::{BundledTemplate, declare_bundled_template};
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

mod files {
    include!(concat!(env!("OUT_DIR"), "/bundled_templates.rs"));
}

/// The GP247Front template shipped with S-Cart.
///
/// AI-DLC: unit frontend-template-dev · story US-TPL-009
pub fn gp247front() -> BundledTemplate {
    BundledTemplate {
        files: files::GP247FRONT,
        // WHY debug builds only: a release binary must not carry the build machine's paths.
        source_dir: cfg!(debug_assertions).then_some(files::GP247FRONT_DIR),
    }
}

/// Declares the templates shipped with the application.
///
/// AI-DLC: unit frontend-template-dev · story US-TPL-template-vendor-resident
pub struct BundledTemplatesProvider;

impl ServiceProvider for BundledTemplatesProvider {
    fn config(&self, config: &mut Config, _env: &Env) {
        declare_bundled_template(config, gp247front());
    }

    fn register(&self, _app: &mut Registrar) {}
}
