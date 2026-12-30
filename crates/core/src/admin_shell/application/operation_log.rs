//! The operation log (`gp247_admin_log`, S-Cart PHP `LogOperation` and `AdminLogList`): writing a row, the list of the
//! screen, deleting chosen rows and removing the old ones.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-livewire-operation-log
// @aidlc-adr ADR-admin-shell-operation-log-middleware

use laravel::db::{self, col, values};
use laravel::pagination::Paginator;
use laravel::time::ZonedDateTime;
use serde_json::{Map, Value};

use super::registry::AdminRegistry;
use crate::admin_shell::domain::config_form::FieldKind;
use crate::admin_shell::domain::custom_field::FieldOption;
use crate::admin_shell::domain::list_query::{ListColumn, ListQuery, ListSpec, SortDir};
use crate::admin_shell::domain::operation_log::{MAX_TEXT, MIN_KEEP_DAYS, SecretNames, clean_text, has_field};
use crate::plugin_manager::application::lifecycle::ExtensionLifecycle;
use crate::plugin_manager::domain::manifest::FieldDecl;

/// Table of the rows.
const TABLE: &str = "gp247_admin_log";
/// The same table joined with the accounts.
const LOG: &str = "gp247_admin_log as l";
/// Rows removed per statement, so a long backlog never holds one long lock.
pub const PRUNE_BATCH: i64 = 5_000;
/// Field of the configuration forms holding the settings by name.
const SETTINGS_FIELD: &str = "values";
/// Field of the record forms holding the custom fields by code.
const CUSTOM_FIELDS_FIELD: &str = "custom_fields";

/// What the list allows, newest first. The user is searched by name through the joined account.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-livewire-operation-log
pub const LIST: ListSpec = ListSpec {
    columns: &[
        ListColumn {
            key: "created_at",
            label: "admin.log.created_at",
            sortable: true,
            searchable: false,
        },
        ListColumn {
            key: "username",
            label: "admin.log.user",
            sortable: true,
            searchable: true,
        },
        ListColumn {
            key: "method",
            label: "admin.log.method",
            sortable: true,
            searchable: false,
        },
        ListColumn {
            key: "path",
            label: "admin.log.path",
            sortable: true,
            searchable: true,
        },
        ListColumn {
            key: "ip",
            label: "admin.log.ip",
            sortable: true,
            searchable: true,
        },
    ],
    default_sort: "created_at",
    default_dir: SortDir::Desc,
};

/// A write to record.
#[derive(Debug, Clone)]
pub struct Entry {
    /// Administrator who asked.
    pub user_id: String,
    /// HTTP method.
    pub method: String,
    /// Path, its secrets already masked.
    pub path: String,
    /// Address of the client.
    pub ip: String,
    /// Browser of the client.
    pub user_agent: String,
    /// Content made by [`crate::admin_shell::domain::operation_log::row_input`].
    pub input: String,
}

/// A row as the screen shows it.
#[derive(Debug, Clone, db::FromRow)]
pub struct LogRow {
    /// Row id.
    pub id: i64,
    /// Administrator who asked.
    pub user_id: String,
    /// Name of that administrator; `None` once the account is gone.
    pub username: Option<String>,
    /// HTTP method.
    pub method: String,
    /// Path.
    pub path: String,
    /// Address of the client.
    pub ip: String,
    /// Browser of the client.
    pub user_agent: Option<String>,
    /// Result and submitted fields, as JSON.
    pub input: String,
    /// When (`YYYY-MM-DD HH:MM:SS`).
    pub created_at: String,
}

/// The names of the secrets among the submitted `fields`: the built-in ones, the ones `extra` adds, the settings that
/// configuration forms and installed plugins declare as secrets or that are stored encrypted, and the custom fields
/// holding passwords.
///
/// # Errors
///
/// The registry, the running plugins or the database cannot be read.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-livewire-operation-log
pub async fn secret_names(extra: &str, fields: &Map<String, Value>) -> laravel::Result<SecretNames> {
    let registry = laravel::resolve::<AdminRegistry>().await?;
    let mut declared: Vec<String> = registry
        .config_forms()
        .iter()
        .flat_map(|form| form.fields())
        .filter(|field| field.kind == FieldKind::Secret)
        .map(|field| field.key.clone())
        .collect();
    let plugins = laravel::resolve::<ExtensionLifecycle>().await?.active().current().await;
    for plugin in plugins.all() {
        let fields = plugin.manifest.admin.config.iter().flat_map(|section| &section.fields);
        let secrets = fields.filter(|field| field.kind == FieldDecl::Secret);
        declared.extend(secrets.map(|field| format!("{}_{}", plugin.key, field.param)));
    }
    // WHY only then: these forms alone post such fields, and most writes need no further query.
    if has_field(fields, SETTINGS_FIELD) {
        let stored = db::table("gp247_admin_config").filter(col("security").eq(1));
        declared.extend(stored.distinct().pluck::<String>("key").await?);
    }
    if has_field(fields, CUSTOM_FIELDS_FIELD) {
        let passwords = db::table("gp247_admin_custom_field").filter(col("option").eq(FieldOption::Password.as_str()));
        declared.extend(passwords.distinct().pluck::<String>("code").await?);
    }
    Ok(SecretNames::new(extra, declared.iter().map(String::as_str)))
}

/// Writes a row. A failure is reported and nothing else: the write it describes has already happened.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-livewire-operation-log
pub async fn record(entry: Entry) {
    let now = laravel::now();
    // WHY a transaction: inside one of the caller's, it is a savepoint, so a failed row does not undo the caller's work.
    let written = db::transaction(async |_| {
        db::table(TABLE)
            .insert(values! {
                user_id: entry.user_id.as_str(),
                path: clean_text(&entry.path, MAX_TEXT),
                method: entry.method.as_str(),
                ip: clean_text(&entry.ip, MAX_TEXT),
                user_agent: clean_text(&entry.user_agent, MAX_TEXT),
                input: entry.input.as_str(),
                created_at: now.clone(),
                updated_at: now,
            })
            .await
    })
    .await;
    if let Err(error) = written {
        tracing::error!(%error, admin = %entry.user_id, method = %entry.method, "operation log row not written");
    }
}

/// Column of the joined tables behind the list column `key`; both tables have a `created_at`.
fn column(key: &str) -> &'static str {
    match key {
        "username" => "u.username",
        "method" => "l.method",
        "path" => "l.path",
        "ip" => "l.ip",
        _ => "l.created_at",
    }
}

/// One page of the list; the keyword is searched in the name, the path and the address.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-livewire-operation-log
pub async fn list(query: &ListQuery) -> laravel::Result<Paginator<LogRow>> {
    let sort = col(column(query.sort));
    let (order, newest) = match query.dir {
        SortDir::Asc => (sort.asc(), col("l.id").asc()),
        SortDir::Desc => (sort.desc(), col("l.id").desc()),
    };
    let searched = LIST
        .search_columns()
        .map(|searched| col(column(searched.key)).contains_if_some(&query.keyword));
    db::table(LOG)
        .left_join("gp247_admin_user as u", col("u.id").eq(col("l.user_id")))
        .select([
            "l.id",
            "l.user_id",
            "u.username",
            "l.method",
            "l.path",
            "l.ip",
            "l.user_agent",
            "l.input",
        ])
        .add_select([db::raw!("COALESCE(to_char(l.created_at, 'YYYY-MM-DD HH24:MI:SS'), '')").alias("created_at")])
        .filter(db::any_present(searched))
        .order_by(order)
        .order_by(newest)
        .paginate::<LogRow>(query.per_page)
        .page(query.page)
        .await
}

/// Deletes the rows `ids`. Returns how many there were.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-livewire-operation-log
pub async fn delete(ids: &[i64]) -> laravel::Result<u64> {
    db::table(TABLE).filter(col("id").is_in(ids)).delete().await
}

/// Removes the rows older than `days` days (never fewer than 90), in batches. Returns how many.
///
/// # Errors
///
/// Database failures; the batches already removed stay removed.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-livewire-operation-log
pub async fn prune(now: &ZonedDateTime, days: u32) -> laravel::Result<u64> {
    let days = i32::try_from(days.max(MIN_KEEP_DAYS)).unwrap_or(i32::MAX);
    let now = now.timestamp().as_second();
    let mut removed = 0;
    loop {
        let batch: u64 = db::query!(
            "DELETE FROM gp247_admin_log WHERE id IN (
                SELECT id FROM gp247_admin_log
                WHERE created_at < (to_timestamp({now}) AT TIME ZONE 'UTC') - make_interval(days => {days})
                ORDER BY created_at LIMIT {PRUNE_BATCH}
             )"
        )
        .delete()
        .await?;
        removed += batch;
        if batch < PRUNE_BATCH.unsigned_abs() {
            return Ok(removed);
        }
    }
}
