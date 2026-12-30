//! Menu links (US-FADM-003, S-Cart PHP `LinkManager`): a single link or a collection that groups links, in a link
//! group, owned by one store. The group and the collection must be of the same store (PHP checked only the
//! collection — deviation #6). A collection stores PHP's placeholders: `url = 'collection'`, `target = '_self'`.
// @aidlc-unit front-admin
// @aidlc-story US-FADM-003
// @aidlc-story US-FADM-store-single-owner
// @aidlc-story US-FADM-store-content-assignment

use crate::storefront::application::cms::content_changed;
use gp247_core::admin_shell::application::list_search::keyword_filter;
use gp247_core::admin_shell::domain::list_query::{ListColumn, ListQuery, ListSpec, SortDir};
use gp247_core::kernel::StoreId;
use laravel::db::{self, col, values};
use laravel::pagination::Paginator;
use serde::Serialize;

use super::code_groups::{self, LINK_GROUPS};
use super::records::{StoreFilter, ordered, scoped, visible_ids};
use crate::front_admin::domain::problems::{
    Checked, FieldRule, Problems, TARGETS, flag, one_of, required_link, required_text, sort_order,
};

/// Table of links.
pub const TABLE: &str = "gp247_front_link";
/// Longest name (PHP rule).
pub const NAME_MAX: usize = 255;
/// Longest link (`url` column).
pub const URL_MAX: usize = 100;
/// Type of a collection.
pub const COLLECTION: &str = "collection";

/// Columns of the list.
const COLUMNS: &[ListColumn] = &[
    ListColumn {
        key: "name",
        label: "admin.link.name",
        sortable: true,
        searchable: true,
    },
    ListColumn {
        key: "collection",
        label: "admin.link.collection",
        sortable: false,
        searchable: false,
    },
    ListColumn {
        key: "group",
        label: "admin.link.group",
        sortable: true,
        searchable: false,
    },
    ListColumn {
        key: "sort",
        label: "admin.link.sort",
        sortable: true,
        searchable: false,
    },
    ListColumn {
        key: "status",
        label: "admin.link.status",
        sortable: true,
        searchable: false,
    },
];

/// What the list allows; links are ordered by sort position.
///
/// AI-DLC: unit front-admin · story US-FADM-003
pub const LIST: ListSpec = ListSpec {
    columns: COLUMNS,
    default_sort: "sort",
    default_dir: SortDir::Asc,
};

/// A link as the list and the form show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, db::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct LinkRow {
    /// Id.
    pub id: String,
    /// Name.
    pub name: String,
    /// Link (`collection` for a collection).
    pub url: Option<String>,
    /// Target.
    pub target: String,
    /// Link group code.
    pub group: String,
    /// `collection` or empty.
    #[serde(rename = "type")]
    pub kind: Option<String>,
    /// Collection the link belongs to.
    pub collection_id: Option<String>,
    /// Name of that collection.
    pub collection_name: Option<String>,
    /// `1` shown on the storefront.
    pub status: i16,
    /// Sort position.
    pub sort: i32,
    /// Owning store.
    pub store_id: String,
}

/// A collection offered by the form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, db::FromRow)]
pub struct CollectionChoice {
    /// Link id.
    pub value: String,
    /// Name.
    pub label: String,
}

/// A link as the form submits it (texts as typed).
///
/// AI-DLC: unit front-admin · story US-FADM-003
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LinkInput {
    /// Name.
    pub name: String,
    /// `""` single link, `collection`.
    pub kind: String,
    /// Link.
    pub url: String,
    /// Target.
    pub target: String,
    /// Collection id.
    pub collection_id: String,
    /// Link group code.
    pub group: String,
    /// Sort position.
    pub sort: String,
    /// Switch.
    pub status: String,
}

/// Links of the list in state `query`, with the name of their collection.
fn matching(query: &ListQuery, filter: &StoreFilter) -> db::Builder {
    scoped(
        db::table(TABLE).select([
            col("id").into(),
            col("name").into(),
            col("url").into(),
            col("target").into(),
            col("group").into(),
            col("type").alias("kind"),
            col("collection_id").into(),
            db::raw!("(SELECT c.name FROM gp247_front_link c WHERE c.id = gp247_front_link.collection_id AND c.store_id = gp247_front_link.store_id)")
                .alias("collection_name"),
            col("status").into(),
            col("sort").into(),
            col("store_id").into(),
        ]),
        "store_id",
        filter,
    )
    .filter(keyword_filter(&LIST, query))
}

/// A page of links.
///
/// # Errors
///
/// Database failures.
pub async fn list(query: &ListQuery, filter: &StoreFilter) -> laravel::Result<Paginator<LinkRow>> {
    ordered(matching(query, filter), query, "id")
        .paginate::<LinkRow>(query.per_page)
        .page(query.page)
        .await
}

/// Ids of the links in list order.
///
/// # Errors
///
/// Database failures.
pub async fn listed_ids(query: &ListQuery, filter: &StoreFilter) -> laravel::Result<Vec<String>> {
    ordered(matching(query, filter), query, "id")
        .pluck::<String>("id")
        .await
}

/// Number of links in the list.
///
/// # Errors
///
/// Database failures.
pub async fn count(query: &ListQuery, filter: &StoreFilter) -> laravel::Result<u64> {
    matching(query, filter).count().await
}

/// Link `id`, when the administrator may see it.
///
/// # Errors
///
/// Database failures.
pub async fn find(id: &str, filter: &StoreFilter) -> laravel::Result<Option<LinkRow>> {
    matching(
        &ListQuery {
            keyword: None,
            sort: "sort",
            dir: SortDir::Asc,
            page: 1,
            per_page: 1,
        },
        filter,
    )
    .filter(col("id").eq(id.to_string()))
    .first::<LinkRow>()
    .await
}

/// Collections of `store` a link may belong to (not `except`, the link being edited), by name.
///
/// # Errors
///
/// Database failures.
pub async fn collections(store: &StoreId, except: Option<&str>) -> laravel::Result<Vec<CollectionChoice>> {
    db::table(TABLE)
        .select([col("id").alias("value"), col("name").alias("label")])
        .filter(col("store_id").eq(store.as_str().to_string()) & col("type").eq(COLLECTION.to_string()))
        .when_some(except.map(str::to_string), |rows, id| rows.filter(col("id").ne(id)))
        .order_by(col("name").asc())
        .get::<CollectionChoice>()
        .await
}

/// A link checked against the field rules.
struct Reviewed {
    name: String,
    collection: bool,
    url: String,
    target: &'static str,
    collection_id: Option<String>,
    group: String,
    sort: i32,
    status: i16,
}

/// Checks the fields of a link of `store` (`except`: the link being edited, never its own collection).
async fn review(input: &LinkInput, store: &StoreId, except: Option<&str>) -> laravel::Result<Checked<Reviewed>> {
    let mut problems = Problems::new();
    let collection = input.kind.trim() == COLLECTION;
    if !collection && !input.kind.trim().is_empty() {
        problems.add("type", FieldRule::NotAllowed);
    }
    let name = problems.take("name", required_text(&input.name, NAME_MAX));
    let sort = problems.take("sort", sort_order(&input.sort));
    let group = problems.take("group", required_text(&input.group, code_groups::LINK_GROUPS.code_max));
    let group = match group {
        Some(code) if code_groups::exists_in_store(&LINK_GROUPS, &code, store).await? => Some(code),
        Some(_) => problems.take::<String>("group", Err(FieldRule::OtherStore)),
        None => None,
    };
    let (url, target, collection_id) = if collection {
        (Some(COLLECTION.to_string()), Some("_self"), Some(None))
    } else {
        let url = problems.take("url", required_link(&input.url, URL_MAX));
        let target = problems.take("target", one_of(&input.target, &TARGETS));
        let wanted = input.collection_id.trim().to_string();
        let collection_id = if wanted.is_empty() {
            Some(None)
        } else if except != Some(wanted.as_str())
            && collections(store, except)
                .await?
                .iter()
                .any(|choice| choice.value == wanted)
        {
            Some(Some(wanted))
        } else {
            problems.take::<Option<String>>("collection_id", Err(FieldRule::OtherStore))
        };
        (url, target, collection_id)
    };
    Ok(match (name, url, target, collection_id, group, sort) {
        (Some(name), Some(url), Some(target), Some(collection_id), Some(group), Some(sort)) if problems.is_empty() => {
            Ok(Reviewed {
                name,
                collection,
                url,
                target,
                collection_id,
                group,
                sort,
                status: flag(&input.status),
            })
        }
        _ => Err(problems.into_vec()),
    })
}

/// Creates a link of `store`.
///
/// # Errors
///
/// Outer: database failures. Inner: every refused field (nothing written).
///
/// AI-DLC: unit front-admin · story US-FADM-store-content-assignment
pub async fn create(store: &StoreId, input: &LinkInput) -> laravel::Result<Checked<String>> {
    let link = match review(input, store, None).await? {
        Ok(link) => link,
        Err(problems) => return Ok(Err(problems)),
    };
    let id = laravel::str::uuid7().to_string();
    let now = laravel::now();
    db::table(TABLE)
        .insert(values! {
            id: id.as_str(), name: link.name.as_str(), url: link.url.as_str(), target: link.target,
            "group": link.group.as_str(), "type": if link.collection { COLLECTION } else { "" },
            collection_id: link.collection_id.clone(), status: link.status, sort: link.sort,
            store_id: store.as_str(), created_at: now.clone(), updated_at: now,
        })
        .await?;
    content_changed().await;
    Ok(Ok(id))
}

/// Changes link `current` (loaded through the administrator's scope); its store never changes.
///
/// # Errors
///
/// Outer: database failures. Inner: every refused field (nothing written).
///
/// AI-DLC: unit front-admin · story US-FADM-store-single-owner
pub async fn update(current: &LinkRow, store: &StoreId, input: &LinkInput) -> laravel::Result<Checked<()>> {
    let link = match review(input, store, Some(&current.id)).await? {
        Ok(link) => link,
        Err(problems) => return Ok(Err(problems)),
    };
    db::table(TABLE)
        .filter(col("id").eq(current.id.clone()) & col("store_id").eq(current.store_id.clone()))
        .update(values! {
            name: link.name.as_str(), url: link.url.as_str(), target: link.target, "group": link.group.as_str(),
            "type": if link.collection { COLLECTION } else { "" }, collection_id: link.collection_id.clone(),
            status: link.status, sort: link.sort, updated_at: laravel::now(),
        })
        .await?;
    content_changed().await;
    Ok(Ok(()))
}

/// Deletes the links among `ids` the administrator may touch; links of a deleted collection keep their
/// `collection_id` (as PHP).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit front-admin · story US-FADM-003
pub async fn delete(ids: &[String], filter: &StoreFilter) -> laravel::Result<u64> {
    let ids = visible_ids(TABLE, ids, filter).await?;
    if ids.is_empty() {
        return Ok(0);
    }
    let deleted = db::table(TABLE).filter(col("id").is_in(&ids)).delete().await?;
    content_changed().await;
    Ok(deleted)
}
