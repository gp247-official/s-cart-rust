//! Finds products by keyword through the search index: every keyword term must prefix-match a word of the product
//! (AND), terms expand through the dictionary, the rarest term narrows the others, relevance is the sum of the best
//! weight per term. Before the index is ready, the caller falls back to an escaped `ILIKE` (ADR-storefront-product-search-index).
// @aidlc-unit storefront
// @aidlc-story US-storefront-product-search-index
// @aidlc-story US-SADM-product-list-find
// @aidlc-adr ADR-storefront-product-search-index

use laravel::db;

use super::catalog_read::parse_time;
use super::search_state::{IndexState, status};
use crate::storefront::domain::search::document::NEUTRAL_LANG;
use crate::storefront::domain::search::ranking::{PREFIX_EXPANSION, RARE_TERM_POSTINGS, Ranked, rare_first};
use crate::storefront::domain::search::tokenizer::{keyword, query_terms};

/// Who searches: the storefront reads the page language, the admin also the language-neutral terms (SKU, alias).
///
/// AI-DLC: unit storefront · story US-SADM-product-list-find
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchMode {
    /// Storefront search.
    Storefront,
    /// Admin product list.
    Admin,
}

/// What a keyword resolves to.
///
/// AI-DLC: unit storefront · story US-storefront-product-search-index
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeywordMatch {
    /// No letter or digit: list as if there were no keyword.
    NoKeyword,
    /// Nothing can match (`%`/`_` only, or a term matching no word).
    Nothing,
    /// The index is not ready: match this escaped keyword with `ILIKE`.
    Like(String),
    /// Expanded dictionary term ids, one list per keyword term, for [`ranked`] or [`members_condition`].
    Terms(Vec<Vec<i32>>),
}

/// Expands `raw` against the dictionary.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-storefront-product-search-index
pub async fn resolve(raw: &str) -> laravel::Result<KeywordMatch> {
    let keyword = keyword(raw);
    let terms = query_terms(&keyword);
    if terms.is_empty() {
        return Ok(if keyword.contains(['%', '_']) {
            KeywordMatch::Nothing
        } else {
            KeywordMatch::NoKeyword
        });
    }
    if status().await?.state != IndexState::Ready {
        return Ok(KeywordMatch::Like(like_pattern(&keyword)));
    }
    let mut expanded = Vec::with_capacity(terms.len());
    for term in &terms {
        let ids = expand(term).await?;
        if ids.is_empty() {
            return Ok(KeywordMatch::Nothing);
        }
        expanded.push(ids);
    }
    Ok(KeywordMatch::Terms(expanded))
}

/// `%keyword%` with `!`, `%` and `_` escaped for `ILIKE ... ESCAPE '!'` (`!` as the escape keeps backslashes plain).
///
/// AI-DLC: unit storefront · story US-storefront-product-search-index
pub fn like_pattern(keyword: &str) -> String {
    let mut escaped = String::with_capacity(keyword.len() + 2);
    escaped.push('%');
    for c in keyword.chars() {
        if matches!(c, '!' | '%' | '_') {
            escaped.push('!');
        }
        escaped.push(c);
    }
    escaped.push('%');
    escaped
}

/// Dictionary ids of `term`: exact for a one-character term, else every word starting with it (capped).
async fn expand(term: &str) -> laravel::Result<Vec<i32>> {
    let limit = i64::try_from(PREFIX_EXPANSION).unwrap_or(300);
    // WHY any one character (Latin, digit or CJK) matches exactly: as in S-Cart PHP, a prefix of one character would
    // match too much and adds nothing.
    if term.chars().count() == 1 {
        let term = term.to_string();
        return db::query!("SELECT id FROM gp247_shop_search_term WHERE term = {term}::text")
            .select_as::<i32>()
            .await;
    }
    let prefix = like_pattern(term);
    let prefix = prefix.strip_prefix('%').unwrap_or(&prefix).to_string();
    db::query!("SELECT id FROM gp247_shop_search_term WHERE term LIKE {prefix}::text ESCAPE '!' LIMIT {limit}")
        .select_as::<i32>()
        .await
}

/// Languages a search reads.
fn languages(mode: SearchMode, lang: &str) -> Vec<String> {
    match mode {
        SearchMode::Storefront => vec![lang.to_string()],
        SearchMode::Admin => vec![lang.to_string(), NEUTRAL_LANG.to_string()],
    }
}

#[derive(Debug, Clone, db::FromRow)]
struct Hit {
    product_id: String,
    score: i64,
    sort: i32,
    created_at: String,
}

/// Active, approved products of `store` matching every term in `lang` (so they have a text in it), with their score,
/// shop sort and creation time; the `cap` best scores (ties by product id).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-storefront-product-search-index
pub async fn ranked(
    terms: &[Vec<i32>],
    mode: SearchMode,
    store: &str,
    lang: &str,
    cap: usize,
) -> laravel::Result<Vec<Ranked>> {
    let store = store.to_string();
    let langs = languages(mode, lang);
    let mut term_ids = Vec::new();
    let mut term_numbers = Vec::new();
    for (number, ids) in terms.iter().enumerate() {
        for id in ids {
            term_ids.push(id.to_string());
            term_numbers.push(number.to_string());
        }
    }
    let wanted = i64::try_from(terms.len()).unwrap_or(i64::MAX);
    let cap = i64::try_from(cap).unwrap_or(i64::MAX);
    let rare = rare_term(terms, &langs).await?;
    let hits = match rare {
        None => {
            db::query!(
                "SELECT d.product_id, SUM(s.w)::bigint AS score, MAX(COALESCE(sp.sort, 0)) AS sort,
                        COALESCE(MAX(to_char(sp.created_at, 'YYYY-MM-DD\"T\"HH24:MI:SS')), '') AS created_at FROM (
                   SELECT p.doc_id, x.n, MAX(p.weight) AS w
                   FROM unnest(ARRAY[{...term_ids}]::text[], ARRAY[{...term_numbers}]::text[]) AS x(t, n)
                   JOIN gp247_shop_search_posting p ON p.term_id = x.t::integer
                   WHERE p.lang IN ({...langs})
                   GROUP BY p.doc_id, x.n) s
                 JOIN gp247_shop_search_doc d ON d.id = s.doc_id
                 JOIN gp247_shop_product sp ON sp.id = d.product_id AND sp.store_id = {store} AND sp.status = 1 AND sp.approve = 1
                 GROUP BY d.product_id HAVING COUNT(*) = {wanted}
                 ORDER BY score DESC, d.product_id LIMIT {cap}"
            )
            .select_as::<Hit>()
            .await?
        }
        Some(rare) => {
            let rare: Vec<i32> = rare.clone();
            db::query!(
                "SELECT d.product_id, SUM(s.w)::bigint AS score, MAX(COALESCE(sp.sort, 0)) AS sort,
                        COALESCE(MAX(to_char(sp.created_at, 'YYYY-MM-DD\"T\"HH24:MI:SS')), '') AS created_at FROM (
                   SELECT p.doc_id, x.n, MAX(p.weight) AS w
                   FROM unnest(ARRAY[{...term_ids}]::text[], ARRAY[{...term_numbers}]::text[]) AS x(t, n)
                   JOIN gp247_shop_search_posting p ON p.term_id = x.t::integer
                   WHERE p.lang IN ({...langs})
                     AND p.doc_id IN (SELECT q.doc_id FROM gp247_shop_search_posting q
                                      WHERE q.term_id IN ({...rare}) AND q.lang IN ({...langs}))
                   GROUP BY p.doc_id, x.n) s
                 JOIN gp247_shop_search_doc d ON d.id = s.doc_id
                 JOIN gp247_shop_product sp ON sp.id = d.product_id AND sp.store_id = {store} AND sp.status = 1 AND sp.approve = 1
                 GROUP BY d.product_id HAVING COUNT(*) = {wanted}
                 ORDER BY score DESC, d.product_id LIMIT {cap}"
            )
            .select_as::<Hit>()
            .await?
        }
    };
    Ok(hits
        .into_iter()
        .map(|hit| Ranked {
            created_at: parse_time(&hit.created_at),
            id: hit.product_id,
            score: hit.score,
            sort: hit.sort,
        })
        .collect())
}

/// Dictionary ids of the term to read first, when one is rare enough to narrow the others.
async fn rare_term<'a>(terms: &'a [Vec<i32>], langs: &[String]) -> laravel::Result<Option<&'a Vec<i32>>> {
    if terms.len() < 2 {
        return Ok(None);
    }
    let cap = i64::try_from(RARE_TERM_POSTINGS + 1).unwrap_or(i64::MAX);
    let mut counts = Vec::with_capacity(terms.len());
    for ids in terms {
        let (ids, langs) = (ids.clone(), langs.to_vec());
        let count = db::query!(
            "SELECT COUNT(*)::bigint FROM (SELECT 1 FROM gp247_shop_search_posting
               WHERE term_id IN ({...ids}) AND lang IN ({...langs}) LIMIT {cap}) x"
        )
        .select_as::<i64>()
        .await?
        .into_iter()
        .next()
        .unwrap_or_default();
        counts.push(u64::try_from(count).unwrap_or_default());
    }
    Ok(rare_first(&counts).and_then(|at| terms.get(at)))
}

/// SQL condition "product id matches every term" for a product query (admin list: no score, any order).
///
/// AI-DLC: unit storefront · story US-SADM-product-list-find
pub fn members_condition(terms: &[Vec<i32>], mode: SearchMode, lang: &str) -> db::Raw {
    let langs = languages(mode, lang);
    let mut term_ids = Vec::new();
    let mut term_numbers = Vec::new();
    for (number, ids) in terms.iter().enumerate() {
        for id in ids {
            term_ids.push(id.to_string());
            term_numbers.push(number.to_string());
        }
    }
    let wanted = i64::try_from(terms.len()).unwrap_or(i64::MAX);
    db::raw!(
        "gp247_shop_product.id IN (SELECT d.product_id FROM gp247_shop_search_doc d
           JOIN gp247_shop_search_posting p ON p.doc_id = d.id
           JOIN unnest(ARRAY[{...term_ids}]::text[], ARRAY[{...term_numbers}]::text[]) AS x(t, n) ON p.term_id = x.t::integer
           WHERE p.lang IN ({...langs})
           GROUP BY d.product_id HAVING COUNT(DISTINCT x.n) = {wanted})"
    )
}

/// SQL score of the current product for `terms` (sum of the best weight per term), to order a product query by
/// relevance (admin list).
///
/// AI-DLC: unit storefront · story US-SADM-product-list-find
pub fn score_expression(terms: &[Vec<i32>], mode: SearchMode, lang: &str) -> db::Raw {
    let langs = languages(mode, lang);
    let mut term_ids = Vec::new();
    let mut term_numbers = Vec::new();
    for (number, ids) in terms.iter().enumerate() {
        for id in ids {
            term_ids.push(id.to_string());
            term_numbers.push(number.to_string());
        }
    }
    db::raw!(
        "(SELECT COALESCE(SUM(m.w), 0) FROM (
           SELECT x.n, MAX(p.weight) AS w
           FROM gp247_shop_search_doc d
           JOIN gp247_shop_search_posting p ON p.doc_id = d.id
           JOIN unnest(ARRAY[{...term_ids}]::text[], ARRAY[{...term_numbers}]::text[]) AS x(t, n) ON p.term_id = x.t::integer
           WHERE d.product_id = gp247_shop_product.id AND p.lang IN ({...langs})
           GROUP BY x.n) m)"
    )
}

/// Products matching every term, with their score as `found.score`, to join a product query with: worked out once for the
/// whole query. `lang` leaves out the texts in other languages; without it every language is searched.
///
/// AI-DLC: unit storefront · story US-storefront-product-search-index
pub fn found_with_scores(terms: &[Vec<i32>], lang: Option<&str>) -> db::Raw {
    let any_language = lang.is_none();
    let langs = languages(SearchMode::Admin, lang.unwrap_or(NEUTRAL_LANG));
    let mut term_ids = Vec::new();
    let mut term_numbers = Vec::new();
    for (number, ids) in terms.iter().enumerate() {
        for id in ids {
            term_ids.push(id.to_string());
            term_numbers.push(number.to_string());
        }
    }
    let wanted = i64::try_from(terms.len()).unwrap_or(i64::MAX);
    db::raw!(
        "(SELECT d.product_id, SUM(s.w)::bigint AS score FROM (
            SELECT p.doc_id, x.n, MAX(p.weight) AS w
            FROM unnest(ARRAY[{...term_ids}]::text[], ARRAY[{...term_numbers}]::text[]) AS x(t, n)
            JOIN gp247_shop_search_posting p ON p.term_id = x.t::integer
            WHERE {any_language}::boolean OR p.lang IN ({...langs})
            GROUP BY p.doc_id, x.n) s
          JOIN gp247_shop_search_doc d ON d.id = s.doc_id
          GROUP BY d.product_id HAVING COUNT(*) = {wanted}) AS found"
    )
}

#[cfg(test)]
mod tests {
    use super::like_pattern;

    #[test]
    fn like_patterns_escape_wildcards() {
        assert_eq!(like_pattern(r"50%_a\b!"), r"%50!%!_a\b!!%");
    }
}
