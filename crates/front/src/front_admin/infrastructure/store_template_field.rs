//! The template choice of the core's "Website information" screen (ADR-admin-shell-website-info-screen, decision 7):
//! the installed templates, under the same rule as the theme screen.
// @aidlc-unit front-admin
// @aidlc-story US-UI-009
// @aidlc-story US-FADM-005
// @aidlc-adr ADR-admin-shell-website-info-screen
// @aidlc-adr ADR-front-admin-store-template-selection

use gp247_core::admin_shell::application::store_info_fields::{
    StoreChoice, StoreField, StoreFieldFuture, StoreInfoField,
};
use gp247_core::kernel::StoreId;

use crate::front_admin::application::themes;

/// Template of a store.
///
/// AI-DLC: unit front-admin · story US-UI-009
pub struct StoreTemplate;

impl StoreInfoField for StoreTemplate {
    fn field(&self) -> StoreField {
        StoreField::Template
    }

    fn choices<'a>(&'a self, _store: &'a StoreId) -> StoreFieldFuture<'a, Vec<StoreChoice>> {
        Box::pin(async {
            Ok(themes::installed()
                .await?
                .into_iter()
                .map(|(value, label)| StoreChoice { value, label })
                .collect())
        })
    }

    fn accepts<'a>(&'a self, _store: &'a StoreId, value: &'a str) -> StoreFieldFuture<'a, bool> {
        Box::pin(themes::may_use(value))
    }
}
