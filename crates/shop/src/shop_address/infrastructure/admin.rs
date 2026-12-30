//! The "Address lists" screen (`shop::address/Mapping`, S-Cart PHP `AddressMappingForm`): per country with an
//! address provider, which shop field each list of the provider fills, whether unmatched values are refused, what
//! customers will see and what is still missing — for GLOBAL or one store.
// @aidlc-unit shop-address
// @aidlc-story US-shop-address-field-mapping
// @aidlc-story US-shop-address-readiness-check
// @aidlc-story US-shop-address-bundled-vn-provider
// @aidlc-adr ADR-shop-address-capability-provider-contract

use std::collections::BTreeMap;

use gp247_core::admin_shell::application::store_scoped::AdminStore;
use gp247_core::admin_shell::application::translator::translator;
use gp247_core::admin_shell::infrastructure::handlers::auth::STATUS_FLASH;
use gp247_core::compat_foundation::infrastructure::translations::current_locale;
use gp247_core::kernel::store_id::StoreId;
use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde::Serialize;

use super::block::{block_texts, endpoint_base, shop_countries};
use crate::shop_address::application::context::AddressContext;
use crate::shop_address::application::mapping_store::{self, MappingTarget, SaveRefusal};
use crate::shop_address::application::service::{CountryProvider, field_set, provider_for};
use crate::shop_address::application::settings::readiness;
use crate::shop_address::contract::ComponentKind;
use crate::shop_address::domain::field::{Context, MAPPABLE_FIELDS};
use crate::shop_address::domain::mapping::MappingRow;
use crate::shop_address::domain::readiness::{Check, Fix};
use crate::shop_address::domain::switches::{seeded_default, show_key, truthy};
use crate::shop_admin::infrastructure::handlers::common::store_choices;

/// Target value of the GLOBAL row in forms and URLs.
const GLOBAL: &str = "global";

/// Query of the screen.
///
/// AI-DLC: unit shop-address · story US-shop-address-field-mapping
#[laravel::query]
pub struct MappingQuery {
    country: Option<String>,
    target: Option<String>,
}

/// Posted mapping.
///
/// AI-DLC: unit shop-address · story US-shop-address-field-mapping
#[laravel::input]
#[validate(authenticated)]
pub struct MappingForm {
    #[validate(required, min_length(2), max_length(2))]
    country: String,
    #[serde(default)]
    #[validate(max_length(40))]
    target: Option<String>,
    #[serde(default)]
    strict: Option<bool>,
    /// Component key => shop field (empty = not used).
    #[serde(default)]
    targets: BTreeMap<String, String>,
    /// Component key => editable after the lookup filled it.
    #[serde(default)]
    editable: BTreeMap<String, bool>,
}

/// Posted reset.
///
/// AI-DLC: unit shop-address · story US-shop-address-field-mapping
#[laravel::input]
#[validate(authenticated)]
pub struct ResetForm {
    #[validate(required, min_length(2), max_length(2))]
    country: String,
    #[serde(default)]
    #[validate(max_length(40))]
    target: Option<String>,
}

#[derive(Serialize)]
struct CountryChoice {
    code: String,
    name: String,
}

#[derive(Serialize)]
struct ComponentView {
    key: String,
    label: String,
    kind: ComponentKind,
    parent: Option<String>,
    parent_label: Option<String>,
}

#[derive(Serialize)]
struct FieldView {
    name: String,
    label: String,
    shown: bool,
}

#[derive(Serialize)]
struct CheckView {
    key: &'static str,
    state: crate::shop_address::domain::readiness::CheckState,
    message: String,
    fix: Option<String>,
    /// Where the fix is made (the Customer tab of the shop settings).
    fix_url: Option<String>,
}

/// Where the screen reads and writes: a store administrator works on their store; the root administrator on
/// GLOBAL, or on a store of a multi-store site (`target=<store id>`).
async fn target_of(scope: &AdminStore, raw: Option<&str>) -> laravel::Result<MappingTarget> {
    if !scope.is_root() {
        return Ok(MappingTarget::Store(scope.store().clone()));
    }
    let wanted = raw.map(str::trim).filter(|t| !t.is_empty() && *t != GLOBAL);
    let Some(store) = wanted.and_then(|t| StoreId::parse(t).ok()) else {
        return Ok(MappingTarget::Global);
    };
    if !scope.picker_visible() {
        return Ok(MappingTarget::Global);
    }
    let id = store.as_str();
    let exists = !db::query!("SELECT id FROM gp247_admin_store WHERE id = {id}")
        .select_as::<StoreRow>()
        .await?
        .is_empty();
    Ok(if exists {
        MappingTarget::Store(store)
    } else {
        MappingTarget::Global
    })
}

#[derive(db::FromRow)]
struct StoreRow {
    #[allow(dead_code)]
    id: String,
}

/// Wire value of a target.
fn target_value(target: &MappingTarget) -> String {
    match target {
        MappingTarget::Global => GLOBAL.to_string(),
        MappingTarget::Store(store) => store.as_str().to_string(),
    }
}

/// Countries with an address provider running for the target, with their names.
async fn served_countries(context: &AddressContext) -> laravel::Result<Vec<CountryChoice>> {
    #[derive(db::FromRow)]
    struct Row {
        code: String,
        name: String,
    }
    let served = context.served();
    let rows: Vec<Row> = db::query!("SELECT code, name FROM gp247_admin_country ORDER BY code")
        .select_as()
        .await?;
    let mut choices: Vec<CountryChoice> = served
        .iter()
        .map(|code| CountryChoice {
            code: code.clone(),
            name: rows
                .iter()
                .find(|r| &r.code == code)
                .map_or_else(|| code.clone(), |r| r.name.clone()),
        })
        .collect();
    choices.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(choices)
}

/// Components of the provider with translated labels.
fn component_views(context: &AddressContext, served: &CountryProvider) -> Vec<ComponentView> {
    let label = |key: &str| {
        served
            .schema
            .component(key)
            .and_then(|c| context.text(&c.label_key))
            .unwrap_or_else(|| key.to_string())
    };
    served
        .schema
        .components
        .iter()
        .map(|c| ComponentView {
            key: c.key.clone(),
            label: label(&c.key),
            kind: c.kind,
            parent: c.parent.clone(),
            parent_label: c.parent.as_deref().map(label),
        })
        .collect()
}

/// The shop fields a component may fill, with whether customers see them.
fn field_views(context: &AddressContext) -> Vec<FieldView> {
    MAPPABLE_FIELDS
        .into_iter()
        .map(|name| {
            let key = show_key(name);
            FieldView {
                name: name.to_string(),
                label: context.trans(&format!("customer.{name}"), &[]),
                shown: truthy(&context.config(&key).unwrap_or_else(|| seeded_default(&key).to_string())),
            }
        })
        .collect()
}

/// Readiness checks with rendered messages.
fn check_views(context: &AddressContext, country: &str, checks: Vec<Check>) -> Vec<CheckView> {
    checks
        .into_iter()
        .map(|check| {
            let fields = check
                .fields
                .iter()
                .map(|f| context.trans(&format!("customer.{f}"), &[]))
                .collect::<Vec<_>>()
                .join(", ");
            let views = check.fields.join(", ");
            let message = context.trans(
                check.message_key,
                &[("fields", &fields), ("country", country), ("views", &views)],
            );
            let fix = check
                .fix
                .map(|Fix::CustomerFields| context.trans("admin.address_mapping.fix_customer_tab", &[]));
            let fix_url = check.fix.map(|Fix::CustomerFields| {
                format!(
                    "{}?tab=customer",
                    gp247_core::plugin_manager::infrastructure::handlers::admin_url(
                        crate::shop_admin::application::shop_config::SHOP_CONFIG_PATH
                    )
                )
            });
            CheckView {
                key: check.key,
                state: check.state,
                message,
                fix,
                fix_url,
            }
        })
        .collect()
}

/// `GET address_mapping` — the screen.
///
/// # Errors
///
/// Database or container failures.
///
/// AI-DLC: unit shop-address · story US-shop-address-field-mapping
pub async fn index(Query(query): Query<MappingQuery>, scope: AdminStore) -> laravel::Result<Page> {
    let target = target_of(&scope, query.target.as_deref()).await?;
    let context = AddressContext::load(&target.store(), current_locale()).await?;
    let countries = served_countries(&context).await?;
    let wanted = query.country.as_deref().map(|c| c.trim().to_uppercase());
    let country = wanted
        .filter(|c| countries.iter().any(|choice| &choice.code == c))
        .or_else(|| countries.first().map(|c| c.code.clone()));
    let served = match &country {
        Some(code) => provider_for(&context, code).await,
        None => None,
    };
    let (provider, components, mapping, preview, checks) = match (&country, &served) {
        (Some(code), Some(p)) => {
            let targets: BTreeMap<&str, &str> = p
                .mapping
                .fields
                .iter()
                .map(|(field, row)| (row.component.as_str(), field.as_str()))
                .collect();
            let editable: BTreeMap<&str, bool> = p
                .mapping
                .fields
                .values()
                .map(|row| (row.component.as_str(), row.editable))
                .collect();
            let preview = field_set(&context, Some(code), Context::Checkout).await?;
            (
                Some(serde_json::json!({ "id": p.entry.id, "dataVersion": p.schema.data_version })),
                component_views(&context, p),
                Some(serde_json::json!({
                    "strict": p.mapping.strict,
                    "stored": p.mapping.stored,
                    "targets": targets,
                    "editable": editable,
                })),
                Some(serde_json::to_value(preview.public())?),
                check_views(&context, code, readiness(&context, code).await),
            )
        }
        _ => (None, Vec::new(), None, None, Vec::new()),
    };
    Ok(inertia::render(
        "shop::address/Mapping",
        props! {
            "countries" => countries,
            "country" => country,
            "target" => target_value(&target),
            "stores" => store_choices(&scope).await?,
            "provider" => provider,
            "components" => components,
            "fields" => field_views(&context),
            "mapping" => mapping,
            "preview" => preview,
            "readiness" => checks,
            "urls" => serde_json::json!({
                "screen": route!(index)?,
                "save": route!(save)?,
                "reset": route!(reset)?,
                "endpoint": endpoint_base(),
                "locale": context.locale().as_str(),
            }),
            "blockTexts" => block_texts(&context),
            "shopCountries" => shop_countries().await?,
        },
    ))
}

/// URL of the screen for `country` and `target`.
fn screen_url(country: &str, target: &MappingTarget) -> laravel::Result<String> {
    Ok(format!(
        "{}?country={}&target={}",
        route!(index)?,
        country,
        target_value(target)
    ))
}

/// `POST address_mapping` — saves the mapping of a country.
///
/// # Errors
///
/// Validation errors per component, `403` for a target the administrator may not write, `404` for a country
/// without provider, database failures.
///
/// AI-DLC: unit shop-address · story US-shop-address-field-mapping
pub async fn save(scope: AdminStore, Valid(form): Valid<MappingForm>) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let target = target_of(&scope, form.target.as_deref()).await?;
    let country = form.country.trim().to_uppercase();
    let context = AddressContext::load(&target.store(), current_locale()).await?;
    let Some(served) = provider_for(&context, &country).await else {
        return Err(laravel::abort(404));
    };
    let mut rows: BTreeMap<String, MappingRow> = BTreeMap::new();
    let mut errors = InvalidInput::new();
    for (component, field) in form.targets.iter().filter(|(_, f)| !f.is_empty()) {
        if served.schema.component(component).is_none() || !MAPPABLE_FIELDS.contains(&field.as_str()) {
            errors.add(
                format!("targets.{component}"),
                labels.get("admin.address_mapping.unknown_field", &[]),
            );
            continue;
        }
        if rows.contains_key(field) {
            errors.add(
                format!("targets.{component}"),
                labels.get("admin.address_mapping.field_used_twice", &[]),
            );
            continue;
        }
        let editable = form.editable.get(component).copied().unwrap_or(false);
        rows.insert(
            field.clone(),
            MappingRow {
                component: component.clone(),
                editable,
            },
        );
    }
    if !errors.is_empty() {
        return Err(errors.into());
    }
    match mapping_store::save(&scope, &target, &served, &rows, form.strict.unwrap_or(true)).await? {
        Ok(()) => {}
        Err(SaveRefusal::Forbidden) => return Err(laravel::abort(403)),
        Err(SaveRefusal::NotStored) => {
            let mut errors = InvalidInput::new();
            errors.add("mapping", labels.get("admin.address_mapping.not_saved", &[]));
            return Err(errors.into());
        }
        Err(SaveRefusal::Rows(problems)) => {
            let mut errors = InvalidInput::new();
            for (field, problem) in problems {
                let component = rows.get(&field).map_or(field.clone(), |r| r.component.clone());
                errors.add(format!("targets.{component}"), labels.get(problem.message_key(), &[]));
            }
            return Err(errors.into());
        }
    }
    inertia::flash(STATUS_FLASH, labels.get("action.update_success", &[]))?;
    Ok(Redirect::to(screen_url(&country, &target)?))
}

/// `POST address_mapping/reset` — back to the provider default (a store falls back to GLOBAL first).
///
/// # Errors
///
/// `403` for a target the administrator may not write, database or cache failures.
///
/// AI-DLC: unit shop-address · story US-shop-address-field-mapping
pub async fn reset(scope: AdminStore, Valid(form): Valid<ResetForm>) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let target = target_of(&scope, form.target.as_deref()).await?;
    if target == MappingTarget::Global && !scope.is_root() {
        return Err(laravel::abort(403));
    }
    let country = form.country.trim().to_uppercase();
    if country.len() != 2 || !country.chars().all(|c| c.is_ascii_uppercase()) {
        return Err(laravel::abort(404));
    }
    mapping_store::reset(&target, &country).await?;
    inertia::flash(STATUS_FLASH, labels.get("action.update_success", &[]))?;
    Ok(Redirect::to(screen_url(&country, &target)?))
}
