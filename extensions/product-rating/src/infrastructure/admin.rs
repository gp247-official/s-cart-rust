//! Admin screens of the reviews: the moderation list (approve, reject with a listed reason, answer publicly, delete
//! for good — the last for system administrators only) and the settings of the administrator's store.
// @aidlc-unit plugin-manager
// @aidlc-story US-product-rating-moderate-review
// @aidlc-story US-product-rating-moderation-accountability
// @aidlc-story US-product-rating-shop-reply
// @aidlc-story US-product-rating-delete-admin-only
// @aidlc-story US-product-rating-admin-config
// @aidlc-story US-product-rating-store-scope
// @aidlc-adr ADR-plugin-manager-bundled-product-rating

use std::collections::BTreeMap;

use gp247_core::admin_shell::application::config_form::{save, view};
use gp247_core::admin_shell::application::registry::admin_slots;
use gp247_core::admin_shell::application::store_scoped::AdminStore;
use gp247_core::admin_shell::application::translator::{Translator, translator};
use gp247_core::admin_shell::domain::config_form::{
    ConfigField, ConfigFormSpec, ConfigSection, FieldKind, SelectOption,
};
use gp247_core::admin_shell::domain::list_query::ListParams;
use gp247_core::admin_shell::domain::registry::MenuItem;
use gp247_core::admin_shell::domain::route_rule::RouteRule;
use gp247_core::admin_shell::infrastructure::handlers::auth::STATUS_FLASH;
use gp247_core::admin_shell::infrastructure::handlers::config::rule_message;
use gp247_core::admin_shell::infrastructure::models::AdminUser;
use gp247_core::compat_foundation::infrastructure::provider::CoreConfig;
use gp247_core::plugin_manager::infrastructure::middleware::{ExtensionRoute, extension_enabled};
use gp247_core::rbac::infrastructure::handlers::common::{StateView, columns, search_texts};
use laravel::auth::Authenticated;
use laravel::config::Config;
use laravel::container::Registrar;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::InvalidInput;

use crate::CONFIG_KEY;
use crate::application::queries::{LIST, admin_list};
use crate::application::service::{self, ReviewError};
use crate::application::settings::{AUTO_APPROVE, RATING_MAX, REQUIRE_PURCHASED};
use crate::domain::review::{NOTE_MAX, REPLY_MAX, RejectReason, TextError};

/// Admin path of the moderation list.
pub const REVIEWS_PATH: &str = "product-rating/review";
/// Admin path of approving.
pub const APPROVE_PATH: &str = "product-rating/review/approve";
/// Admin path of rejecting.
pub const REJECT_PATH: &str = "product-rating/review/reject";
/// Admin path of answering.
pub const REPLY_PATH: &str = "product-rating/review/reply";
/// Admin path of deleting (system administrators only).
pub const DELETE_PATH: &str = "product-rating/review/delete";
/// Admin path of the settings.
pub const CONFIG_PATH: &str = "product-rating/config";

/// Menu entries (shown only where the plugin runs).
///
/// AI-DLC: unit plugin-manager · story US-product-rating-moderate-review
pub fn menu_items() -> [MenuItem; 2] {
    [
        MenuItem::link(
            "shop_catalog.product_rating",
            "admin.product_rating.title",
            REVIEWS_PATH,
        )
        .parent("shop_catalog")
        .icon("star")
        .order(80),
        MenuItem::link(
            "shop_setting.product_rating",
            "admin.product_rating.settings",
            CONFIG_PATH,
        )
        .parent("shop_setting")
        .icon("star")
        .order(49),
    ]
}

/// Declares the admin paths; deleting is for system administrators only.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-delete-admin-only
pub fn declare_admin(config: &mut Config) {
    if config.section::<CoreConfig>().routes_enabled {
        admin_slots(config)
            .routes([REVIEWS_PATH, APPROVE_PATH, REJECT_PATH, REPLY_PATH, CONFIG_PATH])
            .route(RouteRule::new(DELETE_PATH).administrator_only());
    }
}

/// Mounts the screens behind the admin fence, only while the plugin runs.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-moderate-review
pub fn mount_admin(app: &mut Registrar) {
    let enabled = app.config().section::<CoreConfig>().routes_enabled;
    gp247_core::admin_shell::infrastructure::routes::mount_admin(
        app,
        enabled,
        |_| {},
        |route| {
            route
                .middleware(extension_enabled(ExtensionRoute::plugin(CONFIG_KEY)))
                .group(|route| {
                    route.get(&format!("/{REVIEWS_PATH}"), index);
                    route.post(&format!("/{APPROVE_PATH}"), approve);
                    route.post(&format!("/{REJECT_PATH}"), reject);
                    route.post(&format!("/{REPLY_PATH}"), reply);
                    route.post(&format!("/{DELETE_PATH}"), destroy);
                    route.get(&format!("/{CONFIG_PATH}"), show_config);
                    route.post(&format!("/{CONFIG_PATH}"), update_config);
                });
        },
    );
}

/// Stores the administrator sees (`None`: all).
fn stores(scope: &AdminStore) -> Option<Vec<String>> {
    scope.record_filter().map(|store| vec![store.as_str().to_string()])
}

/// State of the moderation list.
#[laravel::query]
pub struct ReviewListQuery {
    q: Option<String>,
    sort: Option<String>,
    dir: Option<String>,
    page: Option<u64>,
    per_page: Option<u64>,
    /// `pending`, `approved`, `rejected` or empty for all.
    status: Option<String>,
}

/// The status filter of `query` (`None`: all).
fn status_filter(query: &ReviewListQuery) -> Option<i16> {
    match query.status.as_deref().map(str::trim) {
        Some("pending") => Some(0),
        Some("approved") => Some(1),
        Some("rejected") => Some(2),
        _ => None,
    }
}

/// The moderation list (pending first by default filter of the screen).
///
/// # Errors
///
/// Database or translation failures.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-moderate-review
pub async fn index(Query(params): Query<ReviewListQuery>, scope: AdminStore) -> laravel::Result<Page> {
    let query = LIST.resolve(&ListParams {
        q: params.q.as_deref(),
        sort: params.sort.as_deref(),
        dir: params.dir.as_deref(),
        page: params.page,
        per_page: params.per_page,
    });
    let labels = translator().await?;
    let rows = admin_list(&query, stores(&scope).as_deref(), status_filter(&params))
        .await?
        .with_query_string();
    let (search_hint, no_result) = search_texts(&LIST, &query, &labels);
    let reasons: Vec<serde_json::Value> = RejectReason::ALL
        .iter()
        .map(|reason| {
            serde_json::json!({
                "value": reason.code(),
                "label": labels.get(&format!("admin.product_rating.reason_{}", reason.code()), &[]),
            })
        })
        .collect();
    Ok(inertia::render(
        "product-rating::Reviews",
        props! {
            "rows" => rows,
            "list" => StateView::from(&query),
            "status" => params.status.clone().unwrap_or_default(),
            "columns" => columns(&LIST, &labels),
            "searchHint" => search_hint,
            "noResult" => no_result,
            "reasons" => reasons,
            "limits" => props! { "reply" => REPLY_MAX, "note" => NOTE_MAX },
        },
    ))
}

/// A moderation action on one review.
#[laravel::input]
#[validate(authenticated)]
pub struct ReviewAction {
    #[validate(min_value(1))]
    id: i32,
    #[serde(default)]
    #[validate(max_length(64))]
    reason: Option<String>,
    #[serde(default)]
    #[validate(max_length(4000))]
    text: Option<String>,
}

/// Turns a refusal into field errors (`404` for a review out of reach).
fn refused(error: &ReviewError, labels: &Translator) -> laravel::Error {
    let mut errors = InvalidInput::new();
    match error {
        ReviewError::NotFound => return laravel::abort(404),
        ReviewError::ReasonRequired => errors.add("reason", labels.get("admin.product_rating.reason_required", &[])),
        ReviewError::Text {
            field,
            problem: TextError::TooLong(max),
        } => errors.add(
            "text",
            labels.get(
                &format!("admin.product_rating.{field}_too_long"),
                &[("max", &max.to_string())],
            ),
        ),
        ReviewError::Text { .. } => errors.add("text", labels.get("admin.product_rating.reply_required", &[])),
        other => errors.add("id", other.to_string()),
    };
    errors.into()
}

/// Approves a review.
///
/// # Errors
///
/// `404` outside the administrator's stores; database failures.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-moderate-review
pub async fn approve(
    Authenticated(user): Authenticated<AdminUser>,
    scope: AdminStore,
    Valid(action): Valid<ReviewAction>,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    if let Err(error) = service::approve(action.id, &user.id, stores(&scope).as_deref()).await? {
        return Err(refused(&error, &labels));
    }
    inertia::flash(STATUS_FLASH, labels.get("admin.product_rating.approved", &[]))?;
    Ok(Redirect::back())
}

/// Rejects a review with a reason from the list and an optional note.
///
/// # Errors
///
/// A field error without a listed reason; `404` outside the administrator's stores; database failures.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-moderation-accountability
pub async fn reject(
    Authenticated(user): Authenticated<AdminUser>,
    scope: AdminStore,
    Valid(action): Valid<ReviewAction>,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let outcome = service::reject(
        action.id,
        &user.id,
        action.reason.as_deref().unwrap_or_default(),
        action.text.as_deref().unwrap_or_default(),
        stores(&scope).as_deref(),
    )
    .await?;
    if let Err(error) = outcome {
        return Err(refused(&error, &labels));
    }
    inertia::flash(STATUS_FLASH, labels.get("admin.product_rating.rejected", &[]))?;
    Ok(Redirect::back())
}

/// Answers a review publicly.
///
/// # Errors
///
/// A field error for an empty or too long answer; `404` outside the administrator's stores; database failures.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-shop-reply
pub async fn reply(
    Authenticated(user): Authenticated<AdminUser>,
    scope: AdminStore,
    Valid(action): Valid<ReviewAction>,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let outcome = service::reply(
        action.id,
        &user.id,
        action.text.as_deref().unwrap_or_default(),
        stores(&scope).as_deref(),
    )
    .await?;
    if let Err(error) = outcome {
        return Err(refused(&error, &labels));
    }
    inertia::flash(STATUS_FLASH, labels.get("admin.product_rating.replied", &[]))?;
    Ok(Redirect::back())
}

/// Reviews to delete.
#[laravel::input]
#[validate(authenticated)]
pub struct ReviewDeletion {
    #[validate(min_items(1), max_items(200))]
    ids: Vec<i32>,
}

/// Deletes the selected reviews for good (system administrators only, by the route rule).
///
/// # Errors
///
/// Database or translation failures.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-delete-admin-only
pub async fn destroy(
    Authenticated(user): Authenticated<AdminUser>,
    scope: AdminStore,
    Valid(form): Valid<ReviewDeletion>,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let deleted = service::delete(&form.ids, &user.id, stores(&scope).as_deref()).await?;
    inertia::flash(
        STATUS_FLASH,
        labels.get("admin.config.deleted_rows", &[("count", &deleted.to_string())]),
    )?;
    Ok(Redirect::back())
}

/// The settings form: a shared value each store may override (photos come after 1.0, their keys are kept hidden).
///
/// AI-DLC: unit plugin-manager · story US-product-rating-admin-config
pub fn form_spec() -> ConfigFormSpec {
    ConfigFormSpec::new(CONFIG_KEY, "admin.product_rating.settings", "ProductRating_config")
        .group(CONFIG_KEY)
        .section(
            ConfigSection::new("reviews", "admin.product_rating.section_reviews")
                .field(
                    ConfigField::new(
                        REQUIRE_PURCHASED,
                        "admin.product_rating.require_purchased",
                        FieldKind::Bool,
                    )
                    .hint("admin.product_rating.require_purchased_hint")
                    .default_value("1")
                    .layered(),
                )
                .field(
                    ConfigField::new(AUTO_APPROVE, "admin.product_rating.auto_approve", FieldKind::Bool)
                        .default_value("0")
                        .layered(),
                )
                .field(
                    ConfigField::new(
                        RATING_MAX,
                        "admin.product_rating.rating_max",
                        FieldKind::Select(vec![SelectOption::new("5", "5"), SelectOption::new("10", "10")]),
                    )
                    .default_value("5")
                    .layered(),
                ),
        )
}

/// Submitted values of the settings form.
#[laravel::input]
#[validate(authenticated)]
pub struct SettingsSubmit {
    // WHY: a cleared field arrives blank, which the framework reads as null; `Option` lets it through as "empty".
    #[serde(default)]
    #[validate(max_items(10), each(max_length(20)))]
    values: BTreeMap<String, Option<String>>,
}

/// The settings of the administrator's store.
///
/// # Errors
///
/// Configuration or translation failures.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-admin-config
pub async fn show_config(store: AdminStore) -> laravel::Result<Page> {
    let labels = translator().await?;
    let form = view(&form_spec(), &store).await?;
    let no_tabs: [(); 0] = [];
    Ok(inertia::render(
        "core::config/Form",
        props! {
            "form" => form,
            "tabs" => no_tabs,
            "active" => CONFIG_KEY,
            "secretLabels" => props! {},
            "globalHint" => labels.get("admin.config.global_hint", &[]),
        },
    ))
}

/// Saves the settings of the administrator's store.
///
/// # Errors
///
/// Field errors on `values.<key>`; database failures.
///
/// AI-DLC: unit plugin-manager · story US-product-rating-admin-config
pub async fn update_config(store: AdminStore, Valid(submit): Valid<SettingsSubmit>) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let values: BTreeMap<String, String> = submit
        .values
        .into_iter()
        .map(|(k, v)| (k, v.unwrap_or_default()))
        .collect();
    if let Err(problems) = save(&form_spec(), &store, &values, &[]).await? {
        let mut errors = InvalidInput::new();
        for problem in problems {
            errors.add(format!("values.{}", problem.key), rule_message(problem.rule, &labels));
        }
        return Err(errors.into());
    }
    inertia::flash(STATUS_FLASH, labels.get("admin.setting_saved", &[]))?;
    Ok(Redirect::back())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_settings_form_is_well_made() {
        assert!(form_spec().problems().is_empty(), "{:?}", form_spec().problems());
    }
}
