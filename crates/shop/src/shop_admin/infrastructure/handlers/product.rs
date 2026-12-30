//! Products list screen (`shop::catalog/Products`, US-SADM-001, US-SADM-product-list-find): search by sku, alias or
//! name, filter by category, delete (Q-D) and duplicate (US-SADM-product-duplicate); plus the member search of the
//! combo / group editor.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-001
// @aidlc-story US-SADM-product-list-find
// @aidlc-story US-SADM-product-duplicate
// @aidlc-adr ADR-shop-admin-catalog-screen-composition

use gp247_core::admin_shell::application::store_scoped::AdminStore;
use gp247_core::admin_shell::application::translator::translator;
use gp247_core::admin_shell::domain::list_query::ListParams;
use gp247_core::admin_shell::infrastructure::handlers::auth::STATUS_FLASH;
use gp247_core::admin_shell::infrastructure::models::AdminUser;
use gp247_core::compat_foundation::infrastructure::translations::current_locale;
use gp247_core::rbac::infrastructure::handlers::common::{StateView, columns, search_texts};
use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::invalid;

use super::common::{
    CatalogDeletion, PRODUCT_LABELS, field_errors, labels_of, last_page, list_url, owner_context, posted_list,
    rule_message, store_filter,
};
use super::product_form;
use crate::shop_admin::application::category;
use crate::shop_admin::application::product::read::{self, Choice, LIST};
use crate::shop_admin::application::product::{duplicate, remove};

/// List state, the category filter and the record to open.
#[laravel::query]
pub struct ProductListQuery {
    q: Option<String>,
    sort: Option<String>,
    dir: Option<String>,
    page: Option<u64>,
    per_page: Option<u64>,
    category: Option<String>,
}

/// Member search of the combo / group editor.
#[laravel::query]
pub struct MemberSearch {
    #[validate(max_length(100))]
    q: Option<String>,
    #[validate(max_length(36))]
    except: Option<String>,
    #[validate(max_length(36))]
    store: Option<String>,
}

/// The list screen.
///
/// # Errors
///
/// Database or translation failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-product-list-find
pub async fn index(Query(params): Query<ProductListQuery>, scope: AdminStore) -> laravel::Result<Page> {
    let query = LIST.resolve(&ListParams {
        q: params.q.as_deref(),
        sort: params.sort.as_deref(),
        dir: params.dir.as_deref(),
        page: params.page,
        per_page: params.per_page,
    });
    let filter = store_filter(&scope);
    let locale = current_locale();
    let category = params.category.as_deref().map(str::trim).filter(|c| !c.is_empty());
    let labels = translator().await?;
    let keyword = read::keyword_match(&query).await?;
    let rows = read::list(
        &query,
        &filter,
        locale.as_str(),
        category,
        &keyword,
        params.sort.is_none(),
    )
    .await?
    .with_query_string();
    // WHY deferred: counting a large catalog would hold the page; the list shows at once and the total follows
    // (ADR-shop-admin-product-list-search-and-deferred-count).
    let total = {
        let (query, filter, locale, category) = (
            query.clone(),
            filter.clone(),
            locale.as_str().to_string(),
            category.map(str::to_string),
        );
        inertia::defer(async move || read::count(&query, &filter, &locale, category.as_deref(), &keyword).await)
    };
    let (search_hint, no_result) = search_texts(&LIST, &query, &labels);
    let categories = category::choices(filter.as_ref().map(|store| store.as_str()), locale.as_str()).await?;
    Ok(inertia::render(
        "shop::catalog/Products",
        props! {
            "rows" => rows,
            "total" => total,
            "list" => StateView::from(&query),
            "columns" => columns(&LIST, &labels),
            "searchHint" => search_hint,
            "noResult" => no_result,
            "category" => category,
            "categories" => categories,
            "labels" => labels_of(&PRODUCT_LABELS, &labels),
        },
    ))
}

/// Products a combo or group of the administrator's store may list, as JSON.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-001
pub async fn search(Query(params): Query<MemberSearch>, scope: AdminStore) -> laravel::Result<Json<Vec<Choice>>> {
    let keyword = params.q.unwrap_or_default();
    // WHY: a combo lists products of its own store, which for the root administrator may be another store.
    let store = params
        .store
        .as_deref()
        .filter(|store| scope.may_touch(store))
        .map_or_else(|| scope.store().as_str().to_string(), str::to_string);
    let found = read::member_candidates(&store, &keyword, params.except.as_deref()).await?;
    Ok(Json(found))
}

/// Deletes the selected products; a product listed by another combo or group stops the deletion.
///
/// # Errors
///
/// An `ids` error naming the combos or groups; database or translation failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-001
pub async fn destroy(scope: AdminStore, Valid(form): Valid<CatalogDeletion>) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let filter = store_filter(&scope);
    let deleted = match remove::delete(&form.ids, &filter).await? {
        Ok(deleted) => deleted,
        Err(problem) => invalid!(ids => rule_message(&problem.rule, &labels)),
    };
    inertia::flash(
        STATUS_FLASH,
        labels.get("admin.config.deleted_rows", &[("count", &deleted.to_string())]),
    )?;
    let mut query = posted_list(&LIST, form.list.as_ref());
    query.page = query.page.min(last_page(
        read::count(
            &query,
            &filter,
            current_locale().as_str(),
            None,
            &read::keyword_match(&query).await?,
        )
        .await?,
        &query,
    ));
    Ok(Redirect::to(list_url(&route!(index)?, &query, None)))
}

/// Duplicates product `id` and opens the copy (switched off) in the form.
///
/// # Errors
///
/// `404` for a product outside the administrator's stores; an error naming the failed plugin or the exhausted
/// suffix; database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-product-duplicate
pub async fn duplicate(
    Params(id): Params<String>,
    Authenticated(user): Authenticated<AdminUser>,
    scope: AdminStore,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let Some(source) = read::find_row(&id, &store_filter(&scope), "").await? else {
        return Err(laravel::abort(404));
    };
    let context = owner_context(&user, &scope, &source.store_id);
    let copy = match duplicate::duplicate(&context, &id).await? {
        Ok(copy) => copy,
        Err(problems) => return Err(field_errors(&problems, &labels).into()),
    };
    inertia::flash(STATUS_FLASH, labels.get("admin.product.duplicate_success", &[]))?;
    Ok(Redirect::to(route!(product_form::edit, &copy)?))
}
