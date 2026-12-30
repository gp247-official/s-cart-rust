//! Categories, brands and tags of a store as the storefront shows them, cached per catalog version
//! (`shop.catalog`, moved by every catalog write of the admin).
// @aidlc-unit storefront
// @aidlc-story US-LW-store-single-owner-read
// @aidlc-story US-LW-product-tag-filter
// @aidlc-adr ADR-storefront-catalog-read-model
// @aidlc-adr ADR-storefront-screen-context-contributors

use std::collections::{BTreeMap, HashSet};
use std::time::Duration;

use gp247_core::compat_foundation::application::content_cache;
use gp247_core::kernel::{Locale, StoreId};
use laravel::db;
use serde::{Deserialize, Serialize};

use crate::shop_admin::application::events::CATALOG_CACHE_GROUP;

/// Longest a cached copy lives when no write moved the catalog group.
const TAXONOMY_TTL: Duration = Duration::from_secs(600);
/// Levels of sub-categories a category page includes (PHP `getListSub`).
const SUB_LEVELS: usize = 2;

/// An active category.
///
/// AI-DLC: unit storefront · story US-LW-store-single-owner-read
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, db::FromRow)]
pub struct Category {
    /// Id.
    pub id: String,
    /// Name in the page language.
    pub name: String,
    /// URL alias.
    pub alias: String,
    /// Parent id (`'0'` or empty at the top).
    pub parent: String,
    /// Image path.
    pub image: String,
    /// Meta keywords.
    pub keyword: String,
    /// Meta description.
    pub description: String,
}

/// An active brand.
///
/// AI-DLC: unit storefront · story US-LW-store-single-owner-read
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, db::FromRow)]
pub struct Brand {
    /// Id.
    pub id: String,
    /// Name.
    pub name: String,
    /// URL alias.
    pub alias: String,
    /// Logo path.
    pub image: String,
}

/// An active product tag.
///
/// AI-DLC: unit storefront · story US-LW-product-tag-filter
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, db::FromRow)]
pub struct Tag {
    /// Id.
    pub id: i32,
    /// Name.
    pub name: String,
    /// URL alias.
    pub alias: String,
}

/// Categories, brands and tags of one store in one language.
///
/// AI-DLC: unit storefront · story US-LW-store-single-owner-read
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Taxonomy {
    /// Categories with a name in the language, by sort.
    pub categories: Vec<Category>,
    /// Brands, by sort.
    pub brands: Vec<Brand>,
    /// Tags, by sort.
    pub tags: Vec<Tag>,
}

impl Taxonomy {
    /// The category with `alias`.
    pub fn category(&self, alias: &str) -> Option<&Category> {
        self.categories.iter().find(|category| category.alias == alias)
    }

    /// The brand with `alias`.
    pub fn brand(&self, alias: &str) -> Option<&Brand> {
        self.brands.iter().find(|brand| brand.alias == alias)
    }

    /// The tag with `alias`.
    pub fn tag(&self, alias: &str) -> Option<&Tag> {
        self.tags.iter().find(|tag| tag.alias == alias)
    }

    /// Children of category `id`.
    pub fn children<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a Category> + 'a {
        self.categories.iter().filter(move |category| category.parent == id)
    }

    /// `id` and its sub-categories two levels down, the set a category page lists products of.
    ///
    /// AI-DLC: unit storefront · story US-LW-005
    pub fn with_subcategories(&self, id: &str) -> Vec<String> {
        let mut ids = vec![id.to_string()];
        let mut level = vec![id.to_string()];
        for _ in 0..SUB_LEVELS {
            level = level
                .iter()
                .flat_map(|parent| self.children(parent).map(|child| child.id.clone()))
                .collect();
            ids.extend(level.iter().cloned());
        }
        ids
    }

    /// Top categories with their children, for `categories_tree` (`url` built by `url_of`).
    pub fn tree(&self, url_of: &dyn Fn(&str) -> String) -> serde_json::Value {
        let by_parent: BTreeMap<&str, Vec<&Category>> = self.categories.iter().fold(BTreeMap::new(), |mut map, c| {
            map.entry(c.parent.as_str()).or_default().push(c);
            map
        });
        let ids: HashSet<&str> = self.categories.iter().map(|c| c.id.as_str()).collect();
        let roots: Vec<&Category> = self
            .categories
            .iter()
            .filter(|c| !ids.contains(&c.parent.as_str()))
            .collect();
        serde_json::Value::Array(roots.into_iter().map(|c| node(c, &by_parent, url_of, 0)).collect())
    }
}

/// One node of the category tree.
fn node(
    category: &Category,
    by_parent: &BTreeMap<&str, Vec<&Category>>,
    url_of: &dyn Fn(&str) -> String,
    depth: usize,
) -> serde_json::Value {
    let children: Vec<serde_json::Value> = match depth < SUB_LEVELS {
        true => by_parent
            .get(category.id.as_str())
            .map(|children| {
                children
                    .iter()
                    .map(|child| node(child, by_parent, url_of, depth + 1))
                    .collect()
            })
            .unwrap_or_default(),
        false => Vec::new(),
    };
    serde_json::json!({
        "id": category.id,
        "name": category.name,
        "url": url_of(&category.alias),
        "image_url": category.image,
        "children": children,
    })
}

/// Categories, brands and tags of `store` in `locale`.
///
/// # Errors
///
/// Database or cache failures.
///
/// AI-DLC: unit storefront · story US-LW-store-single-owner-read
pub async fn taxonomy(store: &StoreId, locale: &Locale) -> laravel::Result<Taxonomy> {
    let key = format!("gp247:storefront:taxonomy:{}:{}", store.as_str(), locale.as_str());
    let (store, lang) = (store.as_str().to_string(), locale.as_str().to_string());
    content_cache::remember(&[CATALOG_CACHE_GROUP], &key, TAXONOMY_TTL, async move || {
        load(&store, &lang).await
    })
    .await
}

async fn load(store: &str, lang: &str) -> laravel::Result<Taxonomy> {
    let categories = db::query!(
        "SELECT c.id, d.name, c.alias, COALESCE(c.parent, '0') AS parent, COALESCE(c.image, '') AS image,
                COALESCE(d.keyword, '') AS keyword, COALESCE(d.description, '') AS description
         FROM gp247_shop_category c
         JOIN gp247_shop_category_description d ON d.category_id = c.id AND d.lang = {lang} AND d.name IS NOT NULL
         WHERE c.store_id = {store} AND c.status = 1
         ORDER BY c.sort, c.id"
    )
    .select_as::<Category>()
    .await?;
    let brands = db::query!(
        "SELECT id, COALESCE(name, '') AS name, alias, COALESCE(image, '') AS image FROM gp247_shop_brand
         WHERE store_id = {store} AND status = 1 ORDER BY sort, name, id"
    )
    .select_as::<Brand>()
    .await?;
    let tags = db::query!(
        "SELECT id, name, alias FROM gp247_shop_product_tag WHERE store_id = {store} AND status = 1 ORDER BY sort, name"
    )
    .select_as::<Tag>()
    .await?;
    Ok(Taxonomy {
        categories,
        brands,
        tags,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn category(id: &str, parent: &str) -> Category {
        Category {
            id: id.into(),
            name: id.into(),
            alias: id.into(),
            parent: parent.into(),
            image: String::new(),
            keyword: String::new(),
            description: String::new(),
        }
    }

    #[test]
    fn a_category_page_covers_two_levels_of_sub_categories() {
        let taxonomy = Taxonomy {
            categories: vec![
                category("a", "0"),
                category("b", "a"),
                category("c", "b"),
                category("d", "c"),
            ],
            ..Taxonomy::default()
        };
        assert_eq!(taxonomy.with_subcategories("a"), ["a", "b", "c"]);
        let tree = taxonomy.tree(&|alias| format!("/category/{alias}"));
        assert_eq!(tree[0]["children"][0]["children"][0]["id"], "c");
        assert_eq!(
            tree[0]["children"][0]["children"][0]["children"]
                .as_array()
                .map(Vec::len),
            Some(0)
        );
    }
}
