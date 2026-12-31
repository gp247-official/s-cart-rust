//! Custom fields of any registered entity (ADR-shop-admin-custom-field-seam): what an entity form shows, the
//! check of submitted values, the upsert of values inside the caller's transaction, their removal and copy, and
//! the definitions the root store manages. Writers of other crates call these functions; they never touch the
//! two tables themselves.
// @aidlc-unit admin-shell
// @aidlc-story US-CMP-custom-field-hardening
// @aidlc-adr ADR-shop-admin-custom-field-seam

use std::collections::BTreeMap;

use laravel::db::{self, col, values};
use laravel::pagination::Paginator;
use serde::Serialize;

use super::registry::AdminRegistry;
use super::translator::Translator;
use crate::admin_shell::application::list_search::keyword_filter;
use crate::admin_shell::domain::custom_field::{
    Definition, DefinitionDraft, DefinitionInput, DefinitionProblem, FieldOption, Submitted, ValueRule, check,
    parse_choices, review_definition,
};
use crate::admin_shell::domain::list_query::{ListColumn, ListQuery, ListSpec, SortDir};
use crate::admin_shell::domain::registry::CustomFieldEntity;

/// Table of the definitions.
pub const DEFINITIONS: &str = "gp247_admin_custom_field";
/// Table of the values.
pub const VALUES: &str = "gp247_admin_custom_field_detail";

/// A definition row as stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, db::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct DefinitionRow {
    /// Id.
    pub id: String,
    /// Entity (table name).
    #[serde(rename = "type")]
    #[db(rename = "type")]
    pub entity: String,
    /// Code.
    pub code: String,
    /// Name (may be a translation key).
    pub name: String,
    /// `1` required.
    pub required: i32,
    /// `1` shown on forms.
    pub status: i32,
    /// Input kind.
    pub option: Option<String>,
    /// Choice list (JSON object) of choice kinds.
    pub default: Option<String>,
}

impl DefinitionRow {
    /// The definition as forms and checks use it.
    pub fn definition(&self) -> Definition {
        let option = FieldOption::parse(self.option.as_deref().unwrap_or_default()).unwrap_or(FieldOption::Text);
        let choices = if option.has_choices() {
            parse_choices(self.default.as_deref().unwrap_or_default()).unwrap_or_default()
        } else {
            Vec::new()
        };
        Definition {
            id: self.id.clone(),
            entity: self.entity.clone(),
            code: self.code.clone(),
            name: self.name.clone(),
            required: self.required == 1,
            option,
            choices,
        }
    }
}

/// Columns read for a definition.
const SELECT: [&str; 8] = ["id", "type", "code", "name", "required", "status", "option", "default"];

/// Definitions of `entity` forms show (status on), in code order.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit admin-shell · story US-CMP-custom-field-hardening
pub async fn active_definitions(entity: &str) -> laravel::Result<Vec<Definition>> {
    let rows: Vec<DefinitionRow> = db::table(DEFINITIONS)
        .select(SELECT)
        .filter(col("type").eq(entity.to_string()) & col("status").eq(1))
        .order_by(col("code").asc())
        .get::<DefinitionRow>()
        .await?;
    Ok(rows.iter().map(DefinitionRow::definition).collect())
}

/// A choice as a form shows it.
#[derive(Debug, Clone, Serialize)]
pub struct ChoiceView {
    /// Stored value.
    pub value: String,
    /// Translated label.
    pub label: String,
}

/// A custom field as an entity form shows it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldView {
    /// Code, the key under `custom_fields` in the posted form.
    pub code: String,
    /// Translated label.
    pub label: String,
    /// Input kind.
    pub option: &'static str,
    /// Whether a value is required.
    pub required: bool,
    /// Choices of choice kinds.
    pub choices: Vec<ChoiceView>,
    /// Stored value: comma-joined for checkboxes, always blank for passwords.
    pub value: String,
    /// Whether a password value is stored (blank keeps it); `None` for other kinds.
    pub password_set: Option<bool>,
}

/// The custom fields of `entity` for the form of record `rel_id` (`None` for a new record).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit admin-shell · story US-CMP-custom-field-hardening
pub async fn form(entity: &str, rel_id: Option<&str>, labels: &Translator) -> laravel::Result<Vec<FieldView>> {
    let definitions = active_definitions(entity).await?;
    let stored = match rel_id {
        Some(rel_id) => stored_values(rel_id, &definitions).await?,
        None => BTreeMap::new(),
    };
    Ok(definitions
        .iter()
        .map(|definition| {
            let value = stored.get(&definition.id).cloned().unwrap_or_default();
            let password = definition.option == FieldOption::Password;
            FieldView {
                code: definition.code.clone(),
                label: labels.get(&definition.name, &[]),
                option: definition.option.as_str(),
                required: definition.required,
                choices: definition
                    .choices
                    .iter()
                    .map(|choice| ChoiceView {
                        value: choice.value.clone(),
                        label: labels.get(&choice.label, &[]),
                    })
                    .collect(),
                password_set: password.then_some(!value.is_empty()),
                value: if password { String::new() } else { value },
            }
        })
        .collect())
}

/// Stored values of `rel_id` by definition id.
async fn stored_values(rel_id: &str, definitions: &[Definition]) -> laravel::Result<BTreeMap<String, String>> {
    if definitions.is_empty() {
        return Ok(BTreeMap::new());
    }
    let ids: Vec<&str> = definitions.iter().map(|definition| definition.id.as_str()).collect();
    let rows: Vec<(String, Option<String>)> = db::table(VALUES)
        .select(["custom_field_id", "text"])
        .filter(col("rel_id").eq(rel_id.to_string()) & col("custom_field_id").is_in(&ids))
        .get::<(String, Option<String>)>()
        .await?;
    Ok(rows
        .into_iter()
        .map(|(id, text)| (id, text.unwrap_or_default()))
        .collect())
}

/// A value checked against its definition, ready to write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckedValue {
    /// Definition id.
    pub definition_id: String,
    /// Text to store.
    pub text: String,
    /// Whether a blank value keeps the stored one (a password left empty).
    pub keep_when_blank: bool,
}

/// A refused value.
///
/// AI-DLC: unit admin-shell · story US-CMP-custom-field-hardening
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValueProblem {
    /// Form key, `custom_fields.<code>`.
    pub field: String,
    /// Label of the field as its definition names it (may be a translation key).
    pub name: String,
    /// The rule the value breaks.
    pub rule: ValueRule,
}

impl ValueProblem {
    /// The message for the form, naming the field and, for a too long value, the limit.
    pub fn message(&self, labels: &Translator) -> String {
        let name = labels.get(&self.name, &[]);
        let max = self.rule.max().map(|max| max.to_string()).unwrap_or_default();
        labels.get(self.rule.message_key(), &[("attribute", &name), ("max", &max)])
    }
}

/// Checks the values submitted for `entity` against its active definitions; values of unknown or inactive codes
/// are ignored. `record` is the id of the record when it already exists: a password it holds is then kept when
/// the field comes back blank, and does not break `required`.
///
/// # Errors
///
/// Outer: database failures. Inner: every refused value (nothing may be written).
///
/// AI-DLC: unit admin-shell · story US-CMP-custom-field-hardening
pub async fn validate(
    entity: &str,
    submitted: &BTreeMap<String, Submitted>,
    record: Option<&str>,
) -> laravel::Result<Result<Vec<CheckedValue>, Vec<ValueProblem>>> {
    let mut definitions = active_definitions(entity).await?;
    if record.is_some() {
        // WHY: an optional field that was not sent was not on the form, or not known to the application; its value stays.
        definitions.retain(|definition| definition.required || submitted.contains_key(&definition.code));
    }
    let held = match record {
        Some(record) => stored_values(record, &definitions)
            .await?
            .into_iter()
            .filter(|(_, text)| !text.is_empty())
            .map(|(id, _)| id)
            .collect(),
        None => Vec::new(),
    };
    Ok(review_values(&definitions, submitted, &held))
}

/// [`validate`] on loaded definitions; `held` lists the ids of the definitions the record holds a value for.
pub fn review_values(
    definitions: &[Definition],
    submitted: &BTreeMap<String, Submitted>,
    held: &[String],
) -> Result<Vec<CheckedValue>, Vec<ValueProblem>> {
    let mut checked = Vec::new();
    let mut problems = Vec::new();
    for definition in definitions {
        let value = submitted.get(&definition.code);
        // WHY: a password is never sent back to the form, so blank means "unchanged" — but only when there is
        // one to keep; a required password field added after the record was made must still be filled.
        let keep_when_blank = definition.option == FieldOption::Password && held.contains(&definition.id);
        let blank = value.is_none_or(|value| matches!(value, Submitted::One(text) if text.trim().is_empty()));
        if keep_when_blank && blank {
            checked.push(CheckedValue {
                definition_id: definition.id.clone(),
                text: String::new(),
                keep_when_blank,
            });
            continue;
        }
        match check(definition, value) {
            Ok(text) => checked.push(CheckedValue {
                definition_id: definition.id.clone(),
                text,
                keep_when_blank,
            }),
            Err(rule) => problems.push(ValueProblem {
                field: format!("custom_fields.{}", definition.code),
                name: definition.name.clone(),
                rule,
            }),
        }
    }
    if problems.is_empty() {
        Ok(checked)
    } else {
        Err(problems)
    }
}

/// Writes checked values of record `rel_id`: one row per definition, updated in place or inserted; values of
/// definitions not in `checked` (switched off) stay as they are. Call inside the writer's transaction.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit admin-shell · story US-CMP-custom-field-hardening
pub async fn write(rel_id: &str, checked: &[CheckedValue]) -> laravel::Result<()> {
    if checked.is_empty() {
        return Ok(());
    }
    let ids: Vec<&str> = checked.iter().map(|value| value.definition_id.as_str()).collect();
    let existing: Vec<(String, String)> = db::table(VALUES)
        .select(["custom_field_id", "id"])
        .filter(col("rel_id").eq(rel_id.to_string()) & col("custom_field_id").is_in(&ids))
        .lock_for_update()
        .get::<(String, String)>()
        .await?;
    let existing: BTreeMap<String, String> = existing.into_iter().collect();
    let now = laravel::now();
    for value in checked {
        if value.keep_when_blank && value.text.is_empty() {
            continue;
        }
        match existing.get(&value.definition_id) {
            Some(row) => {
                db::table(VALUES)
                    .filter(col("id").eq(row.clone()))
                    .update(values! { text: value.text.as_str(), updated_at: now.clone() })
                    .await?;
            }
            None => {
                let id = laravel::str::uuid7().to_string();
                db::table(VALUES)
                    .insert(values! {
                        id: id.as_str(), custom_field_id: value.definition_id.as_str(), rel_id: rel_id,
                        text: value.text.as_str(), created_at: now.clone(), updated_at: now.clone(),
                    })
                    .await?;
            }
        }
    }
    Ok(())
}

/// Removes every value of the records `rel_ids` of `entity` (all definitions, switched off ones included). Call
/// inside the writer's transaction.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit admin-shell · story US-CMP-custom-field-hardening
pub async fn delete_for(entity: &str, rel_ids: &[String]) -> laravel::Result<u64> {
    if rel_ids.is_empty() {
        return Ok(0);
    }
    let definition_ids: Vec<String> = db::table(DEFINITIONS)
        .filter(col("type").eq(entity.to_string()))
        .pluck::<String>("id")
        .await?;
    if definition_ids.is_empty() {
        return Ok(0);
    }
    db::table(VALUES)
        .filter(col("rel_id").is_in(rel_ids) & col("custom_field_id").is_in(&definition_ids))
        .delete()
        .await
}

/// Copies every value of record `from` of `entity` to record `to` (S-Cart PHP `copyCustomFields`, switched off
/// definitions included), except values of password fields: a secret typed for one record is not handed to its
/// copy. Call inside the writer's transaction.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit admin-shell · story US-SADM-product-duplicate
pub async fn copy(entity: &str, from: &str, to: &str) -> laravel::Result<u64> {
    let rows: Vec<(String, Option<String>)> = db::query!(
        "SELECT d.custom_field_id, d.text FROM gp247_admin_custom_field_detail d
         JOIN gp247_admin_custom_field f ON f.id = d.custom_field_id
         WHERE d.rel_id = {from} AND f.type = {entity} AND COALESCE(f.option, '') <> 'password'
         ORDER BY d.custom_field_id"
    )
    .select_as::<(String, Option<String>)>()
    .await?;
    let now = laravel::now();
    for (definition_id, text) in &rows {
        let id = laravel::str::uuid7().to_string();
        db::table(VALUES)
            .insert(values! {
                id: id.as_str(), custom_field_id: definition_id.as_str(), rel_id: to,
                text: text.as_deref(), created_at: now.clone(), updated_at: now.clone(),
            })
            .await?;
    }
    Ok(rows.len() as u64)
}

/// Entities crates registered, for the definition screen.
///
/// # Errors
///
/// Container failures.
pub async fn entities() -> laravel::Result<Vec<CustomFieldEntity>> {
    let registry = laravel::resolve::<AdminRegistry>().await?;
    Ok(registry.custom_field_entities().to_vec())
}

/// Columns of the definition list.
const COLUMNS: &[ListColumn] = &[
    ListColumn {
        key: "code",
        label: "admin.custom_field.code",
        sortable: true,
        searchable: true,
    },
    ListColumn {
        key: "name",
        label: "admin.custom_field.name",
        sortable: true,
        searchable: true,
    },
    ListColumn {
        key: "type",
        label: "admin.custom_field.type",
        sortable: true,
        searchable: false,
    },
    ListColumn {
        key: "created_at",
        label: "admin.created_at",
        sortable: true,
        searchable: false,
    },
];

/// What the definition list allows; newest first.
///
/// AI-DLC: unit admin-shell · story US-CMP-custom-field-hardening
pub const LIST: ListSpec = ListSpec {
    columns: COLUMNS,
    default_sort: "created_at",
    default_dir: SortDir::Desc,
};

/// Definitions matching the list state.
fn matching(query: &ListQuery) -> db::Builder {
    db::table(DEFINITIONS)
        .select(SELECT)
        .filter(keyword_filter(&LIST, query))
}

/// A page of definitions.
///
/// # Errors
///
/// Database failures.
pub async fn list(query: &ListQuery) -> laravel::Result<Paginator<DefinitionRow>> {
    let order = match query.dir {
        SortDir::Asc => col(query.sort).asc(),
        SortDir::Desc => col(query.sort).desc(),
    };
    matching(query)
        .order_by(order)
        .order_by(col("id").asc())
        .paginate::<DefinitionRow>(query.per_page)
        .page(query.page)
        .await
}

/// Definition `id`, if any.
///
/// # Errors
///
/// Database failures.
pub async fn find(id: &str) -> laravel::Result<Option<DefinitionRow>> {
    db::table(DEFINITIONS)
        .select(SELECT)
        .filter(col("id").eq(id.to_string()))
        .first::<DefinitionRow>()
        .await
}

/// Who writes definitions: they are shared by every store, so only the root store may (the screens, an import
/// and the API all pass through here).
///
/// AI-DLC: unit admin-shell · story US-CMP-custom-field-hardening
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DefinitionAuthor {
    /// Whether the author works on the root store.
    pub root: bool,
}

/// Refusal of a definition write outside the root store.
const ROOT_ONLY: DefinitionProblem = ("type", "admin.custom_field.rule_root_only");
/// Refusal of a change that would re-read stored values as another kind or strand them under another entity.
const IN_USE: &str = "admin.custom_field.rule_in_use";

/// Creates (`id` = `None`) or changes a definition; the code must be unique for its entity. Once records hold
/// values for a definition, its entity and its input kind are fixed: changing the entity would hide the values
/// from the record that owns them (and from its deletion), changing the kind would show a stored password as text.
///
/// # Errors
///
/// Outer: database failures. Inner: every refused field (nothing written).
///
/// AI-DLC: unit admin-shell · story US-CMP-custom-field-hardening
pub async fn save(
    author: DefinitionAuthor,
    id: Option<&str>,
    input: &DefinitionInput,
) -> laravel::Result<Result<String, Vec<DefinitionProblem>>> {
    if !author.root {
        return Ok(Err(vec![ROOT_ONLY]));
    }
    let entities = entities().await?;
    let tables: Vec<&str> = entities.iter().map(|entity| entity.table.as_str()).collect();
    let draft = match review_definition(input, &tables) {
        Ok(draft) => draft,
        Err(problems) => return Ok(Err(problems)),
    };
    let mut taken =
        db::table(DEFINITIONS).filter(col("type").eq(draft.entity.clone()) & col("code").eq(draft.code.clone()));
    if let Some(id) = id {
        taken = taken.filter(col("id").ne(id.to_string()));
    }
    if taken.exists().await? {
        return Ok(Err(vec![("code", "admin.custom_field.code_unique_per_type")]));
    }
    let id = match id {
        Some(id) => {
            if let Some(stored) = find(id).await? {
                let kind_changed =
                    FieldOption::parse(stored.option.as_deref().unwrap_or_default()) != Some(draft.option);
                let entity_changed = stored.entity != draft.entity;
                if (kind_changed || entity_changed) && has_values(id).await? {
                    let mut problems = Vec::new();
                    if entity_changed {
                        problems.push(("type", IN_USE));
                    }
                    if kind_changed {
                        problems.push(("option", IN_USE));
                    }
                    return Ok(Err(problems));
                }
            }
            update_row(id, &draft).await?;
            id.to_string()
        }
        None => insert_row(&draft).await?,
    };
    Ok(Ok(id))
}

/// Whether some record holds a value for definition `id`.
async fn has_values(id: &str) -> laravel::Result<bool> {
    db::table(VALUES)
        .filter(col("custom_field_id").eq(id.to_string()))
        .exists()
        .await
}

/// Inserts a new definition.
async fn insert_row(draft: &DefinitionDraft) -> laravel::Result<String> {
    let id = laravel::str::uuid7().to_string();
    let now = laravel::now();
    db::table(DEFINITIONS)
        .insert(values! {
            id: id.as_str(), type: draft.entity.as_str(), code: draft.code.as_str(), name: draft.name.as_str(),
            required: i32::from(draft.required), status: i32::from(draft.status), option: draft.option.as_str(),
            default: draft.default.as_str(), created_at: now.clone(), updated_at: now,
        })
        .await?;
    Ok(id)
}

/// Changes definition `id`.
async fn update_row(id: &str, draft: &DefinitionDraft) -> laravel::Result<()> {
    db::table(DEFINITIONS)
        .filter(col("id").eq(id.to_string()))
        .update(values! {
            type: draft.entity.as_str(), code: draft.code.as_str(), name: draft.name.as_str(),
            required: i32::from(draft.required), status: i32::from(draft.status), option: draft.option.as_str(),
            default: draft.default.as_str(), updated_at: laravel::now(),
        })
        .await?;
    Ok(())
}

/// Deletes the definitions `ids` and every value they hold, in one transaction; nothing outside the root store.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit admin-shell · story US-CMP-custom-field-hardening
pub async fn delete(author: DefinitionAuthor, ids: &[String]) -> laravel::Result<u64> {
    if ids.is_empty() || !author.root {
        return Ok(0);
    }
    db::transaction(async |_| {
        db::table(VALUES)
            .filter(col("custom_field_id").is_in(ids))
            .delete()
            .await?;
        db::table(DEFINITIONS).filter(col("id").is_in(ids)).delete().await
    })
    .await
}
