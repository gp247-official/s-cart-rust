//! Data the core gives a new site: the root store and its settings, the welcome text, countries, languages and roles.
// @aidlc-unit installer-deploy
// @aidlc-story US-CLI-003
// @aidlc-story US-DEP-install-default-product-name
// @aidlc-story US-DEP-install-default-logo
// @aidlc-story US-DEP-no-default-og-image
// @aidlc-adr ADR-installer-deploy-fresh-install-defaults
// @aidlc-adr ADR-installer-deploy-install-step-registry

use std::sync::Arc;

use laravel::db;
use serde_json::json;

use super::steps::{InstallContext, InstallStep, InstallStepBuilder, RefreshFuture, StepFuture, StepKind};
use crate::compat_foundation::application::cache_version::CacheStoreVersion;
use crate::compat_foundation::application::store_directory::STORES_GROUP;
use crate::compat_foundation::infrastructure::translations::seed_languages;
use crate::installer_deploy::domain::countries::countries;
use crate::installer_deploy::domain::product::LOCALES;
use crate::kernel::StoreId;
use crate::rbac::application::seed::seed_rbac_if_new;

/// Code of the root store, as in S-Cart PHP.
pub const ROOT_STORE_CODE: &str = "gp247_shop";
/// Language of a new root store.
const ROOT_LANGUAGE: &str = "en";
/// Base currency of a new root store.
const ROOT_CURRENCY: &str = "USD";

/// Declares the core's steps, in the order they run.
pub fn declare(steps: &mut InstallStepBuilder) {
    steps
        .add(Arc::new(RootStore))
        .add(Arc::new(StoreSettings))
        .add(Arc::new(ProductTexts))
        .add(Arc::new(Countries))
        .add(Arc::new(Languages))
        .add(Arc::new(Roles));
}

/// The root store and its name per language. Contact details, share image and template stay empty: the footer prints
/// them publicly, so made-up values would end up on a real shop.
struct RootStore;

impl InstallStep for RootStore {
    fn name(&self) -> &'static str {
        "core.root_store"
    }

    fn kind(&self) -> StepKind {
        StepKind::Initial
    }

    fn run<'a>(&'a self, context: &'a InstallContext) -> StepFuture<'a> {
        Box::pin(async move {
            let (id, code) = (StoreId::ROOT, ROOT_STORE_CODE);
            let (logo, icon, domain) = (&context.logo, &context.icon, &context.domain);
            let (language, currency) = (ROOT_LANGUAGE, ROOT_CURRENCY);
            let mut added = db::query!(
                "INSERT INTO gp247_admin_store (id, code, domain, logo, icon, language, currency, created_at, updated_at)
                 VALUES ({id}, {code}, {domain}, {logo}, {icon}, {language}, {currency},
                         CURRENT_TIMESTAMP(0), CURRENT_TIMESTAMP(0))
                 ON CONFLICT (id) DO NOTHING"
            )
            .update()
            .await?;
            let name = context.product.store_name();
            for lang in LOCALES {
                added += db::query!(
                    "INSERT INTO gp247_admin_store_description (store_id, lang, name, description, keyword)
                     VALUES ({id}, {lang}, {name}, '', '') ON CONFLICT (store_id, lang) DO NOTHING"
                )
                .update()
                .await?;
            }
            Ok(added)
        })
    }

    fn refresh(&self) -> RefreshFuture<'_> {
        Box::pin(async {
            CacheStoreVersion.bump(STORES_GROUP).await?;
            Ok(())
        })
    }
}

/// Settings of the root store. `email_action_mode` is written although it is off, because the shop settings screen reads
/// a missing row as on.
struct StoreSettings;

impl InstallStep for StoreSettings {
    fn name(&self) -> &'static str {
        "core.store_settings"
    }

    fn kind(&self) -> StepKind {
        StepKind::Initial
    }

    fn run<'a>(&'a self, context: &'a InstallContext) -> StepFuture<'a> {
        Box::pin(async move {
            let product = &context.product;
            let rows = [
                (
                    "admin_config",
                    "ADMIN_NAME",
                    product.admin_name().to_string(),
                    "admin.env.ADMIN_NAME",
                ),
                (
                    "admin_config",
                    "ADMIN_TITLE",
                    product.admin_title(),
                    "admin.env.ADMIN_TITLE",
                ),
                (
                    "email_action",
                    "email_action_mode",
                    "0".to_string(),
                    "email.email_action.email_action_mode",
                ),
            ];
            let store = StoreId::ROOT;
            let mut added = 0;
            for (code, key, value, detail) in rows {
                added += db::query!(
                    r#"INSERT INTO gp247_admin_config ("group", code, key, value, store_id, sort, detail, created_at, updated_at)
                       VALUES ('', {code}, {key}, {value}, {store}, 0, {detail}, now(), now())
                       ON CONFLICT (key, store_id) DO NOTHING"#
                )
                .update()
                .await?;
            }
            Ok(added)
        })
    }
}

/// The welcome text in the product's name. Runs before the labels, whose own welcome text then finds the row taken.
struct ProductTexts;

impl InstallStep for ProductTexts {
    fn name(&self) -> &'static str {
        "core.product_texts"
    }

    fn kind(&self) -> StepKind {
        StepKind::Initial
    }

    fn run<'a>(&'a self, context: &'a InstallContext) -> StepFuture<'a> {
        Box::pin(async move {
            let mut added = 0;
            for (locale, text) in context.product.welcome() {
                added += db::query!(
                    "INSERT INTO gp247_languages (code, text, position, location)
                     VALUES ('front.welcome_message', {text}, 'front', {locale})
                     ON CONFLICT (code, location) DO NOTHING"
                )
                .update()
                .await?;
            }
            Ok(added)
        })
    }
}

/// The ISO 3166-1 countries address forms offer.
struct Countries;

impl InstallStep for Countries {
    fn name(&self) -> &'static str {
        "core.countries"
    }

    fn kind(&self) -> StepKind {
        StepKind::Initial
    }

    fn run<'a>(&'a self, _: &'a InstallContext) -> StepFuture<'a> {
        Box::pin(async {
            let rows: Vec<_> = countries()?
                .into_iter()
                .map(|(code, name)| json!({ "code": code, "name": name }))
                .collect();
            let payload = serde_json::to_string(&rows)?;
            db::query!(
                "INSERT INTO gp247_admin_country (code, name)
                 SELECT code, name FROM jsonb_to_recordset(CAST({payload} AS jsonb)) AS x(code varchar, name varchar)
                 ORDER BY name
                 ON CONFLICT (code) DO NOTHING"
            )
            .update()
            .await
        })
    }
}

/// Languages (only into an empty table) and the labels of the core.
struct Languages;

impl InstallStep for Languages {
    fn name(&self) -> &'static str {
        "core.languages"
    }

    fn kind(&self) -> StepKind {
        StepKind::Converge
    }

    fn run<'a>(&'a self, _: &'a InstallContext) -> StepFuture<'a> {
        Box::pin(async {
            let seeded = seed_languages().await?;
            Ok(seeded.languages + seeded.translations)
        })
    }
}

/// Default roles and their permissions. Not repeated at updates: a role the owner deleted must not come back.
struct Roles;

impl InstallStep for Roles {
    fn name(&self) -> &'static str {
        "core.rbac"
    }

    fn kind(&self) -> StepKind {
        StepKind::Initial
    }

    fn run<'a>(&'a self, context: &'a InstallContext) -> StepFuture<'a> {
        Box::pin(async {
            let seeded = seed_rbac_if_new(&context.admin_prefix).await?;
            Ok(seeded.map_or(0, |report| report.roles + report.permissions))
        })
    }
}
