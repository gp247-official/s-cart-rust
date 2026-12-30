//! Writes the store's `seo.*` settings (`gp247_admin_config`) and tells every process to read them again.
// @aidlc-unit seo
// @aidlc-story US-SEO-title-template
// @aidlc-story US-SEO-site-verification
// @aidlc-adr ADR-seo-admin-panel-integration

use gp247_core::compat_foundation::infrastructure::runtime_config::CoreConfigRepository;
use gp247_core::kernel::StoreId;
use laravel::db::{self, values};

/// Configuration group of the SEO settings.
const GROUP: &str = "seo";

/// Saves `pairs` (`key`, `value`) of `store` under configuration code `code` and invalidates the configuration memo.
///
/// # Errors
///
/// Database or cache failures.
///
/// AI-DLC: unit seo · story US-SEO-title-template
pub async fn save(store: &StoreId, code: &str, pairs: &[(String, String)]) -> laravel::Result<()> {
    if pairs.is_empty() {
        return Ok(());
    }
    let now = laravel::now();
    db::transaction(async |_| {
        for (key, value) in pairs {
            db::table("gp247_admin_config")
                .upsert(
                    [values! {
                        group: GROUP,
                        code: code,
                        key: key.as_str(),
                        value: value.as_str(),
                        security: 0,
                        store_id: store.as_str(),
                        sort: 0,
                        detail: "",
                        created_at: now.clone(),
                        updated_at: now.clone(),
                    }],
                    ["key", "store_id"],
                    ["value", "updated_at"],
                )
                .await?;
        }
        Ok(())
    })
    .await?;
    laravel::resolve::<CoreConfigRepository>()
        .await?
        .invalidate(store)
        .await?;
    Ok(())
}
