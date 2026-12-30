//! Banners (US-FADM-001, S-Cart PHP `BannerForm` / `BannerList`): title, image, link, banner type, target, sort,
//! HTML and status, owned by one store. The banner type must be one of the same store; the image must be a file of
//! that store (ADR-front-admin-store-partitioned-media-paths). The `click` counter is never shown or changed.
// @aidlc-unit front-admin
// @aidlc-story US-FADM-001
// @aidlc-story US-FADM-store-single-owner
// @aidlc-story US-FADM-store-content-assignment

use crate::storefront::application::cms::content_changed;
use gp247_core::admin_shell::application::list_search::keyword_filter;
use gp247_core::admin_shell::domain::list_query::{ListColumn, ListQuery, ListSpec, SortDir};
use gp247_core::kernel::{StoreId, UlidIdGenerator};
use laravel::db::{self, col, values};
use laravel::pagination::Paginator;
use serde::Serialize;

use super::code_groups::{self, BANNER_TYPES};
use super::media;
use super::records::{StoreFilter, delete_custom_fields, ordered, scoped, visible_ids};
use crate::front_admin::domain::problems::{
    Checked, FieldRule, Problems, TARGETS, flag, html, one_of, optional_link, required_text, sort_order,
};

/// Table of banners.
pub const TABLE: &str = "gp247_front_banner";
/// Longest title (PHP rule).
pub const NAME_MAX: usize = 200;
/// Longest link (`url` column).
pub const URL_MAX: usize = 100;
/// Id prefix of a banner (PHP `gp247_generate_id('BN')`).
const ID_PREFIX: &str = "BN";

/// Columns of the list.
const COLUMNS: &[ListColumn] = &[
    ListColumn {
        key: "image",
        label: "admin.banner.image",
        sortable: false,
        searchable: false,
    },
    ListColumn {
        key: "name",
        label: "admin.banner.title",
        sortable: true,
        searchable: true,
    },
    ListColumn {
        key: "type",
        label: "admin.banner.type",
        sortable: true,
        searchable: false,
    },
    ListColumn {
        key: "sort",
        label: "admin.banner.sort",
        sortable: true,
        searchable: false,
    },
    ListColumn {
        key: "status",
        label: "admin.banner.status",
        sortable: true,
        searchable: false,
    },
];

/// What the list allows; banners are ordered by sort position.
///
/// AI-DLC: unit front-admin · story US-FADM-001
pub const LIST: ListSpec = ListSpec {
    columns: COLUMNS,
    default_sort: "sort",
    default_dir: SortDir::Asc,
};

/// A banner as the list and the form show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, db::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct BannerRow {
    /// Id.
    pub id: String,
    /// Title.
    pub name: Option<String>,
    /// Image path.
    pub image: Option<String>,
    /// Link.
    pub url: Option<String>,
    /// `_self` or `_blank`.
    pub target: Option<String>,
    /// HTML shown with the banner.
    pub html: Option<String>,
    /// `1` shown on the storefront.
    pub status: i16,
    /// Sort position.
    pub sort: i32,
    /// Banner type code (`""` for none).
    #[serde(rename = "type")]
    pub kind: String,
    /// Owning store.
    pub store_id: String,
}

/// A banner as the form submits it (texts as typed).
///
/// AI-DLC: unit front-admin · story US-FADM-001
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BannerInput {
    /// Title.
    pub name: String,
    /// Image path.
    pub image: String,
    /// Link.
    pub url: String,
    /// Banner type code.
    pub kind: String,
    /// Target.
    pub target: String,
    /// Sort position.
    pub sort: String,
    /// HTML.
    pub html: String,
    /// Switch.
    pub status: String,
}

/// Columns read for a row (`type` read as `kind`).
fn selection() -> Vec<db::Selection> {
    let mut columns: Vec<db::Selection> = [
        "id", "name", "image", "url", "target", "html", "status", "sort", "store_id",
    ]
    .into_iter()
    .map(|name| col(name).into())
    .collect();
    columns.push(col("type").alias("kind"));
    columns
}

/// Banners of the list in state `query`.
fn matching(query: &ListQuery, filter: &StoreFilter) -> db::Builder {
    scoped(db::table(TABLE).select(selection()), "store_id", filter).filter(keyword_filter(&LIST, query))
}

/// A page of banners.
///
/// # Errors
///
/// Database failures.
pub async fn list(query: &ListQuery, filter: &StoreFilter) -> laravel::Result<Paginator<BannerRow>> {
    ordered(matching(query, filter), query, "id")
        .paginate::<BannerRow>(query.per_page)
        .page(query.page)
        .await
}

/// Ids of the banners in list order.
///
/// # Errors
///
/// Database failures.
pub async fn listed_ids(query: &ListQuery, filter: &StoreFilter) -> laravel::Result<Vec<String>> {
    ordered(matching(query, filter), query, "id")
        .pluck::<String>("id")
        .await
}

/// Number of banners in the list.
///
/// # Errors
///
/// Database failures.
pub async fn count(query: &ListQuery, filter: &StoreFilter) -> laravel::Result<u64> {
    matching(query, filter).count().await
}

/// Banner `id`, when the administrator may see it.
///
/// # Errors
///
/// Database failures.
pub async fn find(id: &str, filter: &StoreFilter) -> laravel::Result<Option<BannerRow>> {
    scoped(db::table(TABLE).select(selection()), "store_id", filter)
        .filter(col("id").eq(id.to_string()))
        .first::<BannerRow>()
        .await
}

/// A banner checked against the field rules.
struct Reviewed {
    name: String,
    image: String,
    url: String,
    kind: String,
    target: &'static str,
    sort: i32,
    html: String,
    status: i16,
}

/// Checks the fields of a banner of `store`; `stored_image` is the image the banner already has.
async fn review(input: &BannerInput, store: &StoreId, stored_image: &str) -> laravel::Result<Checked<Reviewed>> {
    let mut problems = Problems::new();
    let name = problems.take("name", required_text(&input.name, NAME_MAX));
    let image = problems.take("image", media::kept_or_checked(&input.image, store, stored_image));
    let url = problems.take("url", optional_link(&input.url, URL_MAX));
    let target = problems.take("target", one_of(&input.target, &TARGETS));
    let sort = problems.take("sort", sort_order(&input.sort));
    let kind = input.kind.trim().to_string();
    let kind = if kind.is_empty() || code_groups::exists_in_store(&BANNER_TYPES, &kind, store).await? {
        Some(kind)
    } else {
        problems.take::<String>("type", Err(FieldRule::OtherStore))
    };
    Ok(match (name, image, url, target, sort, kind) {
        (Some(name), Some(image), Some(url), Some(target), Some(sort), Some(kind)) if problems.is_empty() => {
            Ok(Reviewed {
                name,
                image,
                url,
                kind,
                target,
                sort,
                html: html(&input.html),
                status: flag(&input.status),
            })
        }
        _ => Err(problems.into_vec()),
    })
}

/// Creates a banner of `store`.
///
/// # Errors
///
/// Outer: database failures. Inner: every refused field (nothing written).
///
/// AI-DLC: unit front-admin · story US-FADM-store-content-assignment
pub async fn create(store: &StoreId, input: &BannerInput) -> laravel::Result<Checked<String>> {
    let banner = match review(input, store, "").await? {
        Ok(banner) => banner,
        Err(problems) => return Ok(Err(problems)),
    };
    let id = UlidIdGenerator.next(ID_PREFIX)?.as_str().to_string();
    let now = laravel::now();
    db::table(TABLE)
        .insert(values! {
            id: id.as_str(), name: banner.name.as_str(), image: banner.image.as_str(), url: banner.url.as_str(),
            target: banner.target, html: banner.html.as_str(), status: banner.status, sort: banner.sort,
            click: 0, "type": banner.kind.as_str(), store_id: store.as_str(),
            created_at: now.clone(), updated_at: now,
        })
        .await?;
    content_changed().await;
    Ok(Ok(id))
}

/// Changes banner `current` (loaded through the administrator's scope); its store never changes.
///
/// # Errors
///
/// Outer: database failures. Inner: every refused field (nothing written).
///
/// AI-DLC: unit front-admin · story US-FADM-store-single-owner
pub async fn update(current: &BannerRow, store: &StoreId, input: &BannerInput) -> laravel::Result<Checked<()>> {
    let banner = match review(input, store, current.image.as_deref().unwrap_or_default()).await? {
        Ok(banner) => banner,
        Err(problems) => return Ok(Err(problems)),
    };
    db::table(TABLE)
        .filter(col("id").eq(current.id.clone()) & col("store_id").eq(current.store_id.clone()))
        .update(values! {
            name: banner.name.as_str(), image: banner.image.as_str(), url: banner.url.as_str(),
            target: banner.target, html: banner.html.as_str(), status: banner.status, sort: banner.sort,
            "type": banner.kind.as_str(), updated_at: laravel::now(),
        })
        .await?;
    content_changed().await;
    Ok(Ok(()))
}

/// Deletes the banners among `ids` the administrator may touch, with their custom field values (PHP `deleting`).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit front-admin · story US-FADM-001
pub async fn delete(ids: &[String], filter: &StoreFilter) -> laravel::Result<u64> {
    let ids = visible_ids(TABLE, ids, filter).await?;
    if ids.is_empty() {
        return Ok(0);
    }
    let deleted = db::transaction(async |_| {
        delete_custom_fields(TABLE, &ids).await?;
        db::table(TABLE).filter(col("id").is_in(&ids)).delete().await
    })
    .await?;
    content_changed().await;
    Ok(deleted)
}
