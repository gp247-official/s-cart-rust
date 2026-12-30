use gp247_core::admin_shell::admin_auth;
use gp247_core::installer_deploy::application::config::InstallConfig;
use gp247_core::installer_deploy::not_installed_gate;
use laravel::foundation::ApplicationBuilder;
use laravel::{Application, inertia};

use crate::http::middleware::{HandleInertiaRequests, example_middleware};
use crate::routes;

laravel::db::migrations!(fn migrations = "database/migrations");

/// What a new site is called when its settings name no other product (`GP247_INSTALL_PRODUCT_NAME`).
const PRODUCT: &str = "S-Cart";
/// Logo and icon of S-Cart under `public/`, for a site that keeps the name and declares no image of its own.
const LOGO: &str = "/s-cart/logo.png";
const ICON: &str = "/s-cart/favicon.png";

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_providers(|providers| {
            providers
                .add(gp247_core::CoreServiceProvider)
                .add(gp247_front::FrontServiceProvider)
                .add(gp247_shop::ShopServiceProvider)
                .add(gp247_mcp::McpServiceProvider)
                .add(gp247_address_vn::AddressVnServiceProvider)
                .add(gp247_shipping_standard::ShippingStandardServiceProvider)
                .add(gp247_cash_payment::CashPaymentServiceProvider)
                .add(gp247_google_captcha::GoogleCaptchaServiceProvider)
                .add(gp247_product_rating::ProductRatingServiceProvider)
                .add(crate::bundled_templates::BundledTemplatesProvider);
        })
        .with_config(|config, _| {
            let install = config.section_mut::<InstallConfig>();
            if install.product_name.trim().is_empty() {
                install.product_name = PRODUCT.to_owned();
            }
            // WHY only then: a site named after another product must not open with the S-Cart logo.
            if install.product_name.trim() == PRODUCT {
                for (image, default) in [(&mut install.logo, LOGO), (&mut install.icon, ICON)] {
                    if image.trim().is_empty() {
                        *image = default.to_owned();
                    }
                }
            }
        })
        .with_migrations(migrations())
        .with_schema(laravel::db::schema!("database/schema"))
        .with_auth(|auth, config| {
            // WHY: the admin is the application's session user (ADR-admin-shell-admin-authentication);
            // storefront customers get their own guard with the storefront bolt.
            admin_auth(auth, config);
        })
        .with_routing(|routing, _| {
            routing
                .web(routes::web::routes)
                .api(routes::api::routes)
                .channels(routes::channels::routes)
                .health("/up");
        })
        .with_middleware(|middleware, _| {
            // WHY here and first: the application runs before every provider's middleware, and the first one of those
            // already reads the store table, which a site that is not installed does not have.
            middleware.prepend(not_installed_gate);
            middleware.web(|web| {
                web.append(inertia::middleware(HandleInertiaRequests))
                    .append(example_middleware);
            });
        })
}

pub fn create() -> Application {
    configure().create()
}
