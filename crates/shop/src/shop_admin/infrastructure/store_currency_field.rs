//! The currency choice of the core's "Website information" screen (ADR-admin-shell-website-info-screen, decision 7):
//! the active currencies. The currency service refuses to switch off a store's default currency; this field closes the
//! other direction, so a store never ends up on a currency that is off.
// @aidlc-unit shop-admin
// @aidlc-story US-UI-009
// @aidlc-story US-SADM-005
// @aidlc-adr ADR-admin-shell-website-info-screen
// @aidlc-adr ADR-shop-admin-currency-base-invariant

use gp247_core::admin_shell::application::store_info_fields::{
    StoreChoice, StoreField, StoreFieldFuture, StoreInfoField,
};
use gp247_core::kernel::StoreId;
use laravel::db;

/// Default currency of a store.
///
/// AI-DLC: unit shop-admin · story US-UI-009
pub struct StoreCurrency;

impl StoreInfoField for StoreCurrency {
    fn field(&self) -> StoreField {
        StoreField::Currency
    }

    fn choices<'a>(&'a self, _store: &'a StoreId) -> StoreFieldFuture<'a, Vec<StoreChoice>> {
        Box::pin(async {
            let rows = db::query!(
                "SELECT code, COALESCE(name, code) FROM gp247_shop_currency WHERE status = 1 ORDER BY sort, code"
            )
            .select_as::<(String, String)>()
            .await?;
            Ok(rows
                .into_iter()
                .map(|(value, name)| StoreChoice {
                    label: format!("{name} ({value})"),
                    value,
                })
                .collect())
        })
    }

    fn accepts<'a>(&'a self, _store: &'a StoreId, value: &'a str) -> StoreFieldFuture<'a, bool> {
        Box::pin(async move {
            // WHY locked: the currency service locks the same row, then counts the stores using it; whoever comes
            // second sees what the first one wrote.
            let found =
                db::query!("SELECT code FROM gp247_shop_currency WHERE code = {value} AND status = 1 FOR SHARE")
                    .scalar::<String>()
                    .await?;
            Ok(found.is_some())
        })
    }
}
