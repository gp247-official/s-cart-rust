//! The list half of the list/form protocol (ADR-admin-shell-list-form-protocol): what a list screen may sort
//! and search on, and the state it reads from the query string. Bad bookmark values fall back to the defaults
//! instead of failing the page; the keyword is trimmed of Unicode spaces at both ends only.
// @aidlc-unit admin-shell
// @aidlc-story US-UI-002
// @aidlc-story US-LW-002
// @aidlc-story US-admin-shell-list-search-trim
// @aidlc-story US-admin-shell-list-search-scope-hint
// @aidlc-story US-AUI-two-panel-state-preservation
// @aidlc-adr ADR-admin-shell-list-form-protocol

use serde::Serialize;

/// Rows per page when the query string names none.
pub const DEFAULT_PER_PAGE: u64 = 20;
/// Most rows a client may ask for on one page.
pub const MAX_PER_PAGE: u64 = 100;

/// Sort direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SortDir {
    /// Smallest first.
    Asc,
    /// Largest first.
    Desc,
}

impl SortDir {
    /// `asc` or `desc`; anything else is `None`.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "asc" => Some(Self::Asc),
            "desc" => Some(Self::Desc),
            _ => None,
        }
    }
}

/// A column of a list screen.
///
/// AI-DLC: unit admin-shell · story US-UI-002
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ListColumn {
    /// Database column, also the `sort` value in the query string.
    pub key: &'static str,
    /// Translation key of the heading.
    pub label: &'static str,
    /// Whether the list may be sorted on it.
    pub sortable: bool,
    /// Whether the keyword is searched in it.
    pub searchable: bool,
}

/// What a list screen allows: its columns (the sort allowlist) and the default order.
///
/// AI-DLC: unit admin-shell · story US-UI-002
#[derive(Debug, Clone, Copy)]
pub struct ListSpec {
    /// Columns, in display order.
    pub columns: &'static [ListColumn],
    /// Column sorted on when the query string names none or a column outside the allowlist.
    pub default_sort: &'static str,
    /// Direction of the default sort.
    pub default_dir: SortDir,
}

/// List state as the query string carries it, before checking.
#[derive(Debug, Clone, Copy, Default)]
pub struct ListParams<'a> {
    /// Search keyword as typed.
    pub q: Option<&'a str>,
    /// Requested sort column.
    pub sort: Option<&'a str>,
    /// Requested direction.
    pub dir: Option<&'a str>,
    /// Requested page (1-based).
    pub page: Option<u64>,
    /// Requested rows per page.
    pub per_page: Option<u64>,
}

/// Checked list state: every value is allowed by the screen's [`ListSpec`].
///
/// AI-DLC: unit admin-shell · story US-UI-002
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListQuery {
    /// Keyword without the spaces at both ends; `None` when nothing is left.
    pub keyword: Option<String>,
    /// Column to sort on, from the allowlist.
    pub sort: &'static str,
    /// Direction.
    pub dir: SortDir,
    /// Page, 1 or more.
    pub page: u64,
    /// Rows per page, 1..=[`MAX_PER_PAGE`].
    pub per_page: u64,
}

/// The keyword to search with: `raw` without white space (spaces, tabs, line breaks, NBSP, ideographic space)
/// at both ends, or `None` when only white space was typed. Spaces between words stay.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-list-search-trim
pub fn search_keyword(raw: &str) -> Option<String> {
    let trimmed = raw.trim_matches(char::is_whitespace);
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

/// The page (1-based) holding the row at zero-based `position` of the ordered list.
///
/// AI-DLC: unit admin-shell · story US-AUI-two-panel-state-preservation
pub fn record_page(position: u64, per_page: u64) -> u64 {
    position / per_page.max(1) + 1
}

impl ListSpec {
    /// Checks `params`: a sort column outside the allowlist or an unknown direction falls back to the default
    /// order, a page below 1 to the first page, and rows per page to the default when out of range.
    pub fn resolve(&self, params: &ListParams<'_>) -> ListQuery {
        let requested = params
            .sort
            .and_then(|sort| self.columns.iter().find(|c| c.sortable && c.key == sort));
        let (sort, dir) = match requested {
            Some(column) => (column.key, params.dir.and_then(SortDir::parse).unwrap_or(SortDir::Asc)),
            None => (self.default_sort, self.default_dir),
        };
        ListQuery {
            keyword: params.q.and_then(search_keyword),
            sort,
            dir,
            page: params.page.filter(|page| *page >= 1).unwrap_or(1),
            per_page: params
                .per_page
                .filter(|n| (1..=MAX_PER_PAGE).contains(n))
                .unwrap_or(DEFAULT_PER_PAGE),
        }
    }

    /// Columns the keyword is searched in.
    pub fn search_columns(&self) -> impl Iterator<Item = &ListColumn> {
        self.columns.iter().filter(|column| column.searchable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const COLUMNS: &[ListColumn] = &[
        ListColumn {
            key: "key",
            label: "k",
            sortable: true,
            searchable: true,
        },
        ListColumn {
            key: "value",
            label: "v",
            sortable: true,
            searchable: true,
        },
        ListColumn {
            key: "detail",
            label: "d",
            sortable: false,
            searchable: false,
        },
    ];
    const SPEC: ListSpec = ListSpec {
        columns: COLUMNS,
        default_sort: "key",
        default_dir: SortDir::Asc,
    };

    #[test]
    fn white_space_at_both_ends_is_dropped_and_inner_spaces_stay() {
        assert_eq!(
            search_keyword(" \t\u{3000}sample product\u{a0}\n").as_deref(),
            Some("sample product")
        );
        assert_eq!(search_keyword(" \u{3000}\u{a0}\t"), None);
        assert_eq!(search_keyword(""), None);
    }

    #[test]
    fn only_allowlisted_sortable_columns_are_sorted_on() {
        let query = SPEC.resolve(&ListParams {
            sort: Some("value"),
            dir: Some("desc"),
            ..ListParams::default()
        });
        assert_eq!((query.sort, query.dir), ("value", SortDir::Desc));
        for sort in ["detail", "value; DROP TABLE x", "id"] {
            let query = SPEC.resolve(&ListParams {
                sort: Some(sort),
                dir: Some("desc"),
                ..ListParams::default()
            });
            assert_eq!((query.sort, query.dir), ("key", SortDir::Asc), "{sort}");
        }
        let query = SPEC.resolve(&ListParams {
            sort: Some("value"),
            dir: Some("sideways"),
            ..ListParams::default()
        });
        assert_eq!(query.dir, SortDir::Asc);
    }

    #[test]
    fn page_and_page_size_stay_within_bounds() {
        let query = SPEC.resolve(&ListParams {
            page: Some(0),
            per_page: Some(1000),
            ..ListParams::default()
        });
        assert_eq!((query.page, query.per_page), (1, DEFAULT_PER_PAGE));
        let query = SPEC.resolve(&ListParams {
            page: Some(3),
            per_page: Some(5),
            ..ListParams::default()
        });
        assert_eq!((query.page, query.per_page), (3, 5));
    }

    #[test]
    fn the_record_page_is_the_page_holding_the_position() {
        assert_eq!(record_page(0, 20), 1);
        assert_eq!(record_page(19, 20), 1);
        assert_eq!(record_page(20, 20), 2);
        assert_eq!(record_page(45, 20), 3);
        assert_eq!(record_page(3, 0), 4, "a zero page size counts as one row per page");
    }

    #[test]
    fn search_columns_are_the_searchable_ones() {
        let keys: Vec<_> = SPEC.search_columns().map(|c| c.key).collect();
        assert_eq!(keys, ["key", "value"]);
    }
}
