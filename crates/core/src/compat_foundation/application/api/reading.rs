//! Reads the records of a [`Resource`]: the page asked for in one query, their texts in another, then whatever the crate
//! adds, so that the number of queries does not grow with the page.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-v2-contract
// @aidlc-story US-CMP-api-v2-query-parameters
// @aidlc-story US-CMP-api-admin-store-scope
// @aidlc-adr ADR-compat-foundation-api-resource-contract

use std::collections::HashMap;

use laravel::db::{self, Decode, Row, col};
use laravel::numeric::Decimal;
use laravel::time::ToSpan;
use laravel::time::civil::{Date, DateTime};
use serde_json::{Map, Value, json};

use super::changes::{ChangeMark, Changes};
use super::query::{ApiQuery, FilterValue};
use super::resource::{Kind, Resource, Selection, Source, Test, Texts, View};
use crate::api_sync::application::clock::stamp;
use crate::api_sync::application::config::EventLogConfig;
use crate::kernel::{Locale, StoreId};

/// Column of the time a row changed.
const CHANGED: &str = "updated_at";

/// One request reading a resource.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-v2-contract
#[derive(Debug, Clone)]
pub struct Reader {
    /// Store the domain belongs to.
    pub store: StoreId,
    /// Store an administrator is kept to; `None` when they work on every store, and for visitors.
    pub only_store: Option<StoreId>,
    /// The customer who reads what is theirs.
    pub customer: Option<String>,
    /// Language of the store.
    pub site_locale: Locale,
    /// Language of the texts: the one asked for when the site has it, else the store's.
    pub locale: Locale,
    /// Who reads, and whether one record.
    pub view: View,
    /// What is asked for.
    pub query: ApiQuery,
}

impl Reader {
    /// Rows of `resource` an administrator may read.
    pub fn scoped(&self, resource: &Resource) -> db::Builder {
        let rows = db::table(resource.table);
        match &self.only_store {
            Some(store) => rows.filter(col("store_id").eq(store.as_str())),
            None => rows,
        }
    }

    /// Rows of `resource` that are switched on in the store of the domain.
    pub fn active(&self, resource: &Resource) -> db::Builder {
        db::table(resource.table)
            .filter(col("store_id").eq(self.store.as_str()))
            .filter(col("status").eq(1))
    }
}

/// Rows to page through, best match first when a search ranks them.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-v2-query-parameters
#[derive(Debug, Clone)]
pub struct Matches {
    /// The rows.
    pub rows: db::Builder,
    /// How well a row matches; higher is better.
    pub rank: Option<db::Raw>,
}

impl From<db::Builder> for Matches {
    fn from(rows: db::Builder) -> Self {
        Self { rows, rank: None }
    }
}

/// One record being told: its JSON, and the columns the rest is worked out from.
#[derive(Debug)]
pub struct Record {
    id: String,
    json: Map<String, Value>,
    row: Row,
}

impl Record {
    /// Id of the record.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Column `name`, one the resource names for a field or an include.
    ///
    /// # Errors
    ///
    /// The column was not read, or holds something else.
    pub fn column<T: Decode>(&self, name: &str) -> laravel::Result<T> {
        self.row.try_get(name)
    }

    /// The text told as `name`.
    pub fn text(&self, name: &str) -> Option<&str> {
        self.json.get(name).and_then(Value::as_str)
    }

    /// Tells `value` as `name`.
    pub fn set(&mut self, name: &str, value: Value) {
        self.json.insert(name.to_owned(), value);
    }

    /// A copy of the JSON of the record, for one told in several places.
    pub fn json(&self) -> Value {
        Value::Object(self.json.clone())
    }

    /// The JSON of the record.
    pub fn into_json(self) -> Value {
        Value::Object(self.json)
    }
}

/// A page of records.
#[derive(Debug)]
pub struct Page {
    /// The records.
    pub records: Vec<Record>,
    /// Records on all pages.
    pub total: u64,
}

/// `amount` as a JSON number, without a fraction when it has none.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-v2-contract
pub fn json_number(amount: &Decimal) -> Value {
    match amount.to_i64() {
        Some(whole) if Decimal::from(whole) == *amount => json!(whole),
        _ => json!(amount.to_f64()),
    }
}

/// `term` as a pattern found anywhere in a text, its own wildcards taken literally.
pub fn contains(column: &'static str, term: &str) -> db::Condition {
    let escaped: String = term
        .chars()
        .flat_map(|c| matches!(c, '!' | '%' | '_').then_some('!').into_iter().chain([c]))
        .collect();
    let (column, pattern) = (col(column), format!("%{escaped}%"));
    db::raw!("{column} ILIKE {pattern}::text ESCAPE '!'").into()
}

/// The changes of one page.
#[derive(Debug)]
pub struct ChangedPage {
    /// The records, oldest change first.
    pub records: Vec<Record>,
    /// End of the page.
    pub last: Option<ChangeMark>,
    /// Whether more changes follow.
    pub more: bool,
}

/// `rows` with the filters of the request.
fn filtered(query: &ApiQuery, mut rows: db::Builder) -> db::Builder {
    for (filter, value) in &query.filters {
        rows = match (filter.test, value) {
            (Test::TextIs(column), FilterValue::Text(text)) => rows.filter(col(column).eq(text.as_str())),
            (Test::IntegerIs(column), FilterValue::Integer(number)) => rows.filter(col(column).eq(*number)),
            (Test::AtLeast(column), FilterValue::Number(number)) => rows.filter(col(column).ge(number.clone())),
            (Test::AtMost(column), FilterValue::Number(number)) => rows.filter(col(column).le(number.clone())),
            _ => rows,
        };
    }
    rows
}

/// The rows of `matches` that changed in `changes`, one page of them.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit api-sync · story US-api-sync-changed-since-filter
pub async fn changed(
    reader: &Reader,
    resource: &Resource,
    matches: Matches,
    changes: &Changes,
) -> laravel::Result<ChangedPage> {
    let query = &reader.query;
    // WHY held back: a time of change is set before its transaction ends, so an earlier one can still appear, and a reader who
    // moved past it would never see it.
    let settled = stamp().saturating_sub(laravel::config().section::<EventLogConfig>().settle().seconds());
    let mut rows = filtered(query, matches.rows)
        .filter(col(CHANGED).ge(changes.since))
        .filter(col(CHANGED).le(settled));
    if let Some(mark) = &changes.after {
        let (at, id) = (mark.at, mark.id.clone());
        rows = rows.filter(db::raw!("(updated_at, id) > ({at}, {id})"));
    }
    let rows = rows
        .order_by(col(CHANGED).asc())
        .order_by(col("id").asc())
        .limit(query.size + 1);
    let selection = query.selection.clone().reading(CHANGED);
    let mut records = records(resource, &selection, rows, &reader.locale).await?;
    let size = usize::try_from(query.size).unwrap_or(usize::MAX);
    let more = records.len() > size;
    records.truncate(size);
    let last = match records.last() {
        Some(record) => record.column::<Option<DateTime>>(CHANGED)?.map(|at| ChangeMark {
            at,
            id: record.id().to_owned(),
        }),
        None => None,
    };
    Ok(ChangedPage { records, last, more })
}

/// The page of `matches` the request asks for.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-v2-query-parameters
pub async fn page(reader: &Reader, resource: &Resource, matches: Matches) -> laravel::Result<Page> {
    let query = &reader.query;
    let rows = filtered(query, matches.rows);
    let total = rows.count().await?;
    let skipped = (query.page - 1).saturating_mul(query.size);
    if skipped >= total {
        return Ok(Page {
            records: Vec::new(),
            total,
        });
    }
    let rows = match (query.sort, matches.rank) {
        // WHY the id at the end: rows that compare equal keep their place, so no row is skipped or told twice from page to
        // page. It also ends the SQL, after which the query builder writes the direction. Nothing counts as least, as in MySQL.
        (Some((column, true)), _) => {
            let column = col(column);
            rows.order_by(db::raw!("{column} DESC NULLS LAST, id").asc())
        }
        (Some((column, false)), _) => {
            let column = col(column);
            rows.order_by(db::raw!("{column} ASC NULLS FIRST, id").asc())
        }
        (None, Some(rank)) => rows.order_by(rank.desc()).order_by(col("id").asc()),
        (None, None) => rows.order_by(col("id").asc()),
    };
    let rows = rows.limit(query.size).offset(skipped);
    let records = records(resource, &query.selection, rows, &reader.locale).await?;
    Ok(Page { records, total })
}

/// The records of `rows` with what `selection` holds of `resource`, texts in `locale`. Fields the crate works out are
/// `null` until it does.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-public-field-allowlist
pub async fn records(
    resource: &Resource,
    selection: &Selection,
    rows: db::Builder,
    locale: &Locale,
) -> laravel::Result<Vec<Record>> {
    let rows = rows.select(columns(selection)).into_query().select().await?;
    let mut records = Vec::with_capacity(rows.len());
    for row in rows {
        let mut json = Map::new();
        for field in &selection.fields {
            let value = match field.source {
                Source::Column(column, kind) => told(&row, column, kind)?,
                Source::Words | Source::Made(_) => Value::Null,
            };
            json.insert(field.name.to_owned(), value);
        }
        records.push(Record {
            id: row.try_get("id")?,
            json,
            row,
        });
    }
    if let Some(texts) = resource.texts {
        add_words(texts, selection, &mut records, locale).await?;
    }
    Ok(records)
}

/// Columns `selection` is read from, each once, and the id.
fn columns(selection: &Selection) -> Vec<&'static str> {
    let made = |source: Source| match source {
        Source::Column(column, _) => vec![column],
        Source::Made(columns) => columns.to_vec(),
        Source::Words => Vec::new(),
    };
    let fields = selection.fields.iter().flat_map(|field| made(field.source));
    let includes = selection.includes.iter().flat_map(|include| include.columns.to_vec());
    let mut columns = vec!["id"];
    for column in fields.chain(includes).chain(selection.columns.iter().copied()) {
        if !columns.contains(&column) {
            columns.push(column);
        }
    }
    columns
}

/// Column `column` of `row` in JSON.
fn told(row: &Row, column: &str, kind: Kind) -> laravel::Result<Value> {
    Ok(match kind {
        Kind::Text => json!(row.try_get::<Option<String>>(column)?),
        Kind::Integer => json!(row.try_get::<Option<i64>>(column)?.unwrap_or(0)),
        Kind::OptionalInteger => json!(row.try_get::<Option<i64>>(column)?),
        Kind::Number => row
            .try_get::<Option<Decimal>>(column)?
            .map_or_else(|| json!(0), |amount| json_number(&amount)),
        Kind::Time => json!(
            row.try_get::<Option<DateTime>>(column)?
                .map(|at| at.strftime("%Y-%m-%dT%H:%M:%S+00:00").to_string())
        ),
        Kind::Date => json!(row.try_get::<Option<Date>>(column)?.map(|day| day.to_string())),
    })
}

/// Gives `records` their texts: in `locale`, or in the first language that has any.
async fn add_words(
    texts: Texts,
    selection: &Selection,
    records: &mut [Record],
    locale: &Locale,
) -> laravel::Result<()> {
    let words: Vec<&'static str> = selection
        .fields
        .iter()
        .filter(|field| field.source == Source::Words)
        .map(|field| field.name)
        .collect();
    if words.is_empty() || records.is_empty() {
        return Ok(());
    }
    let ids: Vec<&str> = records.iter().map(Record::id).collect();
    let rows = db::table(texts.table)
        .select(
            [texts.key, "lang"]
                .into_iter()
                .chain(words.iter().copied())
                .collect::<Vec<_>>(),
        )
        .filter(col(texts.key).is_in(&ids))
        .order_by(col("lang").asc())
        .into_query()
        .select()
        .await?;
    let mut chosen: HashMap<String, Row> = HashMap::with_capacity(records.len());
    for row in rows {
        let record: String = row.try_get(texts.key)?;
        if !chosen.contains_key(&record) || row.try_get::<String>("lang")? == locale.as_str() {
            chosen.insert(record, row);
        }
    }
    for record in records {
        if let Some(row) = chosen.get(record.id()) {
            for name in &words {
                let text = row.try_get::<Option<String>>(*name)?;
                record.set(name, json!(text));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_are_numbers_without_a_needless_fraction() {
        let told = |amount: &str| json_number(&amount.parse().unwrap()).to_string();
        assert_eq!(told("25000.00"), "25000");
        assert_eq!(told("19.90"), "19.9");
        assert_eq!(told("-0.05"), "-0.05");
        assert_eq!(told("0"), "0");
    }
}
