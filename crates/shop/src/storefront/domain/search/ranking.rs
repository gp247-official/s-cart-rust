//! Ranking rules of a search, as S-Cart PHP applies them (`DatabaseDriver`, `ProductSearch`): which term is read
//! first, when the relevance window is used and how products inside it are ordered.
// @aidlc-unit storefront
// @aidlc-story US-storefront-product-search-index
// @aidlc-adr ADR-storefront-product-search-index

use std::cmp::Ordering;

use laravel::time::civil::DateTime;

/// Products the relevance window ranks (best first) on a plain storefront search.
pub const RELEVANCE_WINDOW: usize = 1000;
/// A term with at most this many postings is read first and narrows the others.
pub const RARE_TERM_POSTINGS: u64 = 5000;
/// Dictionary terms one keyword term expands to by prefix.
pub const PREFIX_EXPANSION: usize = 300;

/// The term to read first: when there are two terms or more, the rarest one if it has at most
/// [`RARE_TERM_POSTINGS`] postings while another term has more (otherwise narrowing gains nothing).
///
/// AI-DLC: unit storefront · story US-storefront-product-search-index
pub fn rare_first(postings_per_term: &[u64]) -> Option<usize> {
    if postings_per_term.len() < 2 {
        return None;
    }
    let (rarest, fewest) = postings_per_term.iter().enumerate().min_by_key(|(_, count)| **count)?;
    let crowded = postings_per_term.iter().any(|count| *count > RARE_TERM_POSTINGS);
    (*fewest <= RARE_TERM_POSTINGS && crowded).then_some(rarest)
}

/// What a search asks besides the keyword.
///
/// AI-DLC: unit storefront · story US-storefront-product-search-index
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchShape {
    /// The shopper chose a sort order.
    pub sorted: bool,
    /// Any other filter is set (category, brand, price, tag).
    pub filtered: bool,
    /// The site serves more than one store.
    pub multi_store: bool,
}

impl SearchShape {
    /// Whether the relevance window ranks the results: a plain storefront keyword search on a single-store site.
    ///
    /// AI-DLC: unit storefront · story US-storefront-product-search-index
    pub fn uses_window(self) -> bool {
        !(self.sorted || self.filtered || self.multi_store)
    }
}

/// A product found by the index, with what orders it inside the window.
///
/// AI-DLC: unit storefront · story US-storefront-product-search-index
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ranked {
    /// Product id.
    pub id: String,
    /// Relevance score.
    pub score: i64,
    /// Shop sort position.
    pub sort: i32,
    /// Creation time.
    pub created_at: Option<DateTime>,
}

/// Orders the window: score (high first), then shop sort, then newest, then the order the index returned.
///
/// AI-DLC: unit storefront · story US-storefront-product-search-index
pub fn order_window(found: Vec<Ranked>) -> Vec<String> {
    let mut indexed: Vec<(usize, Ranked)> = found.into_iter().enumerate().collect();
    indexed.sort_by(|(left_at, left), (right_at, right)| {
        right
            .score
            .cmp(&left.score)
            .then(left.sort.cmp(&right.sort))
            .then_with(|| newest_first(left.created_at, right.created_at))
            .then(left_at.cmp(right_at))
    });
    indexed.into_iter().map(|(_, ranked)| ranked.id).collect()
}

/// Newest first; a missing time goes last.
fn newest_first(left: Option<DateTime>, right: Option<DateTime>) -> Ordering {
    match (left, right) {
        (Some(left), Some(right)) => right.cmp(&left),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rare_term_goes_first_only_when_another_is_crowded() {
        assert_eq!(rare_first(&[60_000, 12]), Some(1));
        assert_eq!(rare_first(&[100, 12]), None);
        assert_eq!(rare_first(&[60_000, 70_000]), None);
        assert_eq!(rare_first(&[12]), None);
    }

    #[test]
    fn the_window_is_for_plain_single_store_searches() {
        let plain = SearchShape {
            sorted: false,
            filtered: false,
            multi_store: false,
        };
        assert!(plain.uses_window());
        assert!(!SearchShape { sorted: true, ..plain }.uses_window());
        assert!(
            !SearchShape {
                multi_store: true,
                ..plain
            }
            .uses_window()
        );
    }

    #[test]
    fn inside_the_window_score_then_sort_then_newest_then_index_order() {
        let at = |text: &str| Some(text.parse().unwrap());
        let ranked = |id: &str, score, sort, created| Ranked {
            id: id.into(),
            score,
            sort,
            created_at: created,
        };
        let order = order_window(vec![
            ranked("a", 10, 1, at("2026-01-01 00:00:00")),
            ranked("b", 18, 5, None),
            ranked("c", 10, 0, at("2026-01-01 00:00:00")),
            ranked("d", 10, 1, at("2026-06-01 00:00:00")),
            ranked("e", 10, 1, at("2026-01-01 00:00:00")),
        ]);
        assert_eq!(order, ["b", "c", "d", "a", "e"]);
    }
}
