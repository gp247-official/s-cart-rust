//! Configuration forms (US-UI-005, US-UI-008): shows a registered [`ConfigFormSpec`] with the values in force
//! for the administrator's store and saves the reviewed changes. Secrets never leave the server: the page only
//! learns whether one is set (US-AUI-config-form-secret-write-only).
// @aidlc-unit admin-shell
// @aidlc-story US-UI-005
// @aidlc-story US-UI-008
// @aidlc-story US-AUI-config-form-sections
// @aidlc-story US-AUI-config-form-secret-write-only
// @aidlc-story US-admin-shell-locked-config-effective-state
// @aidlc-story US-admin-shell-config-value-verbatim
// @aidlc-story US-AUI-core-config-store-scope
// @aidlc-adr ADR-admin-shell-list-form-protocol

use std::collections::{BTreeMap, BTreeSet};

use laravel::db::{self, col, values};
use serde::Serialize;

use super::store_scoped::AdminStore;
use super::translator::{Translator, translator};
use crate::admin_shell::domain::config_form::{
    Change, ConfigField, ConfigFormSpec, FieldKind, FieldProblem, FieldRule, FieldScope, NewValue, SelectOption,
};
use crate::compat_foundation::application::outbound::{HostCheck, vet_smtp_host};
use crate::compat_foundation::infrastructure::runtime_config::CoreConfigRepository;
use crate::kernel::StoreId;

/// Table of the settings.
const TABLE: &str = "gp247_admin_config";
/// `group` of GLOBAL rows, as in S-Cart PHP.
const GLOBAL_GROUP: &str = "global";

/// A form as the page renders it; every label already translated.
#[derive(Debug, Serialize)]
pub struct FormView {
    /// Form key, also its URL segment.
    pub key: String,
    /// Title.
    pub title: String,
    /// Blocks in declaration order.
    pub sections: Vec<SectionView>,
}

/// A block of the form.
#[derive(Debug, Serialize)]
pub struct SectionView {
    /// Identifier, used in `data-testid`.
    pub id: String,
    /// Title.
    pub title: String,
    /// Line describing the block.
    pub hint: Option<String>,
    /// Fields in display order.
    pub fields: Vec<FieldView>,
}

/// A field of the form.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldView {
    /// Setting key, also the form field name.
    pub key: String,
    /// Label.
    pub label: String,
    /// Help line.
    pub hint: Option<String>,
    /// `text`, `textarea`, `email`, `number`, `bool`, `select` or `secret`.
    pub kind: &'static str,
    /// Longest text, for text kinds.
    pub max_length: Option<usize>,
    /// Smallest number, for numbers.
    pub min: Option<i64>,
    /// Largest number, for numbers.
    pub max: Option<i64>,
    /// Choices, for selects.
    pub options: Vec<OptionView>,
    /// Value in force; always `None` for a secret.
    pub value: Option<String>,
    /// Whether a secret is stored; `None` for other kinds.
    pub secret_set: Option<bool>,
    /// Whether the value lives in the GLOBAL row shared by every store.
    pub global: bool,
    /// Whether this administrator may only read it (a GLOBAL field outside the root store).
    pub read_only: bool,
    /// Whether a layered field shows the GLOBAL base because this store has no value of its own.
    pub inherited: bool,
    /// Why the field cannot be edited, when locked.
    pub locked: Option<LockView>,
}

/// A choice of a select field.
#[derive(Debug, Serialize)]
pub struct OptionView {
    /// Stored value.
    pub value: String,
    /// Label.
    pub label: String,
}

/// Why a field is locked.
#[derive(Debug, Serialize)]
pub struct LockView {
    /// Reason.
    pub reason: String,
    /// Where to act on it.
    pub url: Option<String>,
}

/// Kind name, longest length, number range and translated choices of a field, for the page.
type KindView = (&'static str, Option<usize>, Option<(i64, i64)>, Vec<OptionView>);

/// How the page draws a field of `kind`.
fn kind_view(kind: &FieldKind, labels: &Translator) -> KindView {
    match kind {
        FieldKind::Text { max } => ("text", Some(*max), None, Vec::new()),
        FieldKind::Textarea { max } => ("textarea", Some(*max), None, Vec::new()),
        FieldKind::Email => ("email", None, None, Vec::new()),
        FieldKind::Number { min, max } => ("number", None, Some((*min, *max)), Vec::new()),
        FieldKind::Bool => ("bool", None, None, Vec::new()),
        FieldKind::Select(options) => ("select", None, None, option_views(options, labels)),
        FieldKind::Secret => ("secret", None, None, Vec::new()),
        FieldKind::Checklist(options) => ("checklist", None, None, option_views(options, labels)),
    }
}

/// Translated choices.
fn option_views(options: &[SelectOption], labels: &Translator) -> Vec<OptionView> {
    options
        .iter()
        .map(|option| OptionView {
            value: option.value.clone(),
            label: labels.get(&option.label, &[]),
        })
        .collect()
}

/// Store holding `field` for this administrator.
fn store_of(field_scope: FieldScope, scope: &AdminStore) -> StoreId {
    match field_scope {
        FieldScope::Global => StoreId::global(),
        FieldScope::Store => scope.store().clone(),
        FieldScope::Layered => layered_store(scope),
    }
}

/// Row a layered field is edited in: the GLOBAL base from the root store, the store's own row elsewhere.
fn layered_store(scope: &AdminStore) -> StoreId {
    if scope.is_root() {
        StoreId::global()
    } else {
        scope.store().clone()
    }
}

/// Keys among `keys` that hold a non-empty value in `store` (whether a secret is set, without decrypting).
async fn stored_keys(store: &StoreId, keys: &[&str]) -> laravel::Result<BTreeSet<String>> {
    if keys.is_empty() {
        return Ok(BTreeSet::new());
    }
    let found: Vec<String> = db::table(TABLE)
        .filter(col("store_id").eq(store.as_str()))
        .filter(col("key").is_in(keys))
        .filter(col("value").ne(""))
        .pluck::<String>("key")
        .await?;
    Ok(found.into_iter().collect())
}

/// The form `spec` with the values in force for `scope`: the stored value, else the field's default; a
/// locked field shows the value the lock reports as in force, else the stored one.
///
/// # Errors
///
/// Configuration, translation or database failures.
///
/// AI-DLC: unit admin-shell · story US-UI-005
pub async fn view(spec: &ConfigFormSpec, scope: &AdminStore) -> laravel::Result<FormView> {
    let labels = translator().await?;
    let repository = laravel::resolve::<CoreConfigRepository>().await?;
    let store_values = repository.values(scope.store()).await?;
    let global_values = repository.values(&StoreId::global()).await?;
    let secrets_of = |field_scope: FieldScope| -> Vec<&str> {
        spec.fields()
            .filter(|field| field.is_secret() && field.scope == field_scope)
            .map(|field| field.key.as_str())
            .collect()
    };
    let mut set_secrets = stored_keys(scope.store(), &secrets_of(FieldScope::Store)).await?;
    set_secrets.extend(stored_keys(&StoreId::global(), &secrets_of(FieldScope::Global)).await?);

    let field_view = |field: &ConfigField| -> FieldView {
        let own = match field.scope {
            FieldScope::Global => global_values.get(&field.key),
            FieldScope::Store => store_values.get(&field.key),
            FieldScope::Layered if scope.is_root() => global_values.get(&field.key),
            FieldScope::Layered => store_values.get(&field.key),
        };
        let inherited = field.scope == FieldScope::Layered && !scope.is_root() && own.is_none();
        let stored = own
            .or_else(|| inherited.then(|| global_values.get(&field.key)).flatten())
            .cloned();
        let lock = spec.locks.get(&field.key);
        let value = if field.is_secret() {
            None
        } else {
            lock.and_then(|lock| lock.value.clone())
                .or(stored)
                .or_else(|| Some(field.default.clone()))
        };
        let (kind, max_length, range, options) = kind_view(&field.kind, &labels);
        FieldView {
            key: field.key.clone(),
            label: labels.get(&field.label, &[]),
            hint: field.hint.as_deref().map(|hint| labels.get(hint, &[])),
            kind,
            max_length,
            min: range.map(|(min, _)| min),
            max: range.map(|(_, max)| max),
            options,
            value,
            secret_set: field.is_secret().then(|| set_secrets.contains(&field.key)),
            global: field.scope == FieldScope::Global,
            read_only: field.scope == FieldScope::Global && !scope.is_root(),
            inherited,
            locked: lock.map(|lock| LockView {
                reason: labels.get(&lock.reason, &[]),
                url: lock.url.clone(),
            }),
        }
    };
    Ok(FormView {
        key: spec.key.clone(),
        title: labels.get(&spec.title, &[]),
        sections: spec
            .sections
            .iter()
            .map(|section| SectionView {
                id: section.id.clone(),
                title: labels.get(&section.title, &[]),
                hint: section.hint.as_deref().map(|hint| labels.get(hint, &[])),
                fields: section.fields.iter().map(field_view).collect(),
            })
            .collect(),
    })
}

/// A row to write.
struct Row {
    key: String,
    store: StoreId,
    value: String,
    secret: bool,
    group: String,
    code: String,
    detail: String,
    sort: i32,
}

/// Saves the submitted values of `spec` for `scope`, all or nothing: values are reviewed first, secrets are
/// encrypted, then every row is written in one transaction. GLOBAL fields are skipped outside the root
/// store, as S-Cart PHP does for store administrators; a server field (the SMTP host) of a store other than the root
/// one is refused when it is an internal address (ADR-compat-foundation-substore-smtp-network-guard). Returns how many
/// settings were written.
///
/// # Errors
///
/// The outer error is a database or cache failure; the inner one lists the refused fields (nothing written).
///
/// AI-DLC: unit admin-shell · story US-UI-005 · story US-compat-foundation-substore-smtp-network-guard
pub async fn save(
    spec: &ConfigFormSpec,
    scope: &AdminStore,
    submitted: &BTreeMap<String, String>,
    clear: &[String],
) -> laravel::Result<Result<usize, Vec<FieldProblem>>> {
    let changes = match spec.review(submitted, clear) {
        Ok(changes) => changes,
        Err(problems) => return Ok(Err(problems)),
    };
    let repository = laravel::resolve::<CoreConfigRepository>().await?;
    let positions: BTreeMap<&str, (usize, &ConfigField)> = spec
        .fields()
        .enumerate()
        .map(|(position, field)| (field.key.as_str(), (position, field)))
        .collect();
    let inherited = inherited_values(spec, scope, &repository).await?;
    let mut rows = Vec::new();
    let mut problems = secrets_to_type_again(spec, scope, &changes, &repository).await?;
    for change in changes {
        if change.scope == FieldScope::Global && !scope.is_root() {
            continue;
        }
        // WHY: checked on every save, unchanged values included, so a host saved before the check existed (or a name
        // that resolves elsewhere now) is caught as soon as the form is saved again; sending checks it anyway.
        if let (NewValue::Set(value), Some((_, field))) = (&change.value, positions.get(change.key.as_str()))
            && field.outbound_host
            && vet_smtp_host(scope.store(), value).await == HostCheck::Internal
        {
            problems.push(FieldProblem {
                key: change.key,
                rule: FieldRule::InternalNetwork,
            });
            continue;
        }
        if let (NewValue::Set(value), Some(base)) = (&change.value, inherited.get(&change.key)) {
            // WHY: writing an unchanged inherited value would freeze the GLOBAL base for this store (S-Cart PHP
            // saves every key and so stops later base changes from reaching stores that never overrode them).
            if value == base {
                continue;
            }
        }
        let value = match change.value {
            NewValue::Set(plain) if change.secret => match repository.seal(&plain) {
                Ok(sealed) => sealed,
                Err(error) => {
                    tracing::warn!(key = %change.key, %error, "secret setting not saved: it cannot be encrypted");
                    problems.push(FieldProblem {
                        key: change.key,
                        rule: FieldRule::NotEncryptable,
                    });
                    continue;
                }
            },
            NewValue::Set(value) => value,
            NewValue::Clear => String::new(),
        };
        let (position, field) = positions
            .get(change.key.as_str())
            .copied()
            .ok_or_else(|| laravel::abort(500))?;
        rows.push(Row {
            store: store_of(change.scope, scope),
            // WHY: layered rows keep the form's group even in the GLOBAL store (S-Cart PHP files the shop's
            // customer / order base under `gp247_cart`); only GLOBAL-scope fields use the `global` group.
            group: if change.scope == FieldScope::Global {
                GLOBAL_GROUP.to_string()
            } else {
                spec.group.clone()
            },
            code: spec.code_of(&change.key).to_string(),
            detail: field.label.clone(),
            sort: i32::try_from(position).unwrap_or(i32::MAX),
            secret: change.secret,
            value,
            key: change.key,
        });
    }
    if !problems.is_empty() {
        return Ok(Err(problems));
    }
    write(&rows).await?;
    let stores: BTreeSet<&StoreId> = rows.iter().map(|row| &row.store).collect();
    for store in stores {
        repository.invalidate(store).await?;
    }
    Ok(Ok(rows.len()))
}

/// Saved secrets that `changes` would send to another server without typing them again.
async fn secrets_to_type_again(
    spec: &ConfigFormSpec,
    scope: &AdminStore,
    changes: &[Change],
    repository: &CoreConfigRepository,
) -> laravel::Result<Vec<FieldProblem>> {
    let mut problems = Vec::new();
    for secret in spec.fields().filter(|field| !field.sent_to.is_empty()) {
        if changes.iter().any(|change| change.key == secret.key) {
            continue;
        }
        // WHY the GLOBAL row too: a store without a password of its own sends with that one.
        let saved = store_of(secret.scope, scope);
        let mut holders = [saved.clone(), StoreId::global()].into_iter();
        let mut held = false;
        while !held && let Some(store) = holders.next() {
            held = !stored_keys(&store, &[secret.key.as_str()]).await?.is_empty();
        }
        if !held {
            continue;
        }
        let values = repository.values(&saved).await?;
        let moved = changes.iter().any(|change| {
            let new = match &change.value {
                NewValue::Set(value) => value.as_str(),
                NewValue::Clear => "",
            };
            secret.sent_to.contains(&change.key) && values.get(&change.key).map_or("", String::as_str) != new
        });
        if moved {
            problems.push(FieldProblem {
                key: secret.key.clone(),
                rule: FieldRule::TypeAgain,
            });
        }
    }
    Ok(problems)
}

/// Layered fields this store inherits (no row of its own), with the GLOBAL value in force (else the default).
async fn inherited_values(
    spec: &ConfigFormSpec,
    scope: &AdminStore,
    repository: &CoreConfigRepository,
) -> laravel::Result<BTreeMap<String, String>> {
    if scope.is_root() || !spec.fields().any(|field| field.scope == FieldScope::Layered) {
        return Ok(BTreeMap::new());
    }
    let own = repository.values(scope.store()).await?;
    let global = repository.values(&StoreId::global()).await?;
    Ok(spec
        .fields()
        .filter(|field| field.scope == FieldScope::Layered && !own.contains_key(&field.key))
        .map(|field| {
            let base = global.get(&field.key).cloned().unwrap_or_else(|| field.default.clone());
            (field.key.clone(), base)
        })
        .collect())
}

/// Upserts `rows` in one transaction; an existing row keeps its code, group, detail and sort.
async fn write(rows: &[Row]) -> laravel::Result<()> {
    if rows.is_empty() {
        return Ok(());
    }
    let now = laravel::now();
    db::transaction(async |_tx| {
        for row in rows {
            db::table(TABLE)
                .upsert(
                    [values! {
                        group: row.group.as_str(),
                        code: row.code.as_str(),
                        key: row.key.as_str(),
                        value: row.value.as_str(),
                        security: i32::from(row.secret),
                        store_id: row.store.as_str(),
                        sort: row.sort,
                        detail: row.detail.as_str(),
                        created_at: now.clone(),
                        updated_at: now.clone(),
                    }],
                    ["key", "store_id"],
                    ["value", "security", "updated_at"],
                )
                .await?;
        }
        Ok(())
    })
    .await
}
