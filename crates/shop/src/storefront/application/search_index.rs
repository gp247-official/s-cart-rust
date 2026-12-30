//! Writes the product search index (`gp247_shop_search_term / _doc / _posting`): reads the indexed fields of a batch
//! of products, builds their postings with the tokenizer and replaces their postings in one transaction per batch.
// @aidlc-unit storefront
// @aidlc-story US-storefront-product-search-index
// @aidlc-story US-CMP-product-search-index-schema
// @aidlc-story US-SADM-product-search-settings
// @aidlc-adr ADR-storefront-product-search-index

use std::collections::{BTreeMap, HashMap};

use laravel::db;

use crate::storefront::domain::search::document::{LanguageText, Postings, SearchDocument};

/// Postings of one product, per language.
type ProductPostings = (String, Vec<(String, Postings)>);

/// Products read per batch.
pub const BATCH: usize = 200;
/// Postings written per statement.
const POSTINGS_PER_INSERT: usize = 500;
/// Product kind of group products, which are not indexed.
pub(crate) const GROUP_KIND: i16 = 2;

#[derive(Debug, Clone, db::FromRow)]
struct ProductRow {
    id: String,
    sku: String,
    alias: String,
    brand: String,
}

#[derive(Debug, Clone, db::FromRow)]
struct TextRow {
    product_id: String,
    lang: String,
    name: String,
    keyword: String,
    description: String,
}

#[derive(Debug, Clone, db::FromRow)]
struct CategoryNameRow {
    product_id: String,
    lang: String,
    name: String,
}

#[derive(Debug, Clone, db::FromRow)]
struct IdRow {
    id: i32,
    key: String,
}

/// A document taken to be written: its product and the claim it is held under.
#[derive(Debug, Clone, db::FromRow)]
struct ClaimedRow {
    id: i32,
    key: String,
    claim: i16,
}

/// Documents of the indexable products among `ids` (group products and missing products have none).
async fn documents(ids: &[String]) -> laravel::Result<BTreeMap<String, SearchDocument>> {
    let ids = ids.to_vec();
    let products = db::query!(
        "SELECT p.id, COALESCE(p.sku, '') AS sku, COALESCE(p.alias, '') AS alias, COALESCE(b.name, '') AS brand
         FROM gp247_shop_product p LEFT JOIN gp247_shop_brand b ON b.id = p.brand_id
         WHERE p.id IN ({...ids}) AND COALESCE(p.kind, 0) <> {GROUP_KIND}"
    )
    .select_as::<ProductRow>()
    .await?;
    let texts = db::query!(
        "SELECT product_id, lang, COALESCE(name, '') AS name, COALESCE(keyword, '') AS keyword,
                COALESCE(description, '') AS description
         FROM gp247_shop_product_description WHERE product_id IN ({...ids}) ORDER BY product_id, lang"
    )
    .select_as::<TextRow>()
    .await?;
    let categories = db::query!(
        "SELECT pc.product_id, d.lang, COALESCE(d.name, '') AS name
         FROM gp247_shop_product_category pc
         JOIN gp247_shop_category_description d ON d.category_id = pc.category_id
         WHERE pc.product_id IN ({...ids}) ORDER BY pc.product_id, pc.category_id"
    )
    .select_as::<CategoryNameRow>()
    .await?;
    let mut category_names: HashMap<(String, String), Vec<String>> = HashMap::new();
    for row in categories {
        category_names
            .entry((row.product_id, row.lang))
            .or_default()
            .push(row.name);
    }
    let mut out: BTreeMap<String, SearchDocument> = products
        .into_iter()
        .map(|p| {
            (
                p.id.clone(),
                SearchDocument {
                    sku: p.sku,
                    alias: p.alias,
                    brand: p.brand,
                    texts: Vec::new(),
                },
            )
        })
        .collect();
    for text in texts {
        if let Some(document) = out.get_mut(&text.product_id) {
            let categories = category_names
                .remove(&(text.product_id.clone(), text.lang.clone()))
                .unwrap_or_default();
            document.texts.push(LanguageText {
                lang: text.lang,
                name: text.name,
                keyword: text.keyword,
                description: text.description,
                categories,
            });
        }
    }
    Ok(out)
}

/// Re-indexes `ids` (any number; read in batches): postings replaced, products gone or not indexable removed.
///
/// WHY the claim: what a batch has read may be out of date by the time it is written. A product marked out of date, or
/// taken by another batch, in between is left to whoever read it later, and is still known to wait should nobody have.
///
/// # Errors
///
/// Database failures (the batch being written rolls back).
///
/// AI-DLC: unit storefront · story US-storefront-product-search-index
pub async fn index_products(ids: &[String]) -> laravel::Result<usize> {
    let mut indexed = 0;
    for batch in ids.chunks(BATCH) {
        let claimed = claim_documents(batch).await?;
        let documents = documents(batch).await?;
        let gone: Vec<String> = batch
            .iter()
            .filter(|id| !documents.contains_key(*id))
            .cloned()
            .collect();
        remove(&gone).await?;
        indexed += write(&documents, &claimed).await?;
    }
    Ok(indexed)
}

/// Writes the postings of `documents`, except of those somebody touched since they were claimed. Returns how many.
async fn write(documents: &BTreeMap<String, SearchDocument>, claimed: &[ClaimedRow]) -> laravel::Result<usize> {
    if documents.is_empty() {
        return Ok(0);
    }
    let postings: Vec<ProductPostings> = documents
        .iter()
        .map(|(id, document)| (id.clone(), document.postings()))
        .collect();
    let mut terms: Vec<String> = postings
        .iter()
        .flat_map(|(_, langs)| {
            langs
                .iter()
                .flat_map(|(_, terms)| terms.iter().map(|(term, _)| term.clone()))
        })
        .collect();
    terms.sort();
    terms.dedup();
    let term_ids = term_ids(&terms).await?;
    let doc_ids: HashMap<&str, i32> = claimed
        .iter()
        .filter(|row| documents.contains_key(&row.key))
        .map(|row| (row.key.as_str(), row.id))
        .collect();
    let mut rows: Vec<(i32, [String; 4])> = Vec::new();
    for (product, langs) in &postings {
        let Some(doc) = doc_ids.get(product.as_str()) else {
            continue;
        };
        for (lang, terms) in langs {
            for (term, weight) in terms {
                if let Some(term_id) = term_ids.get(term) {
                    rows.push((
                        *doc,
                        [term_id.to_string(), lang.clone(), doc.to_string(), weight.to_string()],
                    ));
                }
            }
        }
    }
    let docs: Vec<i32> = doc_ids.values().copied().collect();
    let Some(claim) = claimed.first().map(|row| row.claim) else {
        return Ok(0);
    };
    db::transaction(async |_| {
        let docs: Vec<i32> = db::query!(
            "SELECT id FROM gp247_shop_search_doc WHERE id IN ({...docs}) AND stale = {claim} ORDER BY id FOR UPDATE"
        )
        .select_as::<i32>()
        .await?;
        if docs.is_empty() {
            return Ok(0);
        }
        let rows: Vec<&[String; 4]> = rows
            .iter()
            .filter(|(doc, _)| docs.contains(doc))
            .map(|(_, row)| row)
            .collect();
        db::query!("DELETE FROM gp247_shop_search_posting WHERE doc_id IN ({...docs})")
            .update()
            .await?;
        for chunk in rows.chunks(POSTINGS_PER_INSERT) {
            let column = |at: usize| chunk.iter().map(|row| row[at].clone()).collect::<Vec<_>>();
            let (terms, langs, docs, weights) = (column(0), column(1), column(2), column(3));
            db::query!(
                "INSERT INTO gp247_shop_search_posting (term_id, lang, doc_id, weight)
                 SELECT t::integer, l, d::integer, w::smallint
                 FROM unnest(ARRAY[{...terms}]::text[], ARRAY[{...langs}]::text[], ARRAY[{...docs}]::text[], ARRAY[{...weights}]::text[]) AS x(t, l, d, w)
                 ON CONFLICT DO NOTHING"
            )
            .insert()
            .await?;
        }
        db::query!(
            "UPDATE gp247_shop_search_doc SET stale = 0, indexed_at = CURRENT_TIMESTAMP WHERE id IN ({...docs})"
        )
        .update()
        .await?;
        Ok(docs.len())
    })
    .await
}

/// Ids of `terms`, added to the dictionary when new.
async fn term_ids(terms: &[String]) -> laravel::Result<HashMap<String, i32>> {
    let mut ids = HashMap::new();
    for chunk in terms.chunks(POSTINGS_PER_INSERT) {
        let chunk = chunk.to_vec();
        db::query!(
            "INSERT INTO gp247_shop_search_term (term) SELECT x FROM unnest(ARRAY[{...chunk}]::text[]) AS x
             ON CONFLICT (term) DO NOTHING"
        )
        .insert()
        .await?;
        let rows = db::query!("SELECT id, term AS key FROM gp247_shop_search_term WHERE term IN ({...chunk})")
            .select_as::<IdRow>()
            .await?;
        ids.extend(rows.into_iter().map(|row| (row.key, row.id)));
    }
    Ok(ids)
}

/// The documents of `products`, created when missing, each marked with a claim of this call: out of date until written.
async fn claim_documents(products: &[String]) -> laravel::Result<Vec<ClaimedRow>> {
    let products = products.to_vec();
    // `stale`: 0 is up to date, 1 is out of date, any other number is the claim of whoever reads the product now.
    // WHY in order: two batches with the same products then wait for each other instead of locking each other out.
    db::query!(
        "INSERT INTO gp247_shop_search_doc (product_id, stale)
         SELECT x, claim FROM (SELECT DISTINCT unnest(ARRAY[{...products}]::text[]) AS x) AS products,
              (SELECT (2 + floor(random() * 32765))::smallint AS claim) AS claims
         ORDER BY x
         ON CONFLICT (product_id) DO UPDATE SET stale = EXCLUDED.stale
         RETURNING id, product_id AS key, stale AS claim"
    )
    .select_as::<ClaimedRow>()
    .await
}

/// Removes `products` from the index.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-storefront-product-search-index
pub async fn remove(products: &[String]) -> laravel::Result<()> {
    if products.is_empty() {
        return Ok(());
    }
    let products = products.to_vec();
    db::transaction(async |_| {
        db::query!(
            "DELETE FROM gp247_shop_search_posting WHERE doc_id IN
             (SELECT id FROM gp247_shop_search_doc WHERE product_id IN ({...products}))"
        )
        .update()
        .await?;
        db::query!("DELETE FROM gp247_shop_search_doc WHERE product_id IN ({...products})")
            .update()
            .await?;
        Ok(())
    })
    .await
}

/// Marks the documents of the products of a brand or category stale (their names changed).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-storefront-product-search-index
pub async fn mark_stale(kind: &str, ids: &[String]) -> laravel::Result<u64> {
    if ids.is_empty() {
        return Ok(0);
    }
    let ids = ids.to_vec();
    match kind {
        "brand" => {
            db::query!(
                "UPDATE gp247_shop_search_doc SET stale = 1 WHERE product_id IN
                 (SELECT id FROM gp247_shop_product WHERE brand_id IN ({...ids}))"
            )
            .update()
            .await
        }
        "category" => {
            db::query!(
                "UPDATE gp247_shop_search_doc SET stale = 1 WHERE product_id IN
                 (SELECT product_id FROM gp247_shop_product_category WHERE category_id IN ({...ids}))"
            )
            .update()
            .await
        }
        _ => Ok(0),
    }
}

/// Marks the documents of `products` stale: something about them was saved, and the index does not show it yet.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-CMP-product-search-index-schema
pub async fn mark_saved(products: &[String]) -> laravel::Result<u64> {
    if products.is_empty() {
        return Ok(0);
    }
    let products = products.to_vec();
    db::query!("UPDATE gp247_shop_search_doc SET stale = 1 WHERE product_id IN ({...products})")
        .update()
        .await
}

/// Products the index does not show as they are, at most `limit`: their document is stale, or they have none yet.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-CMP-product-search-index-schema
pub async fn waiting_products(limit: usize) -> laravel::Result<Vec<String>> {
    let limit = i64::try_from(limit).unwrap_or(i64::MAX);
    db::query!(
        "SELECT p.id FROM gp247_shop_product p LEFT JOIN gp247_shop_search_doc d ON d.product_id = p.id
         WHERE COALESCE(p.kind, 0) <> {GROUP_KIND} AND (d.id IS NULL OR d.stale <> 0) ORDER BY p.id LIMIT {limit}"
    )
    .select_as::<String>()
    .await
}

/// How far the index is.
///
/// AI-DLC: unit storefront · story US-SADM-product-search-settings
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, db::FromRow)]
pub struct IndexProgress {
    /// Products that belong in the index.
    pub products: i64,
    /// Of these, the ones it shows as they are.
    pub indexed: i64,
    /// Products a running rebuild has passed.
    pub passed: i64,
}

impl IndexProgress {
    /// Products that wait to be indexed (again).
    pub fn waiting(&self) -> i64 {
        (self.products - self.indexed).max(0)
    }

    /// Whole per cent of `products` a rebuild has passed; 100 only when it has passed all.
    pub fn percent(&self) -> i64 {
        if self.products <= 0 {
            100
        } else {
            (self.passed.clamp(0, self.products) * 100) / self.products
        }
    }
}

/// How far the index is, and a rebuild that stands at `cursor`.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-SADM-product-search-settings
pub async fn progress(cursor: Option<&str>) -> laravel::Result<IndexProgress> {
    let cursor = cursor.unwrap_or_default().to_string();
    Ok(db::query!(
        "SELECT COUNT(*) AS products, COUNT(*) FILTER (WHERE d.stale = 0) AS indexed,
                COUNT(*) FILTER (WHERE p.id COLLATE \"C\" <= {cursor}::text COLLATE \"C\") AS passed
         FROM gp247_shop_product p LEFT JOIN gp247_shop_search_doc d ON d.product_id = p.id
         WHERE COALESCE(p.kind, 0) <> {GROUP_KIND}"
    )
    .select_one_as::<IndexProgress>()
    .await?
    .unwrap_or_default())
}

/// The next `limit` product ids after `cursor` (rebuild order).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-SADM-product-search-settings
pub async fn products_after(cursor: &str, limit: usize) -> laravel::Result<Vec<String>> {
    let (cursor, limit) = (cursor.to_string(), i64::try_from(limit).unwrap_or(i64::MAX));
    db::query!(
        "SELECT id FROM gp247_shop_product WHERE id COLLATE \"C\" > {cursor}::text COLLATE \"C\"
         ORDER BY id COLLATE \"C\" LIMIT {limit}"
    )
    .select_as::<String>()
    .await
}

/// Removes documents whose product no longer exists.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-SADM-product-search-settings
pub async fn remove_orphans() -> laravel::Result<()> {
    let orphans = db::query!(
        "SELECT d.product_id FROM gp247_shop_search_doc d
         LEFT JOIN gp247_shop_product p ON p.id = d.product_id WHERE p.id IS NULL"
    )
    .select_as::<String>()
    .await?;
    remove(&orphans).await
}

/// Refreshes the planner statistics of the index tables (after a full build).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-SADM-product-search-settings
pub async fn refresh_statistics() -> laravel::Result<()> {
    db::query!("ANALYZE gp247_shop_search_term, gp247_shop_search_doc, gp247_shop_search_posting")
        .update()
        .await
        .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rebuild_is_at_a_hundred_per_cent_only_when_it_passed_every_product() {
        let at = |products, passed| {
            IndexProgress {
                products,
                passed,
                ..IndexProgress::default()
            }
            .percent()
        };
        assert_eq!((at(3, 0), at(3, 2), at(3, 3)), (0, 66, 100));
        assert_eq!((at(1000, 999), at(0, 0)), (99, 100));
    }
}
