//! Pieces shared by the Roles, Permissions and Administrators screens (ADR-admin-shell-list-form-protocol): the
//! list state carried by the query string and by every form, the list headings, the redirect back to the saved
//! record's page, and the translation of refused fields.
// @aidlc-unit rbac
// @aidlc-story US-RBAC-003
// @aidlc-adr ADR-admin-shell-list-form-protocol

use laravel::validation::InvalidInput;
use serde::Serialize;

use crate::admin_shell::application::translator::Translator;
use crate::admin_shell::domain::list_query::{ListParams, ListQuery, ListSpec, SortDir};
use crate::admin_shell::infrastructure::models::AdminUser;
use crate::rbac::application::manage::Actor;
use crate::rbac::domain::forms::{FormProblem, FormRule};
use crate::rbac::domain::guard::GuardError;
use crate::rbac::domain::http_uri::MAX_ENTRIES;

/// List state a form posts back so the list stays where it was after the save.
#[laravel::input]
pub struct ListState {
    #[serde(default)]
    #[validate(max_length(200))]
    q: Option<String>,
    #[serde(default)]
    #[validate(max_length(50))]
    sort: Option<String>,
    #[serde(default)]
    #[validate(max_length(4))]
    dir: Option<String>,
    #[serde(default)]
    page: Option<u64>,
    #[serde(default)]
    per_page: Option<u64>,
}

/// The signed-in `user` as the author of a write on the Roles, Permissions or Administrators screen.
///
/// Changing who may do what is reserved to administrators: a staff member allowed on these screens reads them
/// only. Without this, write access to them grants any access (a permission `ANY::<admin>/*` given to oneself).
///
/// # Errors
///
/// `403` for anyone but an administrator (logged); the grants cannot be read.
///
/// AI-DLC: unit rbac · story US-RBAC-003
pub async fn writing_administrator(user: &AdminUser) -> laravel::Result<Actor> {
    let actor = Actor::of(user).await?;
    if !actor.administrator {
        tracing::info!(admin = %actor.id, "change to roles, permissions or administrators refused: not an administrator");
        return Err(laravel::abort(403));
    }
    Ok(actor)
}

/// Resolves posted list state against `spec`.
pub fn resolve_state(spec: &ListSpec, state: Option<&ListState>) -> ListQuery {
    let params = state.map_or_else(ListParams::default, |state| ListParams {
        q: state.q.as_deref(),
        sort: state.sort.as_deref(),
        dir: state.dir.as_deref(),
        page: state.page,
        per_page: state.per_page,
    });
    spec.resolve(&params)
}

/// The list state as the page carries it.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StateView {
    q: String,
    sort: &'static str,
    dir: SortDir,
    page: u64,
    per_page: u64,
}

impl From<&ListQuery> for StateView {
    /// State of a resolved query.
    fn from(query: &ListQuery) -> Self {
        Self {
            q: query.keyword.clone().unwrap_or_default(),
            sort: query.sort,
            dir: query.dir,
            page: query.page,
            per_page: query.per_page,
        }
    }
}

/// A column heading.
#[derive(Debug, Serialize)]
pub struct ColumnView {
    key: &'static str,
    label: String,
    sortable: bool,
}

/// Headings of `spec`, translated.
pub fn columns(spec: &ListSpec, labels: &Translator) -> Vec<ColumnView> {
    spec.columns
        .iter()
        .map(|column| ColumnView {
            key: column.key,
            label: labels.get(column.label, &[]),
            sortable: column.sortable,
        })
        .collect()
}

/// The search hint and the empty-list message of `spec` for `query`.
pub fn search_texts(spec: &ListSpec, query: &ListQuery, labels: &Translator) -> (String, String) {
    let searched = spec
        .search_columns()
        .map(|column| labels.get(column.label, &[]))
        .collect::<Vec<_>>()
        .join(", ");
    let hint = labels.get("admin.search.in", &[("columns", &searched)]);
    let empty = match &query.keyword {
        Some(keyword) => labels.get(
            "admin.search.no_result",
            &[("keyword", keyword), ("columns", &searched)],
        ),
        None => labels.get("admin.no_records", &[]),
    };
    (hint, empty)
}

/// Query-string pairs of the list in state `query`, editing `edit` when given.
pub fn list_pairs(query: &ListQuery, edit: Option<String>) -> Vec<(&'static str, String)> {
    let dir = match query.dir {
        SortDir::Asc => "asc",
        SortDir::Desc => "desc",
    };
    let mut pairs = vec![
        ("q", query.keyword.clone().unwrap_or_default()),
        ("sort", query.sort.to_string()),
        ("dir", dir.to_string()),
        ("page", query.page.to_string()),
        ("per_page", query.per_page.to_string()),
    ];
    if let Some(edit) = edit {
        pairs.push(("edit", edit));
    }
    pairs
}

/// `base?q=…&sort=…` with the values percent-encoded.
pub fn with_query(base: &str, pairs: &[(&'static str, String)]) -> String {
    let query = pairs
        .iter()
        .map(|(key, value)| format!("{key}={}", encode(value)))
        .collect::<Vec<_>>()
        .join("&");
    format!("{base}?{query}")
}

/// Percent-encodes a query-string value (RFC 3986 unreserved characters stay as they are).
fn encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Translated message of a guard refusal.
pub fn guard_message(error: GuardError, labels: &Translator) -> String {
    let key = match error {
        GuardError::BuiltInRole => "admin.rbac.guard.built_in_role",
        GuardError::OwnAccount => "admin.rbac.guard.own_account",
        GuardError::LastAdministrator => "admin.rbac.guard.last_administrator",
        GuardError::AdministratorOnly => "admin.rbac.guard.administrator_only",
        GuardError::OwnPassword => "admin.rbac.guard.own_password",
        GuardError::OwnEmail => "admin.rbac.guard.own_email",
    };
    labels.get(key, &[])
}

/// Translated message of a refused field.
pub fn rule_message(rule: &FormRule, labels: &Translator) -> String {
    match rule {
        FormRule::Empty => labels.get("admin.not_empty", &[]),
        FormRule::TooLong { max } => labels.get("admin.config.rule.too_long", &[("max", &max.to_string())]),
        FormRule::BadSlug => labels.get("admin.rbac.slug_rule", &[]),
        FormRule::Taken => labels.get("admin.rbac.taken", &[]),
        FormRule::BadHttpUri { entry } => labels.get("admin.rbac.bad_http_uri", &[("entry", entry)]),
        FormRule::MethodNeverGrants { entry } => labels.get("admin.rbac.method_never_grants", &[("entry", entry)]),
        FormRule::TooManyEntries => labels.get("admin.rbac.too_many_entries", &[("max", &MAX_ENTRIES.to_string())]),
        FormRule::Unknown => labels.get("admin.rbac.unknown_choice", &[]),
        FormRule::BadUsername => labels.get("admin.user.username_validate", &[]),
        FormRule::BadEmail => labels.get("admin.rbac.bad_email", &[]),
        FormRule::Password(message) => message.clone(),
        FormRule::Guard(error) => guard_message(*error, labels),
    }
}

/// Every refused field as validation errors (first message per field shown by the form).
pub fn field_errors(problems: &[FormProblem], labels: &Translator) -> InvalidInput {
    let mut errors = InvalidInput::new();
    for problem in problems {
        errors.add(problem.field, rule_message(&problem.rule, labels));
    }
    errors
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_values_are_percent_encoded() {
        assert_eq!(
            with_query("/a", &[("q", "café & co".into()), ("page", "2".into())]),
            "/a?q=caf%C3%A9%20%26%20co&page=2"
        );
    }

    #[test]
    fn the_list_state_round_trips_through_the_query_string() {
        let query = ListQuery {
            keyword: Some("ad".into()),
            sort: "name",
            dir: SortDir::Desc,
            page: 3,
            per_page: 20,
        };
        let pairs = list_pairs(&query, Some("7".into()));
        assert_eq!(
            with_query("/r", &pairs),
            "/r?q=ad&sort=name&dir=desc&page=3&per_page=20&edit=7"
        );
    }
}
