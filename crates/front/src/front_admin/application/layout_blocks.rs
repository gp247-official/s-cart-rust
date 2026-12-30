//! Layout blocks (US-FADM-004, S-Cart PHP `LayoutBlockManager`): a named block of a store placed at a position of
//! the layout on some page types, as HTML, a block view or the content of a page. The pickers come from what the
//! storefront renders (ADR-front-admin-layout-block-pickers): the position list of the base layout, the declared
//! page types (plus well-formed custom tokens), the block views of the store's template, then of the registry, then of
//! the declarative plugins running for the store, and the pages of the store. A block belongs to the template its store used when it was created.
// @aidlc-unit front-admin
// @aidlc-story US-FADM-004
// @aidlc-story US-FADM-store-single-owner
// @aidlc-story US-FADM-store-content-assignment

use std::collections::BTreeSet;

use gp247_core::admin_shell::application::list_search::keyword_filter;
use gp247_core::admin_shell::domain::list_query::{ListColumn, ListQuery, ListSpec, SortDir};
use gp247_core::kernel::StoreId;
use laravel::db::{self, col, values};
use laravel::pagination::Paginator;
use serde::Serialize;

use super::records::{StoreFilter, ordered, scoped, visible_ids};
use crate::front_admin::domain::layout::{KINDS, page_scope, position};
use crate::front_admin::domain::problems::{
    Checked, FieldRule, Problems, flag, html, one_of, required_text, sort_order,
};
use crate::frontend_template_dev::ThemeEngine;
use crate::frontend_template_dev::application::resolver::store_template_key;
use crate::frontend_template_dev::application::theme_engine::InstalledPackage;
use crate::frontend_template_dev::domain::manifest::valid_name;

/// Table of layout blocks.
pub const TABLE: &str = "gp247_front_layout_block";
/// Longest name (PHP rule).
pub const NAME_MAX: usize = 255;
/// Template key of a store that renders the base screens only.
pub const BASE_TEMPLATE: &str = "base";

/// Columns of the list.
const COLUMNS: &[ListColumn] = &[
    ListColumn {
        key: "name",
        label: "admin.layout_block.name",
        sortable: true,
        searchable: true,
    },
    ListColumn {
        key: "type",
        label: "admin.layout_block.type",
        sortable: true,
        searchable: false,
    },
    ListColumn {
        key: "position",
        label: "admin.layout_block.position",
        sortable: true,
        searchable: false,
    },
    ListColumn {
        key: "template",
        label: "admin.layout_block.template",
        sortable: false,
        searchable: false,
    },
    ListColumn {
        key: "sort",
        label: "admin.layout_block.sort",
        sortable: true,
        searchable: false,
    },
    ListColumn {
        key: "status",
        label: "admin.layout_block.status",
        sortable: true,
        searchable: false,
    },
];

/// What the list allows; blocks are ordered by sort position.
///
/// AI-DLC: unit front-admin · story US-FADM-004
pub const LIST: ListSpec = ListSpec {
    columns: COLUMNS,
    default_sort: "sort",
    default_dir: SortDir::Asc,
};

/// A block as the list and the form show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, db::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct BlockRow {
    /// Id.
    pub id: String,
    /// Name.
    pub name: String,
    /// Position.
    pub position: String,
    /// `*` or comma list of page types.
    pub page: Option<String>,
    /// `html`, `view` or `page`.
    #[serde(rename = "type")]
    pub kind: String,
    /// HTML, view name or page alias.
    pub text: Option<String>,
    /// `1` shown on the storefront.
    pub status: i16,
    /// Sort position.
    pub sort: i32,
    /// Owning store.
    pub store_id: String,
    /// Template the block belongs to.
    pub template: String,
}

/// A block as the form submits it.
///
/// AI-DLC: unit front-admin · story US-FADM-004
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BlockInput {
    /// Name.
    pub name: String,
    /// Position.
    pub position: String,
    /// Page types (`*` or tokens).
    pub page: Vec<String>,
    /// Kind.
    pub kind: String,
    /// HTML, view name or page alias.
    pub text: String,
    /// Sort position.
    pub sort: String,
    /// Switch.
    pub status: String,
}

/// What a store's blocks may use: its template key and the block views of that template, of the registry and of plugins.
///
/// AI-DLC: unit front-admin · story US-FADM-004
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StoreBlocks {
    /// Template the store renders with (`base` when none is installed).
    pub template: String,
    /// Block views, by name, template files first.
    pub views: Vec<String>,
}

/// Columns read for a row (`type` read as `kind`).
fn selection() -> Vec<db::Selection> {
    let mut columns: Vec<db::Selection> = [
        "id", "name", "position", "page", "text", "status", "sort", "store_id", "template",
    ]
    .into_iter()
    .map(|name| col(name).into())
    .collect();
    columns.push(col("type").alias("kind"));
    columns
}

/// Blocks of the list in state `query`.
fn matching(query: &ListQuery, filter: &StoreFilter) -> db::Builder {
    scoped(db::table(TABLE).select(selection()), "store_id", filter).filter(keyword_filter(&LIST, query))
}

/// A page of blocks.
///
/// # Errors
///
/// Database failures.
pub async fn list(query: &ListQuery, filter: &StoreFilter) -> laravel::Result<Paginator<BlockRow>> {
    ordered(matching(query, filter), query, "id")
        .paginate::<BlockRow>(query.per_page)
        .page(query.page)
        .await
}

/// Ids of the blocks in list order.
///
/// # Errors
///
/// Database failures.
pub async fn listed_ids(query: &ListQuery, filter: &StoreFilter) -> laravel::Result<Vec<String>> {
    ordered(matching(query, filter), query, "id")
        .pluck::<String>("id")
        .await
}

/// Number of blocks in the list.
///
/// # Errors
///
/// Database failures.
pub async fn count(query: &ListQuery, filter: &StoreFilter) -> laravel::Result<u64> {
    matching(query, filter).count().await
}

/// Block `id`, when the administrator may see it.
///
/// # Errors
///
/// Database failures.
pub async fn find(id: &str, filter: &StoreFilter) -> laravel::Result<Option<BlockRow>> {
    scoped(db::table(TABLE).select(selection()), "store_id", filter)
        .filter(col("id").eq(id.to_string()))
        .first::<BlockRow>()
        .await
}

/// The template `store` renders with and the block views it offers: files `views/blocks/*.html` of that template, then
/// blocks registered by crates, then those of the declarative plugins running for `store` (the first to have a name wins,
/// as in rendering).
///
/// # Errors
///
/// Database or container failures.
///
/// AI-DLC: unit front-admin · story US-FADM-004
pub async fn store_blocks(store: &StoreId) -> laravel::Result<StoreBlocks> {
    let engine = laravel::resolve::<ThemeEngine>().await?;
    let key = store_template_key(store).await?;
    let index = engine.installed().await;
    let package = index.choose(key.as_deref(), &engine.settings().default_key);
    Ok(StoreBlocks {
        template: package.map_or_else(|| BASE_TEMPLATE.to_string(), |package| package.key.clone()),
        views: block_views(&engine, package, store).await,
    })
}

/// Block views a block of `store` made for `template` may use (an older template's own files when it is still installed).
///
/// # Errors
///
/// Container failures.
///
/// AI-DLC: unit front-admin · story US-FADM-004
pub async fn template_views(template: &str, store: &StoreId) -> laravel::Result<Vec<String>> {
    let engine = laravel::resolve::<ThemeEngine>().await?;
    let index = engine.installed().await;
    Ok(block_views(&engine, index.get(template), store).await)
}

/// Files `views/blocks/*.html` of `package`, then the registered blocks, then those of the declarative plugins running for
/// `store`; each name once.
async fn block_views(engine: &ThemeEngine, package: Option<&InstalledPackage>, store: &StoreId) -> Vec<String> {
    let mut views: Vec<String> = package
        .map(|package| template_block_views(&package.root.join("views").join("blocks")))
        .unwrap_or_default();
    let registered: BTreeSet<String> = engine
        .extensions()
        .blocks
        .entries()
        .map(|(name, _)| name.to_string())
        .collect();
    for name in registered.into_iter().chain(plugin_block_views(engine, store).await) {
        if !views.contains(&name) {
            views.push(name);
        }
    }
    views
}

/// Names of the blocks the declarative plugins running for `store` bring, sorted; a name no layout block can have is left
/// out, since rendering skips it.
async fn plugin_block_views(engine: &ThemeEngine, store: &StoreId) -> BTreeSet<String> {
    let Some(active) = engine.active_extensions() else {
        return BTreeSet::new();
    };
    active
        .current()
        .await
        .partials(store)
        .into_iter()
        .filter(|partial| partial.kind == "blocks" && valid_name(&partial.name))
        .map(|partial| partial.name)
        .collect()
}

/// Names of the `.html` files directly in `dir`, sorted.
fn template_block_views(dir: &std::path::Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter_map(|entry| {
            entry
                .file_name()
                .to_str()
                .and_then(|name| name.strip_suffix(".html"))
                .map(str::to_string)
        })
        .collect();
    names.sort();
    names
}

/// Aliases of the pages of `store`, for blocks of kind `page` (every status, as PHP).
///
/// # Errors
///
/// Database failures.
pub async fn page_aliases(store: &StoreId) -> laravel::Result<Vec<String>> {
    db::table("gp247_front_page")
        .filter(col("store_id").eq(store.as_str().to_string()))
        .order_by(col("alias").asc())
        .pluck::<String>("alias")
        .await
}

/// A block checked against the field rules.
struct Reviewed {
    name: String,
    position: &'static str,
    page: String,
    kind: &'static str,
    text: String,
    sort: i32,
    status: i16,
}

/// Checks the fields of a block of `store` whose template offers block views `views`; a page must be one of the
/// store's.
async fn review(
    input: &BlockInput,
    store: &StoreId,
    views: &[String],
    writer: &Writer<'_>,
) -> laravel::Result<Checked<Reviewed>> {
    let mut problems = Problems::new();
    let name = problems.take("name", required_text(&input.name, NAME_MAX));
    let position = problems.take("position", position(&input.position));
    let page = problems.take("page", page_scope(&input.page));
    let kind = problems.take("type", one_of(&input.kind, &KINDS));
    let sort = problems.take("sort", sort_order(&input.sort));
    let text = match kind {
        Some("html") => {
            let text = html(&input.text);
            let text = if text.trim().is_empty() {
                Err(FieldRule::Required)
            } else {
                Ok(text)
            };
            if let Some((field, rule)) = text.as_deref().ok().and_then(|text| writer.refusal(text)) {
                problems.take::<()>(field, Err(rule));
            }
            problems.take("text", text)
        }
        Some(kind) => {
            let wanted = input.text.trim().to_string();
            let offered = if kind == "view" {
                views.to_vec()
            } else {
                page_aliases(store).await?
            };
            let checked = if wanted.is_empty() {
                Err(FieldRule::Required)
            } else if offered.contains(&wanted) {
                Ok(wanted)
            } else {
                Err(FieldRule::NotAllowed)
            };
            problems.take("text", checked)
        }
        None => None,
    };
    Ok(match (name, position, page, kind, text, sort) {
        (Some(name), Some(position), Some(page), Some(kind), Some(text), Some(sort)) if problems.is_empty() => {
            Ok(Reviewed {
                name,
                position,
                page,
                kind,
                text,
                sort,
                status: flag(&input.status),
            })
        }
        _ => Err(problems.into_vec()),
    })
}

/// Who saves a block.
///
/// Raw HTML runs in the browser of every visitor, administrators included, and beside the admin area. So only an
/// administrator writes it, and only after typing their own password again: an open session alone must not be enough to
/// leave a script that waits for the next password. Everybody else may still move or rename a raw block that stays as it is.
///
/// AI-DLC: unit front-admin · story US-FADM-004
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Author {
    /// Somebody with a permission for the screen.
    Staff,
    /// An administrator who did not type their password.
    Administrator,
    /// An administrator who typed their own password with this form.
    ConfirmedAdministrator,
}

/// An author and the block they change.
struct Writer<'a> {
    author: Author,
    current: Option<&'a BlockRow>,
}

impl Writer<'_> {
    /// Why the raw HTML `text` may not be saved, and the field that says so; `None` when it may.
    fn refusal(&self, text: &str) -> Option<(&'static str, FieldRule)> {
        let kept = self
            .current
            .is_some_and(|block| block.kind == "html" && block.text.as_deref() == Some(text));
        match self.author {
            _ if kept => None,
            Author::ConfirmedAdministrator => None,
            Author::Administrator => Some(("current_password", FieldRule::OwnPasswordNeeded)),
            Author::Staff => Some(("type", FieldRule::AdministratorsOnly)),
        }
    }
}

/// Creates a block of `store` for the template the store renders with now.
///
/// # Errors
///
/// Outer: database failures. Inner: every refused field (nothing written).
///
/// AI-DLC: unit front-admin · story US-FADM-store-content-assignment
pub async fn create(store: &StoreId, input: &BlockInput, author: Author) -> laravel::Result<Checked<String>> {
    let StoreBlocks { template, views } = store_blocks(store).await?;
    let writer = Writer { author, current: None };
    let block = match review(input, store, &views, &writer).await? {
        Ok(block) => block,
        Err(problems) => return Ok(Err(problems)),
    };
    let id = laravel::str::uuid7().to_string();
    let now = laravel::now();
    db::table(TABLE)
        .insert(values! {
            id: id.as_str(), name: block.name.as_str(), position: block.position, page: block.page.as_str(),
            "type": block.kind, text: block.text.as_str(), status: block.status, sort: block.sort,
            store_id: store.as_str(), template: template.as_str(), created_at: now.clone(), updated_at: now,
        })
        .await?;
    Ok(Ok(id))
}

/// Changes block `current` (loaded through the administrator's scope); its store and template never change.
///
/// # Errors
///
/// Outer: database failures. Inner: every refused field (nothing written).
///
/// AI-DLC: unit front-admin · story US-FADM-store-single-owner
pub async fn update(
    current: &BlockRow,
    store: &StoreId,
    input: &BlockInput,
    author: Author,
) -> laravel::Result<Checked<()>> {
    // WHY: a block keeps the template it was made for; its view is checked against that template's blocks.
    let views = template_views(&current.template, store).await?;
    let writer = Writer {
        author,
        current: Some(current),
    };
    let block = match review(input, store, &views, &writer).await? {
        Ok(block) => block,
        Err(problems) => return Ok(Err(problems)),
    };
    db::table(TABLE)
        .filter(col("id").eq(current.id.clone()) & col("store_id").eq(current.store_id.clone()))
        .update(values! {
            name: block.name.as_str(), position: block.position, page: block.page.as_str(), "type": block.kind,
            text: block.text.as_str(), status: block.status, sort: block.sort, updated_at: laravel::now(),
        })
        .await?;
    Ok(Ok(()))
}

/// Deletes the blocks among `ids` the administrator may touch.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit front-admin · story US-FADM-004
pub async fn delete(ids: &[String], filter: &StoreFilter) -> laravel::Result<u64> {
    let ids = visible_ids(TABLE, ids, filter).await?;
    if ids.is_empty() {
        return Ok(0);
    }
    db::table(TABLE).filter(col("id").is_in(&ids)).delete().await
}
