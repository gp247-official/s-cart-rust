//! Schema parity report: compares the live PostgreSQL schema with the S-Cart PHP schema snapshot
//! (ADR-compat-foundation-postgres-schema-parity, decision 8).
//!
//! The snapshot is embedded at build time, so the `gp247:schema-report` command works on any installed site.
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-postgres-schema-parity
// @aidlc-story US-CLI-005
// @aidlc-adr ADR-system-cli-command-output-envelope

use std::collections::BTreeMap;
use std::fmt;

use laravel::console::{Console, command};
use laravel::db;
use serde::Deserialize;
use serde_json::json;

use crate::system_cli::{CommandReport, ErrorCode, OutputFormat, Precondition, run_reported};

/// The `gp247_*` schema differs from S-Cart PHP.
///
/// AI-DLC: unit system-cli · story US-CLI-005
pub const SCHEMA_DRIFT: ErrorCode = ErrorCode::new("schema_drift");

/// Schema of a fresh S-Cart PHP install on MySQL 8.4 (`gp247:install` replay; commits listed in the file).
const PHP_SNAPSHOT: &str = include_str!("../../../resources/schema/php_schema.json");
/// Only GP247 tables are compared; Laravel's own tables (users, cache, jobs, sessions...) belong to the framework.
pub const TABLE_PREFIX: &str = "gp247_";
/// Tables only S-Cart Rust has (D5: S-Cart PHP keeps this state in `gp247_admin_config` because shared hosts
/// cannot add migrations); never reported as drift. Each entry names the ADR that created it.
pub const RUST_ONLY_TABLES: [&str; 6] = [
    // ADR-plugin-manager-extension-state-storage
    "gp247_admin_extension",
    "gp247_admin_extension_key",
    "gp247_admin_extension_log",
    // ADR-plugin-manager-service-registration-and-health
    "gp247_admin_extension_service",
    // ADR-shop-admin-order-status-durable-workflow: side effects of order status changes (the framework lists
    // workflow runs only from the command line).
    "gp247_shop_order_effect",
    // ADR-compat-foundation-api-token-model: S-Cart PHP keeps access tokens in the table of Laravel Sanctum.
    "gp247_api_access_token",
];
/// Tables of S-Cart PHP plugins that ship bundled in the binary: the snapshot is a fresh install of the PHP core,
/// which has no plugin, so these are not drift. Their columns mirror the PHP plugin and are checked by the plugin's
/// own tests (ADR-plugin-manager-bundled-product-rating).
pub const BUNDLED_PLUGIN_TABLES: [&str; 3] = [
    "gp247_product_review",
    "gp247_product_review_image",
    "gp247_product_review_log",
];
/// Indexes only S-Cart Rust adds to PHP tables (PostgreSQL needs them where MySQL does not); never reported as drift.
/// Each entry names the ADR that created it.
pub const RUST_ONLY_INDEXES: [&str; 5] = [
    // ADR-storefront-product-search-index: `LIKE 'x%'` on terms under any database collation.
    "gp247_shop_search_term_term_pattern_index",
    // ADR-storefront-customer-cart-mirror: one saved cart per customer, list and store.
    "gp247_shop_shoppingcart_owner_unique",
    // ADR-storefront-place-order-web: the lines and history of one order.
    "gp247_shop_order_detail_order_id_index",
    "gp247_shop_order_history_order_id_index",
    // ADR-shop-admin-order-screen-composition: the newest orders of the admin list.
    "gp247_shop_order_created_at_index",
];
/// PostgreSQL truncates identifiers to 63 bytes; MySQL allows 64.
const PG_IDENT_MAX: usize = 63;
/// Normalized default of identity (auto-increment) columns.
pub const AUTO_DEFAULT: &str = "<auto>";
/// Normalized name of a primary key (MySQL `PRIMARY`, PostgreSQL `<table>_pkey`).
const PRIMARY_NAME: &str = "PRIMARY";

/// One column with a normalized PostgreSQL type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnSchema {
    /// Column name.
    pub name: String,
    /// Normalized type, e.g. `varchar(36)`, `numeric(15,2)`, `timestamp(0)`.
    pub data_type: String,
    /// Whether NULL is allowed.
    pub nullable: bool,
    /// Normalized default (`<auto>` for identity columns).
    pub default: Option<String>,
}

/// One index; descending columns carry a ` desc` suffix (` nulls first` when NULLs sort first).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexSchema {
    /// Index name (`PRIMARY` for the primary key).
    pub name: String,
    /// Whether the index is unique.
    pub unique: bool,
    /// Indexed columns in order.
    pub columns: Vec<String>,
}

/// Columns and indexes of one table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableSchema {
    /// Table name.
    pub name: String,
    /// Columns.
    pub columns: Vec<ColumnSchema>,
    /// Indexes, including the primary key.
    pub indexes: Vec<IndexSchema>,
}

/// One difference between the PHP schema and the database.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct SchemaDiff {
    /// Table concerned.
    pub table: String,
    /// What differs.
    pub detail: String,
}

impl fmt::Display for SchemaDiff {
    /// Writes `table: detail`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.table, self.detail)
    }
}

/// Snapshot file layout.
#[derive(Deserialize)]
struct Snapshot {
    tables: Vec<SnapshotTable>,
}

/// Snapshot table.
#[derive(Deserialize)]
struct SnapshotTable {
    name: String,
    columns: Vec<SnapshotColumn>,
    indexes: Vec<SnapshotIndex>,
}

/// Snapshot column (MySQL `COLUMN_TYPE`).
#[derive(Deserialize)]
struct SnapshotColumn {
    name: String,
    #[serde(rename = "type")]
    mysql_type: String,
    nullable: bool,
    default: Option<String>,
    auto_increment: bool,
}

/// Snapshot index.
#[derive(Deserialize)]
struct SnapshotIndex {
    name: String,
    unique: bool,
    primary: bool,
    columns: Vec<String>,
}

/// Maps a MySQL column type to the PostgreSQL type the migrations use.
///
/// `tinyint` becomes `smallint`, legacy UUID `char(36)` becomes `varchar(36)`, every text size becomes `text`,
/// `enum` becomes `varchar(255)` with a CHECK constraint (ADR-compat-foundation-postgres-schema-parity).
pub fn pg_type_for(mysql: &str) -> String {
    let t = mysql.to_ascii_lowercase();
    if t.starts_with("enum(") {
        return "varchar(255)".into();
    }
    let base = t.split('(').next().unwrap_or_default().replace(" unsigned", "");
    let args = t
        .split_once('(')
        .and_then(|(_, rest)| rest.split_once(')'))
        .map(|(a, _)| a.to_string());
    match (base.trim(), args.as_deref()) {
        ("int" | "integer", _) => "integer".into(),
        ("bigint", _) => "bigint".into(),
        ("smallint" | "tinyint", _) => "smallint".into(),
        ("decimal", Some(a)) => format!("numeric({a})"),
        ("text" | "mediumtext" | "longtext", _) => "text".into(),
        ("timestamp" | "datetime", _) => "timestamp(0)".into(),
        ("date", _) => "date".into(),
        ("varchar", Some(a)) => format!("varchar({a})"),
        ("char", Some("36")) => "varchar(36)".into(),
        ("char", Some(a)) => format!("char({a})"),
        _ => format!("unmapped:{t}"),
    }
}

/// Expected PostgreSQL schema of every `gp247_*` table, derived from the embedded PHP snapshot.
pub fn expected_schema() -> Vec<TableSchema> {
    let snapshot: Snapshot = serde_json::from_str(PHP_SNAPSHOT).expect("embedded PHP schema snapshot is valid JSON");
    snapshot
        .tables
        .into_iter()
        .filter(|t| t.name.starts_with(TABLE_PREFIX))
        .map(|t| TableSchema {
            columns: t
                .columns
                .into_iter()
                .map(|c| ColumnSchema {
                    data_type: pg_type_for(&c.mysql_type),
                    default: if c.auto_increment {
                        Some(AUTO_DEFAULT.into())
                    } else {
                        c.default
                    },
                    name: c.name,
                    nullable: c.nullable,
                })
                .collect(),
            indexes: t
                .indexes
                .into_iter()
                .map(|i| IndexSchema {
                    name: if i.primary {
                        PRIMARY_NAME.into()
                    } else {
                        truncate_ident(&i.name)
                    },
                    unique: i.unique,
                    columns: i.columns,
                })
                .collect(),
            name: t.name,
        })
        .collect()
}

/// Truncates an identifier the way PostgreSQL does.
fn truncate_ident(name: &str) -> String {
    name.chars().take(PG_IDENT_MAX).collect()
}

/// Normalizes a PostgreSQL `column_default` expression: drops casts and quotes, maps sequences to `<auto>`.
pub fn normalize_pg_default(raw: Option<&str>) -> Option<String> {
    let mut value = raw?.trim().to_string();
    if value.starts_with("nextval(") {
        return Some(AUTO_DEFAULT.into());
    }
    while let Some(pos) = value.rfind("::") {
        let cast = &value[pos + 2..];
        if !cast.chars().all(|c| c.is_ascii_alphanumeric() || " ()_,".contains(c)) {
            break;
        }
        value.truncate(pos);
    }
    if value.len() >= 2 && value.starts_with('(') && value.ends_with(')') {
        value = value[1..value.len() - 1].to_string();
    }
    if value.len() >= 2 && value.starts_with('\'') && value.ends_with('\'') {
        value = value[1..value.len() - 1].replace("''", "'");
    }
    Some(value)
}

/// Lists every difference between `expected` and `actual`, sorted by table then detail.
pub fn compare(expected: &[TableSchema], actual: &[TableSchema]) -> Vec<SchemaDiff> {
    let actual_by_name: BTreeMap<&str, &TableSchema> = actual.iter().map(|t| (t.name.as_str(), t)).collect();
    let expected_names: Vec<&str> = expected.iter().map(|t| t.name.as_str()).collect();
    let mut diffs = Vec::new();
    for table in expected {
        match actual_by_name.get(table.name.as_str()) {
            None => diffs.push(diff(&table.name, "table missing".into())),
            Some(found) => {
                compare_columns(table, found, &mut diffs);
                compare_indexes(table, found, &mut diffs);
            }
        }
    }
    let unexpected = |t: &&TableSchema| {
        !expected_names.contains(&t.name.as_str())
            && !RUST_ONLY_TABLES.contains(&t.name.as_str())
            && !BUNDLED_PLUGIN_TABLES.contains(&t.name.as_str())
    };
    for table in actual.iter().filter(unexpected) {
        diffs.push(diff(&table.name, "table not in the PHP schema".into()));
    }
    diffs.sort();
    diffs
}

/// Builds a [`SchemaDiff`].
fn diff(table: &str, detail: String) -> SchemaDiff {
    SchemaDiff {
        table: table.to_string(),
        detail,
    }
}

/// Compares columns by name: presence, type, nullability and default.
fn compare_columns(expected: &TableSchema, actual: &TableSchema, diffs: &mut Vec<SchemaDiff>) {
    let actual_cols: BTreeMap<&str, &ColumnSchema> = actual.columns.iter().map(|c| (c.name.as_str(), c)).collect();
    for col in &expected.columns {
        let Some(found) = actual_cols.get(col.name.as_str()) else {
            diffs.push(diff(&expected.name, format!("column {} missing", col.name)));
            continue;
        };
        if found.data_type != col.data_type {
            diffs.push(diff(
                &expected.name,
                format!("column {} type {} (PHP {})", col.name, found.data_type, col.data_type),
            ));
        }
        if found.nullable != col.nullable {
            diffs.push(diff(
                &expected.name,
                format!("column {} nullable {} (PHP {})", col.name, found.nullable, col.nullable),
            ));
        }
        if found.default != col.default {
            diffs.push(diff(
                &expected.name,
                format!(
                    "column {} default {:?} (PHP {:?})",
                    col.name, found.default, col.default
                ),
            ));
        }
    }
    for col in actual
        .columns
        .iter()
        .filter(|c| !expected.columns.iter().any(|e| e.name == c.name))
    {
        diffs.push(diff(
            &expected.name,
            format!("column {} not in the PHP schema", col.name),
        ));
    }
}

/// Compares indexes by name: presence, uniqueness and column list.
fn compare_indexes(expected: &TableSchema, actual: &TableSchema, diffs: &mut Vec<SchemaDiff>) {
    let actual_idx: BTreeMap<&str, &IndexSchema> = actual.indexes.iter().map(|i| (i.name.as_str(), i)).collect();
    for idx in &expected.indexes {
        match actual_idx.get(idx.name.as_str()) {
            None => diffs.push(diff(&expected.name, format!("index {} missing", idx.name))),
            Some(found) if found.unique != idx.unique || found.columns != idx.columns => diffs.push(diff(
                &expected.name,
                format!(
                    "index {} is {:?} unique={} (PHP {:?} unique={})",
                    idx.name, found.columns, found.unique, idx.columns, idx.unique
                ),
            )),
            Some(_) => {}
        }
    }
    for idx in actual
        .indexes
        .iter()
        .filter(|i| !expected.indexes.iter().any(|e| e.name == i.name))
        .filter(|i| !RUST_ONLY_INDEXES.contains(&i.name.as_str()))
    {
        diffs.push(diff(
            &expected.name,
            format!("index {} not in the PHP schema", idx.name),
        ));
    }
}

/// Column row from `information_schema.columns`.
#[derive(Debug, db::FromRow)]
struct ColumnRow {
    table_name: String,
    column_name: String,
    data_type: String,
    char_len: Option<i32>,
    num_precision: Option<i32>,
    num_scale: Option<i32>,
    time_precision: Option<i32>,
    is_nullable: String,
    column_default: Option<String>,
}

/// Index row from `pg_index`.
#[derive(Debug, db::FromRow)]
struct IndexRow {
    table_name: String,
    index_name: String,
    is_unique: bool,
    is_primary: bool,
    columns: String,
}

/// Normalizes an `information_schema` type to the notation of [`pg_type_for`].
fn normalize_pg_type(row: &ColumnRow) -> String {
    let len = |n: Option<i32>| n.map_or(String::new(), |n| format!("({n})"));
    match row.data_type.as_str() {
        "character varying" => format!("varchar{}", len(row.char_len)),
        "character" => format!("char{}", len(row.char_len)),
        "numeric" => match (row.num_precision, row.num_scale) {
            (Some(p), Some(s)) => format!("numeric({p},{s})"),
            _ => "numeric".into(),
        },
        "timestamp without time zone" => format!("timestamp{}", len(row.time_precision)),
        other => other.to_string(),
    }
}

/// Reads the live schema of every `gp247_*` table in the current schema of the default connection.
///
/// Errors: database errors.
pub async fn actual_schema() -> laravel::Result<Vec<TableSchema>> {
    let columns: Vec<ColumnRow> = db::query!(
        "SELECT table_name::text AS table_name, column_name::text AS column_name, data_type::text AS data_type,
                character_maximum_length::int4 AS char_len, numeric_precision::int4 AS num_precision,
                numeric_scale::int4 AS num_scale, datetime_precision::int4 AS time_precision,
                is_nullable::text AS is_nullable, column_default::text AS column_default
         FROM information_schema.columns
         WHERE table_schema = current_schema() AND left(table_name::text, 6) = 'gp247_'
         ORDER BY table_name, ordinal_position"
    )
    .select_as()
    .await?;
    let indexes: Vec<IndexRow> = db::query!(
        "SELECT t.relname::text AS table_name, i.relname::text AS index_name, ix.indisunique AS is_unique,
                ix.indisprimary AS is_primary,
                array_to_string(ARRAY(
                    SELECT pg_get_indexdef(ix.indexrelid, k + 1, true)
                           || CASE WHEN ix.indoption[k] & 1 = 1 THEN ' desc' ELSE '' END
                           || CASE WHEN ix.indoption[k] & 2 = 2 THEN ' nulls first' ELSE '' END
                    FROM generate_series(0, ix.indnkeyatts - 1) AS k ORDER BY k
                ), ',') AS columns
         FROM pg_index ix
         JOIN pg_class t ON t.oid = ix.indrelid
         JOIN pg_class i ON i.oid = ix.indexrelid
         JOIN pg_namespace n ON n.oid = t.relnamespace
         WHERE n.nspname = current_schema() AND left(t.relname::text, 6) = 'gp247_'"
    )
    .select_as()
    .await?;
    Ok(assemble(columns, indexes))
}

/// Groups column and index rows into tables.
fn assemble(columns: Vec<ColumnRow>, indexes: Vec<IndexRow>) -> Vec<TableSchema> {
    let mut tables: BTreeMap<String, TableSchema> = BTreeMap::new();
    for row in columns {
        let column = ColumnSchema {
            data_type: normalize_pg_type(&row),
            nullable: row.is_nullable == "YES",
            default: normalize_pg_default(row.column_default.as_deref()),
            name: row.column_name,
        };
        table_entry(&mut tables, row.table_name).columns.push(column);
    }
    for row in indexes {
        let index = IndexSchema {
            name: if row.is_primary {
                PRIMARY_NAME.into()
            } else {
                row.index_name
            },
            unique: row.is_unique,
            columns: row
                .columns
                .split(',')
                .map(|c| c.trim().trim_matches('"').to_string())
                .collect(),
        };
        table_entry(&mut tables, row.table_name).indexes.push(index);
    }
    tables.into_values().collect()
}

/// Returns the table entry, creating it when absent.
fn table_entry(tables: &mut BTreeMap<String, TableSchema>, name: String) -> &mut TableSchema {
    tables.entry(name.clone()).or_insert_with(|| TableSchema {
        name,
        columns: Vec::new(),
        indexes: Vec::new(),
    })
}

/// Compare the database schema with the S-Cart PHP schema and list every difference.
///
/// Exits with status 1 when a `gp247_*` table, column, type, default or index differs.
#[command("gp247:schema-report")]
pub async fn schema_report(#[command(flatten)] format: OutputFormat, console: &mut Console) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:schema-report", format);
    run_reported(console, &mut report, async |console, report| {
        if let Some(code) = report.require(console, Precondition::Database).await {
            return Ok(code);
        }
        let diffs = compare(&expected_schema(), &actual_schema().await?);
        let differences: Vec<String> = diffs.iter().map(ToString::to_string).collect();
        if differences.is_empty() {
            return Ok(report.success(console, json!({ "differences": [] }), |console| {
                console.success("The gp247_* schema matches S-Cart PHP.");
            }));
        }
        if !report.is_json() {
            for difference in &differences {
                console.error(difference);
            }
        }
        let message = format!("{} difference(s) with the S-Cart PHP schema.", differences.len());
        Ok(report.failure(console, SCHEMA_DRIFT, &message, json!({ "differences": differences })))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn column(name: &str, data_type: &str, nullable: bool, default: Option<&str>) -> ColumnSchema {
        ColumnSchema {
            name: name.into(),
            data_type: data_type.into(),
            nullable,
            default: default.map(Into::into),
        }
    }

    fn table(name: &str, columns: Vec<ColumnSchema>, indexes: Vec<IndexSchema>) -> TableSchema {
        TableSchema {
            name: name.into(),
            columns,
            indexes,
        }
    }

    fn index(name: &str, unique: bool, columns: &[&str]) -> IndexSchema {
        IndexSchema {
            name: name.into(),
            unique,
            columns: columns.iter().map(|c| c.to_string()).collect(),
        }
    }

    #[test]
    fn maps_every_mysql_type_used_by_s_cart() {
        for (mysql, pg) in [
            ("int unsigned", "integer"),
            ("bigint unsigned", "bigint"),
            ("tinyint(1)", "smallint"),
            ("smallint unsigned", "smallint"),
            ("decimal(15,2)", "numeric(15,2)"),
            ("decimal(16,6)", "numeric(16,6)"),
            ("mediumtext", "text"),
            ("longtext", "text"),
            ("datetime", "timestamp(0)"),
            ("timestamp", "timestamp(0)"),
            ("date", "date"),
            ("char(36)", "varchar(36)"),
            ("char(64)", "char(64)"),
            ("varchar(191)", "varchar(191)"),
            ("enum('payment','refund')", "varchar(255)"),
        ] {
            assert_eq!(pg_type_for(mysql), pg, "{mysql}");
        }
        assert!(pg_type_for("geometry").starts_with("unmapped:"));
    }

    #[test]
    fn the_embedded_snapshot_covers_only_gp247_tables_with_mapped_types() {
        let schema = expected_schema();
        assert!(
            schema.len() > 80,
            "expected the full S-Cart schema, got {} tables",
            schema.len()
        );
        assert!(schema.iter().all(|t| t.name.starts_with(TABLE_PREFIX)));
        let unmapped: Vec<_> = schema
            .iter()
            .flat_map(|t| &t.columns)
            .filter(|c| c.data_type.starts_with("unmapped:"))
            .collect();
        assert!(unmapped.is_empty(), "{unmapped:?}");
        let long = schema
            .iter()
            .flat_map(|t| &t.indexes)
            .map(|i| i.name.len())
            .max()
            .unwrap();
        assert!(long <= 63);
    }

    #[test]
    fn normalizes_postgres_defaults() {
        assert_eq!(normalize_pg_default(None), None);
        assert_eq!(
            normalize_pg_default(Some("nextval('t_id_seq'::regclass)")).as_deref(),
            Some(AUTO_DEFAULT)
        );
        assert_eq!(
            normalize_pg_default(Some("'VN'::character varying")).as_deref(),
            Some("VN")
        );
        assert_eq!(normalize_pg_default(Some("''::character varying")).as_deref(), Some(""));
        assert_eq!(normalize_pg_default(Some("'it''s'::text")).as_deref(), Some("it's"));
        assert_eq!(normalize_pg_default(Some("0.00")).as_deref(), Some("0.00"));
        assert_eq!(normalize_pg_default(Some("'-1'::integer")).as_deref(), Some("-1"));
        assert_eq!(normalize_pg_default(Some("(-1)")).as_deref(), Some("-1"));
        assert_eq!(
            normalize_pg_default(Some("CURRENT_TIMESTAMP")).as_deref(),
            Some("CURRENT_TIMESTAMP")
        );
    }

    #[test]
    fn an_identical_schema_has_no_difference() {
        let t = table(
            "gp247_x",
            vec![column("id", "integer", false, Some(AUTO_DEFAULT))],
            vec![index("PRIMARY", true, &["id"])],
        );
        assert!(compare(std::slice::from_ref(&t), std::slice::from_ref(&t)).is_empty());
    }

    #[test]
    fn rust_only_tables_are_not_reported_as_drift() {
        let actual: Vec<TableSchema> = RUST_ONLY_TABLES
            .iter()
            .chain(BUNDLED_PLUGIN_TABLES.iter())
            .map(|name| table(name, vec![], vec![]))
            .collect();
        assert!(compare(&[], &actual).is_empty());
    }

    #[test]
    fn reports_missing_extra_and_changed_tables_columns_and_indexes() {
        let expected = vec![
            table(
                "gp247_a",
                vec![
                    column("id", "varchar(36)", false, None),
                    column("price", "numeric(15,2)", false, Some("0.00")),
                ],
                vec![
                    index("PRIMARY", true, &["id"]),
                    index("gp247_a_price_index", false, &["price"]),
                ],
            ),
            table("gp247_gone", vec![], vec![]),
        ];
        let actual = vec![
            table(
                "gp247_a",
                vec![
                    column("id", "integer", true, Some("0")),
                    column("extra", "text", true, None),
                ],
                vec![
                    index("PRIMARY", false, &["id"]),
                    index("gp247_a_extra_index", false, &["extra"]),
                ],
            ),
            table("gp247_new", vec![], vec![]),
        ];
        let details: Vec<String> = compare(&expected, &actual).iter().map(ToString::to_string).collect();
        for expected_detail in [
            "gp247_a: column id type integer (PHP varchar(36))",
            "gp247_a: column id nullable true (PHP false)",
            "gp247_a: column id default Some(\"0\") (PHP None)",
            "gp247_a: column price missing",
            "gp247_a: column extra not in the PHP schema",
            "gp247_a: index gp247_a_price_index missing",
            "gp247_a: index gp247_a_extra_index not in the PHP schema",
            "gp247_gone: table missing",
            "gp247_new: table not in the PHP schema",
        ] {
            assert!(
                details.iter().any(|d| d == expected_detail),
                "missing {expected_detail:?} in {details:#?}"
            );
        }
        assert!(details.iter().any(|d| d.starts_with("gp247_a: index PRIMARY is")));
    }

    #[test]
    fn assembles_rows_into_tables_with_normalized_types() {
        let row =
            |table: &str, name: &str, ty: &str, len: Option<i32>, p: Option<i32>, s: Option<i32>, tp: Option<i32>| {
                ColumnRow {
                    table_name: table.into(),
                    column_name: name.into(),
                    data_type: ty.into(),
                    char_len: len,
                    num_precision: p,
                    num_scale: s,
                    time_precision: tp,
                    is_nullable: "NO".into(),
                    column_default: None,
                }
            };
        let tables = assemble(
            vec![
                row("gp247_t", "id", "character varying", Some(36), None, None, None),
                row("gp247_t", "code", "character", Some(64), None, None, None),
                row("gp247_t", "rate", "numeric", None, Some(16), Some(6), None),
                row(
                    "gp247_t",
                    "at",
                    "timestamp without time zone",
                    None,
                    None,
                    None,
                    Some(0),
                ),
                row("gp247_t", "n", "numeric", None, None, None, None),
                row("gp247_t", "body", "text", None, None, None, None),
            ],
            vec![
                IndexRow {
                    table_name: "gp247_t".into(),
                    index_name: "gp247_t_pkey".into(),
                    is_unique: true,
                    is_primary: true,
                    columns: "id".into(),
                },
                IndexRow {
                    table_name: "gp247_t".into(),
                    index_name: "gp247_t_listing".into(),
                    is_unique: false,
                    is_primary: false,
                    columns: "\"code\",at desc".into(),
                },
            ],
        );
        let t = &tables[0];
        let types: Vec<&str> = t.columns.iter().map(|c| c.data_type.as_str()).collect();
        assert_eq!(
            types,
            [
                "varchar(36)",
                "char(64)",
                "numeric(16,6)",
                "timestamp(0)",
                "numeric",
                "text"
            ]
        );
        assert_eq!(t.indexes[0], index("PRIMARY", true, &["id"]));
        assert_eq!(t.indexes[1].columns, ["code", "at desc"]);
        assert!(!t.columns[0].nullable);
    }
}
