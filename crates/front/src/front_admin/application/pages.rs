//! Static pages (US-FADM-002, S-Cart PHP `PageManager`): one title, keyword, description and content per active
//! language, an alias slugged like PHP, an image of the owning store and a status. Saving writes the page and its
//! descriptions in one transaction; deleting a page removes its descriptions, its content SEO rows and its custom
//! field values. The SEO panel itself belongs to the seo Unit (bolt B13).
// @aidlc-unit front-admin
// @aidlc-story US-FADM-002
// @aidlc-story US-FADM-store-single-owner
// @aidlc-story US-FADM-store-content-assignment

use crate::storefront::application::cms::content_changed;
use gp247_core::admin_shell::application::list_search::keyword_filter;
use gp247_core::admin_shell::domain::list_query::{ListColumn, ListQuery, ListSpec, SortDir};
use gp247_core::kernel::StoreId;
use laravel::db::{self, col, values};
use laravel::pagination::Paginator;
use serde::Serialize;

use super::media;
use super::records::{Language, StoreFilter, delete_custom_fields, ordered, scoped, visible_ids};
use crate::front_admin::domain::problems::{Checked, FieldRule, Problems, flag, html, optional_text, required_text};
use crate::front_admin::domain::text::{ALIAS_LIMIT, page_alias};
use crate::seo::application::content_meta::{self, SeoMetaValues, SeoPanelInput, SeoRule};
use crate::seo::application::events::SeoContentChanged;

/// Table of pages.
pub const TABLE: &str = "gp247_front_page";
/// Table of page descriptions.
pub const DESCRIPTIONS: &str = "gp247_front_page_description";
/// Longest title (PHP rule).
pub const TITLE_MAX: usize = 200;
/// Longest keyword (PHP rule).
pub const KEYWORD_MAX: usize = 200;
/// Longest description (PHP rule).
pub const DESCRIPTION_MAX: usize = 500;
/// SEO content type of a page (`gp247_front_seo_meta.type`).
const SEO_TYPE: &str = "page";

/// Columns of the list.
const COLUMNS: &[ListColumn] = &[
    ListColumn {
        key: "image",
        label: "admin.page.image",
        sortable: false,
        searchable: false,
    },
    ListColumn {
        key: "title",
        label: "admin.page.title",
        sortable: false,
        searchable: false,
    },
    ListColumn {
        key: "alias",
        label: "admin.page.alias",
        sortable: true,
        searchable: true,
    },
    ListColumn {
        key: "status",
        label: "admin.page.status",
        sortable: true,
        searchable: false,
    },
];

/// What the list allows; newest first as PHP.
///
/// AI-DLC: unit front-admin · story US-FADM-002
pub const LIST: ListSpec = ListSpec {
    columns: COLUMNS,
    default_sort: "id",
    default_dir: SortDir::Desc,
};

/// A page as the list shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, db::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct PageRow {
    /// Id.
    pub id: String,
    /// Image path.
    pub image: Option<String>,
    /// URL alias.
    pub alias: String,
    /// `1` shown on the storefront.
    pub status: i32,
    /// Owning store.
    pub store_id: String,
    /// Title in the admin's language, or in the first language written.
    pub title: Option<String>,
}

/// One language of a page.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, serde::Deserialize, db::FromRow)]
pub struct Description {
    /// Language code.
    pub lang: String,
    /// Title.
    pub name: Option<String>,
    /// Keyword.
    pub keyword: Option<String>,
    /// Description.
    pub description: Option<String>,
    /// Content (HTML).
    pub content: Option<String>,
}

/// A page as the form opens it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PageRecord {
    /// The page.
    #[serde(flatten)]
    pub page: PageRow,
    /// Its languages.
    pub descriptions: Vec<Description>,
}

/// A page as the form submits it (texts as typed).
///
/// AI-DLC: unit front-admin · story US-FADM-002
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PageInput {
    /// Alias.
    pub alias: String,
    /// Image path.
    pub image: String,
    /// Switch.
    pub status: String,
    /// One entry per language.
    pub descriptions: Vec<Description>,
    /// SEO panel of the form (`None` when the form has none: SEO stays as it is).
    pub seo: Option<SeoPanelInput>,
}

/// Pages of the list in state `query`, titled in `locale`.
fn matching(query: &ListQuery, filter: &StoreFilter, locale: &str) -> db::Builder {
    let locale = locale.to_string();
    scoped(
        db::table(TABLE).select([
            col("id").into(),
            col("image").into(),
            col("alias").into(),
            col("status").into(),
            col("store_id").into(),
            db::raw!(
                "(SELECT d.name FROM gp247_front_page_description d WHERE d.page_id = gp247_front_page.id
                  ORDER BY (d.lang = {locale}) DESC, d.lang LIMIT 1)"
            )
            .alias("title"),
        ]),
        "store_id",
        filter,
    )
    .filter(keyword_filter(&LIST, query))
}

/// A page of pages.
///
/// # Errors
///
/// Database failures.
pub async fn list(query: &ListQuery, filter: &StoreFilter, locale: &str) -> laravel::Result<Paginator<PageRow>> {
    ordered(matching(query, filter, locale), query, "id")
        .paginate::<PageRow>(query.per_page)
        .page(query.page)
        .await
}

/// Ids of the pages in list order.
///
/// # Errors
///
/// Database failures.
pub async fn listed_ids(query: &ListQuery, filter: &StoreFilter) -> laravel::Result<Vec<String>> {
    ordered(matching(query, filter, ""), query, "id")
        .pluck::<String>("id")
        .await
}

/// Number of pages in the list.
///
/// # Errors
///
/// Database failures.
pub async fn count(query: &ListQuery, filter: &StoreFilter) -> laravel::Result<u64> {
    matching(query, filter, "").count().await
}

/// Page `id` with its languages, when the administrator may see it.
///
/// # Errors
///
/// Database failures.
pub async fn find(id: &str, filter: &StoreFilter, locale: &str) -> laravel::Result<Option<PageRecord>> {
    let query = ListQuery {
        keyword: None,
        sort: "id",
        dir: SortDir::Asc,
        page: 1,
        per_page: 1,
    };
    let Some(page) = matching(&query, filter, locale)
        .filter(col("id").eq(id.to_string()))
        .first::<PageRow>()
        .await?
    else {
        return Ok(None);
    };
    let descriptions = descriptions_of(&page.id).await?;
    Ok(Some(PageRecord { page, descriptions }))
}

/// Every language row of page `id`.
///
/// # Errors
///
/// Database failures.
pub async fn descriptions_of(id: &str) -> laravel::Result<Vec<Description>> {
    db::table(DESCRIPTIONS)
        .select(["lang", "name", "keyword", "description", "content"])
        .filter(col("page_id").eq(id.to_string()))
        .order_by(col("lang").asc())
        .get::<Description>()
        .await
}

/// A page checked against the field rules.
struct Reviewed {
    alias: String,
    image: String,
    status: i32,
    descriptions: Vec<Description>,
    seo: Option<SeoMetaValues>,
}

/// Checks the fields of a page of `store`: a title in every one of `languages`; `stored_image` is the image the page
/// already has.
fn review(input: &PageInput, store: &StoreId, stored_image: &str, languages: &[Language]) -> Checked<Reviewed> {
    let mut problems = Problems::new();
    let image = problems.take("image", media::kept_or_checked(&input.image, store, stored_image));
    let alias = problems
        .take("alias", required_text(&input.alias, ALIAS_LIMIT))
        .map(|typed| page_alias(&typed, ""));
    let alias = match alias {
        Some(alias) if alias.trim_matches('-').is_empty() => problems.take::<String>("alias", Err(FieldRule::Required)),
        other => other,
    };
    let mut descriptions = Vec::with_capacity(languages.len());
    for language in languages {
        let typed = input
            .descriptions
            .iter()
            .find(|description| description.lang == language.code)
            .cloned()
            .unwrap_or_default();
        let field = |name: &str| format!("descriptions.{}.{name}", language.code);
        let name = problems.take(
            field("name"),
            required_text(typed.name.as_deref().unwrap_or(""), TITLE_MAX),
        );
        let keyword = problems.take(
            field("keyword"),
            optional_text(typed.keyword.as_deref().unwrap_or(""), KEYWORD_MAX),
        );
        let description = problems.take(
            field("description"),
            optional_text(typed.description.as_deref().unwrap_or(""), DESCRIPTION_MAX),
        );
        if let (Some(name), Some(keyword), Some(description)) = (name, keyword, description) {
            descriptions.push(Description {
                lang: language.code.clone(),
                name: Some(name),
                keyword: Some(keyword),
                description: Some(description),
                content: Some(html(typed.content.as_deref().unwrap_or(""))),
            });
        }
    }
    let codes: Vec<String> = languages.iter().map(|language| language.code.clone()).collect();
    let seo = match input.seo.as_ref().map(|panel| content_meta::review(panel, &codes)) {
        Some(Ok(values)) => Some(values),
        Some(Err(refused)) => {
            for problem in refused {
                let rule = match problem.rule {
                    SeoRule::TooLong { max } => FieldRule::TooLong { max },
                    SeoRule::NotWebUrl => FieldRule::NotWebUrl,
                };
                problems.add(problem.field, rule);
            }
            None
        }
        None => None,
    };
    match (alias, image) {
        (Some(alias), Some(image)) if problems.is_empty() => Ok(Reviewed {
            alias,
            image,
            status: i32::from(flag(&input.status)),
            descriptions,
            seo,
        }),
        _ => Err(problems.into_vec()),
    }
}

/// Replaces the rows of the written languages of page `id` (rows of languages switched off stay).
async fn write_descriptions(id: &str, descriptions: &[Description]) -> laravel::Result<()> {
    let langs: Vec<String> = descriptions.iter().map(|d| d.lang.clone()).collect();
    db::table(DESCRIPTIONS)
        .filter(col("page_id").eq(id.to_string()) & col("lang").is_in(&langs))
        .delete()
        .await?;
    if descriptions.is_empty() {
        return Ok(());
    }
    let rows: Vec<_> = descriptions
        .iter()
        .map(|d| {
            values! {
                page_id: id, lang: d.lang.as_str(), name: d.name.clone(), keyword: d.keyword.clone(),
                description: d.description.clone(), content: d.content.clone(),
            }
        })
        .collect();
    db::table(DESCRIPTIONS).insert(rows).await?;
    Ok(())
}

/// Creates a page of `store` written in `languages`.
///
/// # Errors
///
/// Outer: database failures. Inner: every refused field (nothing written).
///
/// AI-DLC: unit front-admin · story US-FADM-store-content-assignment
pub async fn create(store: &StoreId, input: &PageInput, languages: &[Language]) -> laravel::Result<Checked<String>> {
    let page = match review(input, store, "", languages) {
        Ok(page) => page,
        Err(problems) => return Ok(Err(problems)),
    };
    let id = laravel::str::uuid7().to_string();
    let store = store.as_str().to_string();
    db::transaction(async |_| {
        let now = laravel::now();
        db::table(TABLE)
            .insert(values! {
                id: id.as_str(), image: page.image.as_str(), alias: page.alias.as_str(), status: page.status,
                store_id: store.as_str(), created_at: now.clone(), updated_at: now,
            })
            .await?;
        write_descriptions(&id, &page.descriptions).await?;
        if let Some(seo) = &page.seo {
            content_meta::save(SEO_TYPE, &id, seo).await?;
        }
        SeoContentChanged::saved(SEO_TYPE, &id, &store, None, &page.alias, page.status == 1)
            .dispatch()
            .await
            .map(|_| ())
    })
    .await?;
    content_changed().await;
    content_meta::changed().await;
    Ok(Ok(id))
}

/// Changes page `current` (loaded through the administrator's scope); its store never changes.
///
/// # Errors
///
/// Outer: database failures. Inner: every refused field (nothing written).
///
/// AI-DLC: unit front-admin · story US-FADM-store-single-owner
pub async fn update(current: &PageRow, input: &PageInput, languages: &[Language]) -> laravel::Result<Checked<()>> {
    // WHY: a corrupt owner is never read as the root store, whose image rule is wider.
    let store = StoreId::parse(&current.store_id).map_err(|_| laravel::abort(404))?;
    let page = match review(input, &store, current.image.as_deref().unwrap_or_default(), languages) {
        Ok(page) => page,
        Err(problems) => return Ok(Err(problems)),
    };
    let id = current.id.clone();
    let owner = current.store_id.clone();
    let old_alias = current.alias.clone();
    db::transaction(async |_| {
        db::table(TABLE)
            .filter(col("id").eq(id.clone()) & col("store_id").eq(owner.clone()))
            .update(values! {
                image: page.image.as_str(), alias: page.alias.as_str(), status: page.status,
                updated_at: laravel::now(),
            })
            .await?;
        write_descriptions(&id, &page.descriptions).await?;
        if let Some(seo) = &page.seo {
            content_meta::save(SEO_TYPE, &id, seo).await?;
        }
        SeoContentChanged::saved(SEO_TYPE, &id, &owner, Some(&old_alias), &page.alias, page.status == 1)
            .dispatch()
            .await
            .map(|_| ())
    })
    .await?;
    content_changed().await;
    content_meta::changed().await;
    Ok(Ok(()))
}

/// A page about to be deleted.
#[derive(Debug, db::FromRow)]
struct DeletedPage {
    id: String,
    alias: String,
    store_id: String,
}

/// Deletes the pages among `ids` the administrator may touch, with their descriptions, content SEO rows and
/// custom field values (PHP `FrontPage::deleting`).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit front-admin · story US-FADM-002
pub async fn delete(ids: &[String], filter: &StoreFilter) -> laravel::Result<u64> {
    let ids = visible_ids(TABLE, ids, filter).await?;
    if ids.is_empty() {
        return Ok(0);
    }
    let deleted = db::transaction(async |_| {
        db::table(DESCRIPTIONS)
            .filter(col("page_id").is_in(&ids))
            .delete()
            .await?;
        let gone = db::table(TABLE)
            .select(["id", "alias", "store_id"])
            .filter(col("id").is_in(&ids))
            .get::<DeletedPage>()
            .await?;
        content_meta::forget(SEO_TYPE, &ids).await?;
        delete_custom_fields(TABLE, &ids).await?;
        let deleted = db::table(TABLE).filter(col("id").is_in(&ids)).delete().await?;
        for page in gone {
            SeoContentChanged::deleted(SEO_TYPE, &page.id, &page.store_id, &page.alias)
                .dispatch()
                .await?;
        }
        Ok(deleted)
    })
    .await?;
    content_changed().await;
    content_meta::changed().await;
    Ok(deleted)
}
