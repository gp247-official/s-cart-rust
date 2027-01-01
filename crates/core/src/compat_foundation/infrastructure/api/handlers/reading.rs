//! The two answers every kind of record has: a page of a list, and one record. A crate says which rows its reader may see,
//! how they are searched and what it adds to them; everything else is the same for all.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-v2-contract
// @aidlc-story US-CMP-api-v2-query-parameters
// @aidlc-story US-CMP-api-admin-store-scope
// @aidlc-adr ADR-compat-foundation-api-resource-contract

use std::future::Future;

use laravel::axum::extract::Query as UriQuery;
use laravel::db::{self, col};
use laravel::http::Request;
use laravel::prelude::{Json, Params};
use laravel::routing::Router;
use serde_json::{Value, json};

use crate::admin_shell::application::admin_locale::{active_languages, store_language};
use crate::admin_shell::application::store_scoped::AdminStore;
use crate::admin_shell::domain::admin_locale::choose_locale;
use crate::compat_foundation::application::api::changes::{ChangeMark, Changes};
use crate::compat_foundation::application::api::config::ApiConfig;
use crate::compat_foundation::application::api::failure::ApiFailure;
use crate::compat_foundation::application::api::query::ApiQuery;
use crate::compat_foundation::application::api::reading::{
    ChangedPage, Matches, Page, Reader, Record, changed, page, records,
};
use crate::compat_foundation::application::api::resource::{Resource, View};
use crate::compat_foundation::application::api::sessions::ApiAudience;
use crate::compat_foundation::infrastructure::api::guard::ApiCaller;
use crate::compat_foundation::infrastructure::store_context::current_store;
use crate::kernel::{Locale, StoreId};

/// A kind of record the API lists and shows.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-v2-contract
pub trait Readable: Send + Sync + 'static {
    /// Its fields, filters, orders and includes.
    const RESOURCE: &'static Resource;

    /// The rows `reader` may see: for a visitor those switched on in the store, for an administrator those of their store.
    ///
    /// # Errors
    ///
    /// Database or settings failures.
    fn rows(reader: &Reader) -> impl Future<Output = laravel::Result<db::Builder>> + Send {
        async {
            Ok(if reader.view.admin {
                reader.scoped(Self::RESOURCE)
            } else {
                reader.active(Self::RESOURCE)
            })
        }
    }

    /// `rows` that match the search term `term`.
    ///
    /// # Errors
    ///
    /// Database failures.
    fn search(reader: &Reader, rows: db::Builder, term: &str) -> impl Future<Output = laravel::Result<Matches>> + Send;

    /// Works out the made fields and the includes of `records`, for the whole page at once.
    ///
    /// # Errors
    ///
    /// Database or settings failures.
    fn complete(_reader: &Reader, _records: &mut [Record]) -> impl Future<Output = laravel::Result<()>> + Send {
        async { Ok(()) }
    }
}

/// Adds the list and the detail of `R` below `/<name>`, for administrators or for visitors.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-v2-contract
pub fn read<R: Readable, const ADMIN: bool>(route: &mut Router, name: &str) {
    route.get(&format!("/{name}/list"), index::<R, ADMIN>);
    route.get(&format!("/{name}/detail/{{id}}"), show::<R, ADMIN>);
}

/// A page of the list of `R`, for an administrator or a visitor.
///
/// # Errors
///
/// `422` naming the parameters that were not understood; database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-v2-contract
pub async fn index<R: Readable, const ADMIN: bool>(request: Request) -> laravel::Result<Json<Value>> {
    let view = View {
        admin: ADMIN,
        detail: false,
    };
    let reader = reader::<R>(&request, view).await?;
    let rows = R::rows(&reader).await?;
    let matches = match &reader.query.term {
        Some(term) => R::search(&reader, rows, term).await?,
        None => rows.into(),
    };
    if let Some(changes) = &reader.query.changes {
        return changes_page::<R>(&request, &reader, matches, changes).await;
    }
    let Page { mut records, total } = page(&reader, R::RESOURCE, matches).await?;
    if !records.is_empty() {
        R::complete(&reader, &mut records).await?;
    }
    let (current, size) = (reader.query.page, reader.query.size);
    let last = total.div_ceil(size).max(1);
    let link = |number: u64| request.full_url_with_query([("page[number]", number), ("page[size]", size)]);
    Ok(Json(json!({
        "data": records.into_iter().map(Record::into_json).collect::<Vec<_>>(),
        "meta": { "current_page": current, "per_page": size, "total": total, "last_page": last },
        "links": {
            "first": link(1),
            "last": link(last),
            "prev": (current > 1).then(|| link(current - 1)),
            "next": (current < last).then(|| link(current + 1)),
        },
    })))
}

/// A page of what changed since the moment `changes` names. `sync_until` is the moment to ask from the next time.
async fn changes_page<R: Readable>(
    request: &Request,
    reader: &Reader,
    matches: Matches,
    changes: &Changes,
) -> laravel::Result<Json<Value>> {
    let ChangedPage {
        mut records,
        last,
        more,
    } = changed(reader, R::RESOURCE, matches, changes).await?;
    if !records.is_empty() {
        R::complete(reader, &mut records).await?;
    }
    let size = reader.query.size.to_string();
    let mark = last.as_ref().map(ChangeMark::encode);
    let next = mark
        .as_deref()
        .filter(|_| more)
        .map(|mark| request.full_url_with_query([("page[size]", size.as_str()), ("page[after]", mark)]));
    let until = last.map(|mark| mark.at.strftime("%Y-%m-%dT%H:%M:%S+00:00").to_string());
    Ok(Json(json!({
        "data": records.into_iter().map(Record::into_json).collect::<Vec<_>>(),
        "meta": { "per_page": reader.query.size, "next_after": mark, "has_more": more, "sync_until": until },
        "links": { "next": next },
    })))
}

/// The record `id` of `R`, for an administrator or a visitor.
///
/// # Errors
///
/// `404` for a record that does not exist or is not the reader's to see; `422`; database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-v2-contract
pub async fn show<R: Readable, const ADMIN: bool>(
    Params(id): Params<String>,
    request: Request,
) -> laravel::Result<Json<Value>> {
    Ok(Json(json!({ "data": detail::<R, ADMIN>(&request, &id).await? })))
}

/// The record `id` of `R` as `request`, which may also have changed it, gets it.
///
/// # Errors
///
/// As [`show`].
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-v2-contract
pub async fn detail<R: Readable, const ADMIN: bool>(request: &Request, id: &str) -> laravel::Result<Value> {
    let view = View {
        admin: ADMIN,
        detail: true,
    };
    let reader = reader::<R>(request, view).await?;
    // WHY: PostgreSQL refuses a text with this character, and no id has one.
    if id.contains('\0') {
        return Err(ApiFailure::NOT_FOUND.into_error());
    }
    let row = R::rows(&reader).await?.filter(col("id").eq(id)).limit(1);
    let mut found = records(R::RESOURCE, &reader.query.selection, row, &reader.locale).await?;
    if found.is_empty() {
        return Err(ApiFailure::NOT_FOUND.into_error());
    }
    R::complete(&reader, &mut found).await?;
    Ok(found.into_iter().next().map(Record::into_json).unwrap_or_default())
}

/// What `request` asks for, by whom, in which store and language.
async fn reader<R: Readable>(request: &Request, view: View) -> laravel::Result<Reader> {
    let UriQuery(pairs) = UriQuery::<Vec<(String, String)>>::try_from_uri(request.uri())
        .map_err(|_| ApiFailure::new(400, "http_error", "The address cannot be read").into_error())?;
    let max_include = laravel::config().section::<ApiConfig>().max_include;
    let query = ApiQuery::parse(&pairs, R::RESOURCE, view, max_include)?;
    let only_store = if view.admin {
        let scope = request
            .extension::<AdminStore>()
            .ok_or_else(|| laravel::Error::msg("a reading route of administrators has no store bound"))?;
        scope.record_filter().cloned()
    } else {
        None
    };
    let store = current_store().unwrap_or_else(StoreId::root);
    let (site_locale, locale) = languages(&store, query.lang.as_deref()).await?;
    Ok(Reader {
        store,
        only_store,
        customer: request
            .extension::<ApiCaller>()
            .filter(|caller| caller.audience == ApiAudience::Customer)
            .map(|caller| caller.owner_id.clone()),
        site_locale,
        locale,
        view,
        query,
    })
}

/// Language of `store`, and `asked` when the site has it, else that of the store again.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-v2-query-parameters
pub async fn languages(store: &StoreId, asked: Option<&str>) -> laravel::Result<(Locale, Locale)> {
    let active = active_languages().await?;
    let codes: Vec<&str> = active.iter().map(|language| language.code.as_str()).collect();
    let default = store_language(store).await?;
    Ok((
        choose_locale(None, default.as_deref(), &codes),
        choose_locale(asked, default.as_deref(), &codes),
    ))
}
