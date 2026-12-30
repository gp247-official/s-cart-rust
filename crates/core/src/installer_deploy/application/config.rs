//! Settings read once, when a site is installed, and the switch of the not-installed notice.
// @aidlc-unit installer-deploy
// @aidlc-story US-DEP-install-default-product-name
// @aidlc-story US-DEP-install-default-logo
// @aidlc-adr ADR-installer-deploy-fresh-install-defaults

use laravel::config::Section;

use super::steps::InstallContext;
use crate::compat_foundation::domain::store_host::normalize_host;
use crate::compat_foundation::infrastructure::provider::CoreConfig;
use crate::compat_foundation::infrastructure::routes::normalize_prefix;
use crate::installer_deploy::domain::product::{Product, image_path};

/// `GP247_INSTALL_*` settings. An application declares its product by filling the empty ones in `with_config`; the core
/// names none. All but the notice only matter while installing; changing them later changes nothing.
///
/// AI-DLC: unit installer-deploy · story US-DEP-install-default-product-name
#[derive(Debug, Clone, Section)]
pub struct InstallConfig {
    /// Product name for the store name, the admin title and the welcome text.
    #[env("GP247_INSTALL_PRODUCT_NAME", default = "")]
    pub product_name: String,
    /// Product address for the first menu link; no link without it.
    #[env("GP247_INSTALL_PRODUCT_URL", default = "")]
    pub product_url: String,
    /// Store logo, a file under `public/`.
    #[env("GP247_INSTALL_LOGO", default = "")]
    pub logo: String,
    /// Store icon, a file under `public/`.
    #[env("GP247_INSTALL_ICON", default = "")]
    pub icon: String,
    /// Whether a site that is not installed answers every page with the notice.
    #[env("GP247_INSTALL_GATE", default = true)]
    pub gate: bool,
}

impl InstallConfig {
    /// What the install steps need, from this configuration and the application's.
    pub fn context(&self) -> InstallContext {
        let config = laravel::config();
        let existing = |declared: &str| {
            image_path(declared).filter(|path| config.app.public_path(path.trim_start_matches('/')).is_file())
        };
        InstallContext {
            product: Product::declared(&self.product_name, &self.product_url),
            domain: normalize_host(&config.app.url),
            logo: existing(&self.logo),
            icon: existing(&self.icon),
            admin_prefix: normalize_prefix(&config.section::<CoreConfig>().admin_prefix)
                .trim_matches('/')
                .to_string(),
            sample_content: false,
        }
    }
}
