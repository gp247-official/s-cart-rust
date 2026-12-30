//! Custom field screen (`core::custom_field/Index`, path `custom_field` as in S-Cart PHP): the definitions of the
//! extra fields entity forms show, beside a panel to add one or edit the open one. Definitions are shared by every
//! store, so only the root store's administrators may write them (ADR-shop-admin-custom-field-seam).
// @aidlc-unit admin-shell
// @aidlc-story US-CMP-custom-field-hardening
// @aidlc-adr ADR-shop-admin-custom-field-seam
// @aidlc-adr ADR-admin-shell-list-form-protocol

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde::Serialize;

use super::auth::STATUS_FLASH;
use crate::admin_shell::application::custom_fields::{self, DefinitionAuthor, LIST};
use crate::admin_shell::application::store_scoped::AdminStore;
use crate::admin_shell::application::translator::{Translator, translator};
use crate::admin_shell::domain::custom_field::{
    CODE_MAX, DEFAULT_MAX, DefinitionInput, DefinitionProblem, FieldOption, NAME_MAX,
};
use crate::admin_shell::domain::list_query::{ListParams, ListQuery};
use crate::rbac::infrastructure::handlers::common::{
    ListState, StateView, columns, list_pairs, resolve_state, search_texts, with_query,
};

/// List state and the definition being edited, from the query string.
#[laravel::query]
pub struct CustomFieldListQuery {
    q: Option<String>,
    sort: Option<String>,
    dir: Option<String>,
    page: Option<u64>,
    per_page: Option<u64>,
    edit: Option<String>,
}

impl CustomFieldListQuery {
    /// The resolved list state.
    fn resolve(&self) -> ListQuery {
        LIST.resolve(&ListParams {
            q: self.q.as_deref(),
            sort: self.sort.as_deref(),
            dir: self.dir.as_deref(),
            page: self.page,
            per_page: self.per_page,
        })
    }
}

/// A definition as the panel posts it.
#[laravel::input]
#[validate(authenticated)]
pub struct CustomFieldForm {
    #[serde(default)]
    #[validate(max_length(100))]
    r#type: Option<String>,
    #[serde(default)]
    #[validate(max_length(500))]
    code: Option<String>,
    #[serde(default)]
    #[validate(max_length(1000))]
    name: Option<String>,
    #[serde(default)]
    #[validate(max_length(50))]
    option: Option<String>,
    #[serde(default)]
    #[validate(max_length(2000))]
    default: Option<String>,
    #[serde(default)]
    #[validate(max_length(10))]
    required: Option<String>,
    #[serde(default)]
    #[validate(max_length(10))]
    status: Option<String>,
    #[serde(default)]
    list: Option<ListState>,
}

impl CustomFieldForm {
    /// The service input.
    fn input(&self) -> DefinitionInput {
        let text = |value: &Option<String>| value.clone().unwrap_or_default();
        let on = |value: &Option<String>| matches!(value.as_deref(), Some("1" | "true" | "on"));
        DefinitionInput {
            entity: text(&self.r#type),
            code: text(&self.code),
            name: text(&self.name),
            option: text(&self.option),
            default: text(&self.default),
            required: on(&self.required),
            status: on(&self.status),
        }
    }
}

/// Definitions to delete.
#[laravel::input]
#[validate(authenticated)]
pub struct CustomFieldDeletion {
    #[validate(required, max_items(100))]
    ids: Vec<String>,
    #[serde(default)]
    list: Option<ListState>,
}

/// A choice of a drop-down of the panel.
#[derive(Debug, Serialize)]
struct Choice {
    value: String,
    label: String,
}

/// Refuses writing outside the root store: definitions are shared by every store.
fn root_only(scope: &AdminStore) -> laravel::Result<()> {
    if scope.is_root() {
        Ok(())
    } else {
        Err(laravel::abort(403))
    }
}

/// The author of a definition write: the root flag of the administrator's store.
fn author(scope: &AdminStore) -> DefinitionAuthor {
    DefinitionAuthor { root: scope.is_root() }
}

/// Lowercase segment of an option's translation key.
fn option_label(option: FieldOption, labels: &Translator) -> String {
    labels.get(&format!("admin.custom_field.option_type_{}", option.as_str()), &[])
}

/// The screen: a page of definitions and the panel when `edit` names one.
///
/// # Errors
///
/// `403` outside the root store; database or translation failures.
///
/// AI-DLC: unit admin-shell · story US-CMP-custom-field-hardening
pub async fn index(Query(params): Query<CustomFieldListQuery>, scope: AdminStore) -> laravel::Result<Page> {
    root_only(&scope)?;
    let query = params.resolve();
    let labels = translator().await?;
    let rows = custom_fields::list(&query).await?.with_query_string();
    let edit = params.edit.as_deref().map(str::trim).filter(|id| !id.is_empty());
    let editing = match edit {
        Some(id) => custom_fields::find(id).await?,
        None => None,
    };
    let entities: Vec<Choice> = custom_fields::entities()
        .await?
        .into_iter()
        .map(|entity| Choice {
            label: labels.get(&entity.label, &[]),
            value: entity.table,
        })
        .collect();
    let options: Vec<Choice> = FieldOption::ALL
        .into_iter()
        .map(|option| Choice {
            value: option.as_str().to_string(),
            label: option_label(option, &labels),
        })
        .collect();
    let choice_kinds: Vec<&str> = FieldOption::ALL
        .into_iter()
        .filter(|option| option.has_choices())
        .map(FieldOption::as_str)
        .collect();
    let (search_hint, no_result) = search_texts(&LIST, &query, &labels);
    Ok(inertia::render(
        "core::custom_field/Index",
        props! {
            "rows" => rows,
            "list" => StateView::from(&query),
            "columns" => columns(&LIST, &labels),
            "searchHint" => search_hint,
            "noResult" => no_result,
            "editMissing" => edit.is_some() && editing.is_none(),
            "editing" => editing,
            "entities" => entities,
            "options" => options,
            "choiceKinds" => choice_kinds,
            "limits" => props! { "code" => CODE_MAX, "name" => NAME_MAX, "default" => DEFAULT_MAX },
        },
    ))
}

/// Field errors of refused definition fields.
fn field_errors(problems: &[DefinitionProblem], labels: &Translator) -> InvalidInput {
    let mut errors = InvalidInput::new();
    for (field, key) in problems {
        let max = match *field {
            "name" => NAME_MAX,
            "default" => DEFAULT_MAX,
            _ => CODE_MAX,
        }
        .to_string();
        errors.add(
            (*field).to_string(),
            labels.get(key, &[("attribute", field), ("max", &max)]),
        );
    }
    errors
}

/// The list URL in the posted state, with `edit` open.
fn back_to(state: Option<&ListState>, edit: Option<String>) -> laravel::Result<Redirect> {
    let query = resolve_state(&LIST, state);
    Ok(Redirect::to(with_query(&route!(index)?, &list_pairs(&query, edit))))
}

/// Adds a definition and opens it.
///
/// # Errors
///
/// `403` outside the root store; field errors; database failures.
///
/// AI-DLC: unit admin-shell · story US-CMP-custom-field-hardening
pub async fn store(scope: AdminStore, Valid(form): Valid<CustomFieldForm>) -> laravel::Result<Redirect> {
    root_only(&scope)?;
    let labels = translator().await?;
    let id = match custom_fields::save(author(&scope), None, &form.input()).await? {
        Ok(id) => id,
        Err(problems) => return Err(field_errors(&problems, &labels).into()),
    };
    inertia::flash(STATUS_FLASH, labels.get("action.create_success", &[]))?;
    back_to(form.list.as_ref(), Some(id))
}

/// Saves definition `id`.
///
/// # Errors
///
/// `403` outside the root store; `404` for an unknown definition; field errors; database failures.
///
/// AI-DLC: unit admin-shell · story US-CMP-custom-field-hardening
pub async fn update(
    Params(id): Params<String>,
    scope: AdminStore,
    Valid(form): Valid<CustomFieldForm>,
) -> laravel::Result<Redirect> {
    root_only(&scope)?;
    let labels = translator().await?;
    if custom_fields::find(&id).await?.is_none() {
        return Err(laravel::abort(404));
    }
    if let Err(problems) = custom_fields::save(author(&scope), Some(&id), &form.input()).await? {
        return Err(field_errors(&problems, &labels).into());
    }
    inertia::flash(STATUS_FLASH, labels.get("action.update_success", &[]))?;
    back_to(form.list.as_ref(), Some(id))
}

/// Deletes the selected definitions and the values they hold.
///
/// # Errors
///
/// `403` outside the root store; database or translation failures.
///
/// AI-DLC: unit admin-shell · story US-CMP-custom-field-hardening
pub async fn destroy(scope: AdminStore, Valid(form): Valid<CustomFieldDeletion>) -> laravel::Result<Redirect> {
    root_only(&scope)?;
    let labels = translator().await?;
    let deleted = custom_fields::delete(author(&scope), &form.ids).await?;
    inertia::flash(
        STATUS_FLASH,
        labels.get("admin.config.deleted_rows", &[("count", &deleted.to_string())]),
    )?;
    back_to(form.list.as_ref(), None)
}
