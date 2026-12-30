//! Saving and resetting the field mapping of a country (`address_mapping_<CC>`) for GLOBAL or one store, through
//! the core configuration service so encryption, upserts and cache invalidation stay in one place.
// @aidlc-unit shop-address
// @aidlc-story US-shop-address-field-mapping
// @aidlc-adr ADR-shop-address-capability-provider-contract

use std::collections::BTreeMap;

use gp247_core::admin_shell::application::config_form;
use gp247_core::admin_shell::application::store_scoped::AdminStore;
use gp247_core::admin_shell::domain::config_form::{ConfigField, ConfigFormSpec, ConfigSection, FieldKind};
use gp247_core::compat_foundation::infrastructure::runtime_config::CoreConfigRepository;
use gp247_core::kernel::store_id::StoreId;
use laravel::db::{self, col};

use super::service::CountryProvider;
use crate::shop_address::domain::mapping::{MappingProblem, MappingRow, config_key, encode, problems};

/// `group` of the configuration rows of address mappings (S-Cart PHP `AdminConfig::setConfigValue('gp247_address', …)`).
pub const CONFIG_GROUP: &str = "gp247_address";

/// `code` of the configuration rows of address mappings.
pub const CONFIG_CODE: &str = "address_mapping";

/// Longest stored mapping value.
const VALUE_MAX: usize = 4000;

/// Where a mapping is saved.
///
/// AI-DLC: unit shop-address · story US-shop-address-field-mapping
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MappingTarget {
    /// The GLOBAL row every store falls back to (root administrator only).
    Global,
    /// One store's override.
    Store(StoreId),
}

impl MappingTarget {
    /// Store id of the configuration row.
    pub fn store(&self) -> StoreId {
        match self {
            MappingTarget::Global => StoreId::global(),
            MappingTarget::Store(store) => store.clone(),
        }
    }
}

/// Why a mapping was not saved.
///
/// AI-DLC: unit shop-address · story US-shop-address-field-mapping
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveRefusal {
    /// Rows breaking the mapping rules.
    Rows(BTreeMap<String, MappingProblem>),
    /// The administrator may not write this target.
    Forbidden,
    /// The configuration service refused the value (logged).
    NotStored,
}

/// Validates and saves `rows` (field => component, empty = typed; `editable` per field) for `served`.
///
/// # Errors
///
/// The outer error is a database or cache failure; the inner one why nothing was written.
///
/// AI-DLC: unit shop-address · story US-shop-address-field-mapping
pub async fn save(
    scope: &AdminStore,
    target: &MappingTarget,
    served: &CountryProvider,
    rows: &BTreeMap<String, MappingRow>,
    strict: bool,
) -> laravel::Result<Result<(), SaveRefusal>> {
    let components: BTreeMap<String, String> = rows.iter().map(|(f, r)| (f.clone(), r.component.clone())).collect();
    let found = problems(&served.schema, &components);
    if !found.is_empty() {
        return Ok(Err(SaveRefusal::Rows(found)));
    }
    let key = config_key(&served.schema.country);
    let mut field = ConfigField::new(
        &key,
        "admin.address_mapping.title",
        FieldKind::Textarea { max: VALUE_MAX },
    )
    .verbatim();
    let writer = match target {
        MappingTarget::Global if scope.is_root() => {
            field = field.global();
            scope.clone()
        }
        MappingTarget::Store(store) if scope.is_root() && scope.scope_active() => AdminStore::of_many(store.clone()),
        MappingTarget::Store(store) if scope.store() == store => scope.clone(),
        _ => return Ok(Err(SaveRefusal::Forbidden)),
    };
    let spec = ConfigFormSpec {
        key: "shop_address_mapping".to_string(),
        title: "admin.address_mapping.title".to_string(),
        code: CONFIG_CODE.to_string(),
        group: CONFIG_GROUP.to_string(),
        sections: vec![ConfigSection::new("mapping", "admin.address_mapping.title").field(field)],
        locks: BTreeMap::new(),
    };
    let value = encode(&served.entry.id, strict, rows);
    let submitted = BTreeMap::from([(key, value)]);
    match config_form::save(&spec, &writer, &submitted, &[]).await? {
        Ok(_) => Ok(Ok(())),
        Err(problems) => {
            tracing::warn!(?problems, "address mapping refused by the configuration form");
            Ok(Err(SaveRefusal::NotStored))
        }
    }
}

/// Deletes the mapping of `country` saved on `target`, so GLOBAL (for a store) or the provider default applies.
///
/// # Errors
///
/// Database or cache failures.
///
/// AI-DLC: unit shop-address · story US-shop-address-field-mapping
pub async fn reset(target: &MappingTarget, country: &str) -> laravel::Result<u64> {
    let key = config_key(country);
    let store = target.store();
    let store_id = store.as_str();
    let deleted = db::table("gp247_admin_config")
        .filter(col("key").eq(key.as_str()))
        .filter(col("store_id").eq(store_id))
        .delete()
        .await?;
    laravel::resolve::<CoreConfigRepository>()
        .await?
        .invalidate(&store)
        .await?;
    Ok(deleted)
}
